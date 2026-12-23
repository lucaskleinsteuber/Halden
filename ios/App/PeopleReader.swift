import CryptoKit
import Foundation
import HaldenFaces
import HaldenKit

/// The two face models, downloaded once from where the server gets them and checked against
/// their checksums (39 MB, kept in the app's support folder).
enum FaceModels {
    private static let files = [
        (
            name: "yunet.onnx",
            url: "https://huggingface.co/opencv/face_detection_yunet/resolve/main/face_detection_yunet_2023mar.onnx",
            sha256: "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4"
        ),
        (
            name: "sface.onnx",
            url:
                "https://huggingface.co/opencv/face_recognition_sface/resolve/main/face_recognition_sface_2021dec.onnx",
            sha256: "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79"
        ),
    ]

    private static var folder: URL {
        // A test run brings the models along.
        let base =
            ProcessInfo.processInfo.environment["HALDEN_TEST_MODELS"].map { URL(filePath: $0) }
            ?? URL.applicationSupportDirectory.appending(path: "Models")
        return base.appending(path: "yunet-sface", directoryHint: .isDirectory)
    }

    /// The loaded models; `fetch`: they may be downloaded now if they aren't here yet.
    static func finder(fetch: Bool) async throws -> FaceFinder? {
        var places: [URL] = []
        for file in files {
            let place = folder.appending(path: file.name)
            if !FileManager.default.fileExists(atPath: place.path) {
                guard fetch, let url = URL(string: file.url) else { return nil }
                let (downloaded, _) = try await URLSession.shared.download(from: url)
                let data = try Data(contentsOf: downloaded, options: .mappedIfSafe)
                guard SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() == file.sha256 else {
                    return nil
                }
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try FileManager.default.moveItem(at: downloaded, to: place)
            }
            places.append(place)
        }
        return try FaceFinder(finder: places[0], recogniser: places[1])
    }
}

/// Looks for faces in a few of the waiting photos and sends what it found.
struct PeopleReader {
    let pictures: DevicePictures
    let client: APIClient

    func round(
        limit: Int, fetch: Bool, finder: FaceFinder, waiting: FacesWaiting,
        mayContinue: @Sendable () async -> Bool
    ) async throws -> PhotoTextReader.Round {
        var round = PhotoTextReader.Round(remaining: waiting.remaining)
        for id in waiting.assets where round.read < limit {
            guard await mayContinue(), !Task.isCancelled else { break }
            guard let image = await pictures.picture(id, fetch: fetch) else { continue }
            let started = Date()
            let found = try await Task.detached(priority: .utility) { try finder.faces(in: image) }.value
            round.seconds += Date().timeIntervalSince(started)
            let faces = found.prefix(200).map {
                FoundFace(
                    x: $0.x, y: $0.y, width: $0.width, height: $0.height, score: min($0.score, 1),
                    embedding: $0.embedding)
            }
            do {
                try await client.putFaces(id, model: FaceFinder.model, faces: Array(faces))
            } catch APIError.server(let status, _, _, _) where status == 404 || status == 422 {
                continue
            }
            round.read += 1
            round.remaining -= 1
        }
        return round
    }
}
