import Foundation
import ImageIO
import Vision

// Text in photos, read on this device with Apple's own reader and sent to the server, which
// keeps it and searches it. The photos themselves stay where they are.

/// A line of text in a photo, as the server keeps it: corners as fractions of the upright photo,
/// top left, top right, bottom right, bottom left.
public struct PhotoTextLine: Codable, Sendable, Equatable {
    public var text: String
    public var score: Double
    public var corners: [[Double]]

    public init(text: String, score: Double, corners: [[Double]]) {
        self.text = text
        self.score = score
        self.corners = corners
    }
}

/// What the server still wants read.
public struct TextWaiting: Codable, Sendable, Equatable {
    public var enabled: Bool
    public var assets: [String]
    public var remaining: Int
}

public enum PhotoText {
    /// The longest side of the picture read.
    static let side = 2048
    /// The server's limits for one photo.
    static let mostLines = 400
    static let mostLetters = 500

    /// The picture in a file, upright and at most `side` pixels long.
    public static func picture(_ source: CGImageSource?) -> CGImage? {
        guard let source else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: side,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }

    /// The lines of text in a picture, and what read them.
    public static func read(_ image: CGImage) throws -> (reader: String, lines: [PhotoTextLine]) {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        request.usesLanguageCorrection = true
        try VNImageRequestHandler(cgImage: image).perform([request])
        let lines = (request.results ?? []).prefix(mostLines).compactMap { found -> PhotoTextLine? in
            guard let best = found.topCandidates(1).first, !best.string.isEmpty else { return nil }
            // Vision counts from the bottom left.
            let corners = [found.topLeft, found.topRight, found.bottomRight, found.bottomLeft].map {
                [min(max(Double($0.x), 0), 1), min(max(1 - Double($0.y), 0), 1)]
            }
            return PhotoTextLine(
                text: String(String.UnicodeScalarView(best.string.unicodeScalars.prefix(mostLetters))),
                score: min(max(Double(best.confidence), 0), 1), corners: corners)
        }
        return ("apple-vision-\(request.revision)", lines)
    }
}

/// A face found in a photo on this device: positions are fractions of the upright photo.
public struct FoundFace: Codable, Sendable, Equatable {
    public var x: Float
    public var y: Float
    public var width: Float
    public var height: Float
    public var score: Float
    public var embedding: [Float]

    public init(x: Float, y: Float, width: Float, height: Float, score: Float, embedding: [Float]) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.score = score
        self.embedding = embedding
    }
}

/// The photos the server wants looked at for faces, and with which model.
public struct FacesWaiting: Codable, Sendable, Equatable {
    public var enabled: Bool
    public var model: String
    public var assets: [String]
    public var remaining: Int
}

extension APIClient {
    public func facesWaiting(limit: Int) async throws -> FacesWaiting {
        try await get("faces/waiting", query: [URLQueryItem(name: "limit", value: String(limit))])
    }

    public func putFaces(_ asset: String, model: String, faces: [FoundFace]) async throws {
        struct Body: Encodable {
            var model: String
            var faces: [FoundFace]
        }
        try await perform("PUT", "assets/\(asset)/faces", json: Body(model: model, faces: faces))
    }

    public func textWaiting(limit: Int) async throws -> TextWaiting {
        try await get("text/waiting", query: [URLQueryItem(name: "limit", value: String(limit))])
    }

    public func putText(_ asset: String, reader: String, lines: [PhotoTextLine]) async throws {
        struct Body: Encodable {
            var reader: String
            var lines: [PhotoTextLine]
        }
        try await perform("PUT", "assets/\(asset)/text", json: Body(reader: reader, lines: lines))
    }

    /// The server's preview of a photo, as bytes.
    public func previewData(_ asset: String) async throws -> Data {
        try await send(request("GET", "assets/\(asset)/files/preview")).0
    }
}

/// Reads a few of the waiting photos at a time.
public struct PhotoTextReader: Sendable {
    public struct Round: Sendable, Equatable {
        public init(read: Int = 0, seconds: Double = 0, remaining: Int = 0) {
            self.read = read
            self.seconds = seconds
            self.remaining = remaining
        }

        public var read = 0
        /// Time spent reading (without fetching pictures or sending).
        public var seconds = 0.0
        public var remaining = 0
    }

    let database: HaldenDatabase
    let files: FileLocations
    let client: APIClient

    public init(database: HaldenDatabase, files: FileLocations, client: APIClient) {
        self.database = database
        self.files = files
        self.client = client
    }

    /// Up to `limit` photos. `fetch`: previews may be downloaded for photos whose original isn't
    /// here; `mayContinue` is asked before every photo.
    public func round(
        limit: Int, fetch: Bool, mayContinue: @Sendable () async -> Bool
    ) async throws -> Round {
        // Photos that can't be read here (not on this iPhone, and fetching isn't wanted) stay in
        // the list, so more are asked for than are read.
        let waiting = try await client.textWaiting(limit: 500)
        var round = Round(remaining: waiting.remaining)
        guard waiting.enabled else { return Round() }
        for id in waiting.assets where round.read < limit {
            guard await mayContinue(), !Task.isCancelled else { break }
            guard let image = await DevicePictures(database: database, files: files, client: client)
                .picture(id, fetch: fetch)
            else { continue }
            let started = Date()
            let found = try await Task.detached(priority: .utility) { try PhotoText.read(image) }.value
            round.seconds += Date().timeIntervalSince(started)
            do {
                try await client.putText(id, reader: found.reader, lines: found.lines)
            } catch APIError.server(let status, _, _, _) where status == 404 || status == 422 {
                // Deleted meanwhile, or not accepted: it must not hold up the others.
                continue
            }
            round.read += 1
            round.remaining -= 1
        }
        return round
    }
}

/// The picture of a photo to look at on this device: the original if it is here, else the
/// server's preview (only when `fetch` allows downloading it).
public struct DevicePictures: Sendable {
    let database: HaldenDatabase
    let files: FileLocations
    let client: APIClient

    public init(database: HaldenDatabase, files: FileLocations, client: APIClient) {
        self.database = database
        self.files = files
        self.client = client
    }

    public func picture(_ id: String, fetch: Bool) async -> CGImage? {
        if let asset = try? database.asset(id.lowercased()), asset.kind == "photo", let name = asset.localFile,
            let image = PhotoText.picture(CGImageSourceCreateWithURL(files.original(name) as CFURL, nil))
        {
            return image
        }
        guard fetch, let data = try? await client.previewData(id) else { return nil }
        return PhotoText.picture(CGImageSourceCreateWithData(data as CFData, nil))
    }
}
