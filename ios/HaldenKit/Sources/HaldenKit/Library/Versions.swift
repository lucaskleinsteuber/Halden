import Foundation
import GRDB
import UniformTypeIdentifiers

/// A version of a photo made by editing with a model (cut out; older ones also erased or edited by
/// text). The
/// original never changes; the asset shows one version or the original.
public struct AssetVersion: Codable, Sendable, Equatable, Hashable, Identifiable {
    public var id: String
    /// `background`, `erase` or `prompt`.
    public var kind: String
    public var prompt: String?
    public var model: String
    public var sha256: String
    public var size: Int64
    public var mimeType: String
    public var width: Int?
    public var height: Int?
    public var createdAt: Int64

    public var title: String {
        switch kind {
        case "background": "Background removed"
        case "erase": "Objects erased"
        default: prompt.map { "“\($0)”" } ?? "Edited with text"
        }
    }

    public var fileExtension: String {
        UTType(mimeType: mimeType)?.preferredFilenameExtension ?? (mimeType == "image/png" ? "png" : "jpg")
    }
}

extension LocalAsset {
    /// The version shown instead of the original, if any.
    public var shownVersion: AssetVersion? {
        guard let versionId else { return nil }
        return versions?.first { $0.id == versionId }
    }

    /// Edited with a model at least once ("Edited with AI" in the album list).
    public var hasVersions: Bool { !(versions ?? []).isEmpty }
}

/// What the subject stands on once the background is removed.
public enum Backdrop: Sendable, Equatable {
    case transparent
    case color(red: Int, green: Int, blue: Int)
    case blurred
}

extension APIClient {
    /// Which version a photo shows (`nil`: the original).
    public func showVersion(_ asset: String, _ version: String?) async throws -> Asset {
        struct Body: Encodable {
            var versionId: String?
            func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                try container.encode(versionId, forKey: .versionId)
            }
            enum CodingKeys: String, CodingKey { case versionId }
        }
        return try await call("PUT", "assets/\(asset)/version", json: Body(versionId: version))
    }

    public func removeVersion(_ asset: String, _ version: String) async throws {
        try await perform("DELETE", "assets/\(asset)/versions/\(version)")
    }

    /// A file by its hash (a version's file).
    public func download(sha256: String, to destination: URL) async throws {
        let (temporary, response): (URL, URLResponse)
        do {
            (temporary, response) = try await session.download(for: request("GET", "files/\(sha256)"))
        } catch let error as URLError {
            throw APIError.unreachable(error.localizedDescription)
        }
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            try? FileManager.default.removeItem(at: temporary)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            throw APIError.server(
                status: status, code: "http_\(status)", message: "The file could not be fetched.", offset: nil)
        }
        try? FileManager.default.removeItem(at: destination)
        try FileManager.default.moveItem(at: temporary, to: destination)
    }
}

extension MediaFiles {
    /// A version's file: from the cache, or fetched from the server once.
    public func version(_ version: AssetVersion) async throws -> URL {
        let destination = originalsCache.appendingPathComponent("\(version.sha256).\(version.fileExtension)")
        if FileManager.default.fileExists(atPath: destination.path) { return destination }
        guard let client = currentClient else { throw APIError.unreachable("not connected") }
        try FileManager.default.createDirectory(at: originalsCache, withIntermediateDirectories: true)
        try await client.download(sha256: version.sha256, to: destination)
        return destination
    }

    /// Where a version's file is on this iPhone, without fetching it.
    public nonisolated func cachedVersion(_ version: AssetVersion) -> URL? {
        let url = originalsCache.appendingPathComponent("\(version.sha256).\(version.fileExtension)")
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }
}

extension Actions {
    /// Shows a version (or the original) here at once; the server hears of it right after.
    public func show(_ asset: String, version: String?) throws {
        let payload = try JSONEncoder().encode(version.map { [$0] } ?? [])
        try record(.version, [asset], payload: payload) { db, ids, _ in
            try LocalAsset.filter(keys: ids).updateAll(db, Column("versionId").set(to: version))
        }
    }

    func performVersion(_ action: PendingAction, client: APIClient) async throws {
        guard let asset = action.assetIds.first else { return }
        let version = action.payload.flatMap { try? JSONDecoder().decode([String].self, from: $0) }?.first
        _ = try await client.showVersion(asset, version)
    }
}

extension APIClient {
    /// A version made on this iPhone (e.g. cut out with Apple's tools), credited and shown at once.
    public func uploadVersion(
        _ asset: String, data: Data, mimeType: String, kind: String, model: String
    ) async throws -> Asset {
        var request = request("POST", "assets/\(asset)/versions")
        request.setValue(mimeType, forHTTPHeaderField: "Content-Type")
        request.setValue(Hashing.sha256(of: data), forHTTPHeaderField: "Halden-Sha256")
        request.setValue(kind, forHTTPHeaderField: "Halden-Kind")
        request.setValue(model, forHTTPHeaderField: "Halden-Model")
        let (body, _) = try await send(request, body: data)
        return try decode(Asset.self, from: body)
    }
}

/// The models on the server, for owners (Settings › Faces and Search).
public struct ModelOverview: Decodable, Sendable, Equatable {
    public struct Suggested: Decodable, Sendable, Equatable, Identifiable {
        public struct Progress: Decodable, Sendable, Equatable {
            public var doneBytes: Int64
            public var totalBytes: Int64
            public var error: String?
        }
        public var id: String
        public var task: String
        public var name: String
        public var about: String
        public var license: String
        public var commercialUse: Bool
        public var bytes: Int64
        /// `good` or `tooBig`.
        public var fit: String
        public var installed: Bool
        public var builtin: Bool
        public var progress: Progress?
    }
    public struct Installed: Decodable, Sendable, Equatable, Identifiable {
        public var id: String
        public var task: String
        public var name: String
    }
    public struct TaskState: Decodable, Sendable, Equatable {
        public var task: String
        public var modelId: String?
        public var modelName: String?
    }
    public struct Hardware: Decodable, Sendable, Equatable {
        public struct Gpu: Decodable, Sendable, Equatable {
            public var name: String
            public var memoryBytes: Int64
        }
        public var memoryBytes: Int64
        public var cpuThreads: Int
        public var gpu: Gpu?
    }
    public var enabled: Bool
    public var tasks: [TaskState]
    public var hardware: Hardware?
    public var usedBytes: Int64?
    public var freeBytes: Int64?
    public var suggested: [Suggested]?
    public var custom: [Installed]?
}

extension APIClient {
    public func modelOverview() async throws -> ModelOverview {
        try await get("ai")
    }

    public func installModel(_ id: String) async throws {
        struct Body: Encodable { var id: String }
        var request = request("POST", "ai/models")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        _ = try await send(request, body: try JSONEncoder().encode(Body(id: id)))
    }

    public func removeModel(_ id: String) async throws {
        try await perform("DELETE", "ai/models/\(id)")
    }
}
