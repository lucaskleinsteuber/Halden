import Foundation
import GRDB

/// A folder for albums as the server sends it.
public struct AlbumFolder: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// The folder it is in; `nil` at the top.
    public var parentId: String?
    public var sortOrder: Int
    public var seq: Int64
    public var deletedAt: Int64?
}

/// A folder for albums on this device. Folders go inside each other (Trips › 2026 › Italy).
public struct LocalFolder: Codable, Sendable, Equatable, Identifiable, Hashable, FetchableRecord, PersistableRecord {
    public static let databaseTableName = "albumFolder"
    public var id: String
    public var name: String
    public var parentId: String?
    public var sortOrder: Int
    public var createdAt: Int64
}

/// A change of a folder, made here and waiting for the server.
public struct FolderEdit: Codable, Sendable, Equatable {
    public enum Change: String, Codable, Sendable {
        case create, rename, move, delete
    }

    public var change: Change
    public var folderId: String
    public var name: String?
    public var parentId: String?
}

/// What one level of the album list shows: the folders and albums in it.
public struct FolderContents: Sendable, Equatable {
    public var folders: [LocalFolder]
    public var albums: [AlbumSummary]
}

extension HaldenDatabase {
    /// The folders and albums directly in `folderId` (`nil`: the top).
    public func contents(ofFolder folderId: String?) throws -> FolderContents {
        try writer.read { db in try Self.contents(db, folderId: folderId) }
    }

    public static func contents(_ db: Database, folderId: String?) throws -> FolderContents {
        let id = folderId?.lowercased()
        let folders = try LocalFolder
            .filter(id == nil ? sql("parentId IS NULL") : sql("parentId = ?", [id]))
            .order(sql: "sortOrder, name COLLATE NOCASE, id")
            .fetchAll(db)
        let albums = try albums(db).filter { $0.album.folderId == id }
        return FolderContents(folders: folders, albums: albums)
    }

    public func folders() throws -> [LocalFolder] {
        try writer.read { db in try LocalFolder.order(sql: "name COLLATE NOCASE, id").fetchAll(db) }
    }

    public func folder(_ id: String) throws -> LocalFolder? {
        try writer.read { db in try LocalFolder.fetchOne(db, key: id.lowercased()) }
    }

    /// The path to a folder from the top (`Trips › 2026`), for the move picker.
    public static func path(of folder: LocalFolder, in all: [LocalFolder]) -> [LocalFolder] {
        let byId = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var path = [folder]
        var next = folder.parentId
        while let id = next, let parent = byId[id], !path.contains(parent), path.count < 32 {
            path.insert(parent, at: 0)
            next = parent.parentId
        }
        return path
    }

    /// True when `candidate` is `folder` or inside it (a folder can't move there).
    public static func isInside(_ candidate: String, _ folder: String, in all: [LocalFolder]) -> Bool {
        guard let start = all.first(where: { $0.id == candidate }) else { return false }
        return path(of: start, in: all).contains { $0.id == folder }
    }
}

private func sql(_ text: String, _ arguments: StatementArguments = []) -> SQLExpression {
    SQL(sql: text, arguments: arguments).sqlExpression
}

extension Syncer {
    /// The server's state of a folder, unless a change of it made here still waits.
    static func merge(_ folder: AlbumFolder, into db: Database, waiting: Set<String>) throws {
        let id = folder.id.lowercased()
        guard !waiting.contains(id) else { return }
        if folder.deletedAt != nil {
            _ = try LocalFolder.deleteOne(db, key: id)
            return
        }
        let existing = try LocalFolder.fetchOne(db, key: id)
        try LocalFolder(
            id: id, name: folder.name, parentId: folder.parentId?.lowercased(), sortOrder: folder.sortOrder,
            createdAt: existing?.createdAt ?? Actions.now()
        ).save(db)
    }
}

extension Actions {
    /// Folders with changes made here that the server hasn't heard of yet.
    static func waitingFolderIds(_ db: Database) throws -> Set<String> {
        let edits = try PendingAction.filter(Column("kind") == Kind.folder.rawValue).fetchAll(db)
        return Set(
            edits.compactMap { action in
                action.payload.flatMap { try? JSONDecoder().decode(FolderEdit.self, from: $0) }?.folderId
            })
    }

    /// A new folder, at the top or inside another. Returns its id.
    @discardableResult
    public func createFolder(named name: String, in parentId: String? = nil) throws -> String {
        let id = UUID().uuidString.lowercased()
        let parent = parentId?.lowercased()
        try folderEdit(FolderEdit(change: .create, folderId: id, name: name, parentId: parent)) { db, now in
            try LocalFolder(id: id, name: name, parentId: parent, sortOrder: 0, createdAt: now).insert(db)
        }
        return id
    }

    public func renameFolder(_ id: String, to name: String) throws {
        try folderEdit(FolderEdit(change: .rename, folderId: id, name: name)) { db, _ in
            try db.execute(sql: "UPDATE albumFolder SET name = ? WHERE id = ?", arguments: [name, id.lowercased()])
        }
    }

    /// Moves a folder into another (`nil`: to the top). Moving it into itself or a folder inside
    /// it does nothing.
    public func moveFolder(_ id: String, into parentId: String?) throws {
        let id = id.lowercased()
        let parent = parentId?.lowercased()
        let all = try database.folders()
        if let parent, HaldenDatabase.isInside(parent, id, in: all) { return }
        try folderEdit(FolderEdit(change: .move, folderId: id, parentId: parent)) { db, _ in
            try db.execute(sql: "UPDATE albumFolder SET parentId = ? WHERE id = ?", arguments: [parent, id])
        }
    }

    /// The folder goes; the folders and albums in it move up to where it was.
    public func deleteFolder(_ id: String) throws {
        let id = id.lowercased()
        try folderEdit(FolderEdit(change: .delete, folderId: id)) { db, _ in
            guard let folder = try LocalFolder.fetchOne(db, key: id) else { return }
            try db.execute(
                sql: "UPDATE albumFolder SET parentId = ? WHERE parentId = ?", arguments: [folder.parentId, id])
            try db.execute(sql: "UPDATE album SET folderId = ? WHERE folderId = ?", arguments: [folder.parentId, id])
            _ = try LocalFolder.deleteOne(db, key: id)
        }
    }

    private func folderEdit(_ edit: FolderEdit, apply: @Sendable (Database, Int64) throws -> Void) throws {
        var edit = edit
        edit.folderId = edit.folderId.lowercased()
        try record(.folder, [], payload: try JSONEncoder().encode(edit), allowEmpty: true) { db, _, now in
            try apply(db, now)
        }
    }

    /// Sends one folder change.
    func performFolder(_ action: PendingAction, client: APIClient) async throws {
        guard let payload = action.payload else { return }
        let edit = try JSONDecoder().decode(FolderEdit.self, from: payload)
        switch edit.change {
        case .create:
            _ = try await client.createFolder(id: edit.folderId, name: edit.name ?? "Folder", parentId: edit.parentId)
        case .rename: _ = try await client.changeFolder(edit.folderId, name: edit.name)
        case .move: _ = try await client.changeFolder(edit.folderId, parentId: .some(edit.parentId))
        case .delete: try await client.deleteFolder(edit.folderId)
        }
    }
}

extension APIClient {
    public func createFolder(id: String, name: String, parentId: String?) async throws -> AlbumFolder {
        struct Body: Encodable {
            var id: String
            var name: String
            var parentId: String?
        }
        return try await call("POST", "album-folders", json: Body(id: id, name: name, parentId: parentId))
    }

    /// Name or the folder it is in (`.some(nil)`: the top); what is `nil` stays.
    public func changeFolder(_ id: String, name: String? = nil, parentId: String?? = nil) async throws -> AlbumFolder {
        struct Body: Encodable {
            var name: String?
            var parentId: String??
            enum CodingKeys: String, CodingKey { case name, parentId }
            func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                try container.encodeIfPresent(name, forKey: .name)
                if let parentId {
                    try container.encode(parentId, forKey: .parentId)
                }
            }
        }
        return try await call("PATCH", "album-folders/\(id)", json: Body(name: name, parentId: parentId))
    }

    public func deleteFolder(_ id: String) async throws {
        try await perform("DELETE", "album-folders/\(id)")
    }
}
