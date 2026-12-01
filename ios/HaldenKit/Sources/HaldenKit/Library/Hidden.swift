import Foundation
import GRDB

extension HaldenDatabase {
    /// Hidden photos and videos, newest first.
    public func hidden() throws -> [LocalAsset] {
        try writer.read { db in
            try LocalAsset
                .filter(sql: "hiddenAt IS NOT NULL AND trashedAt IS NULL AND deletedAt IS NULL")
                .order(sql: "takenAt DESC, id")
                .fetchAll(db)
        }
    }
}

extension Actions {
    /// Hides photos: out of the library, the albums and the map.
    public func hide(_ ids: [String]) throws {
        try record(.hide, ids) { db, ids, now in
            try LocalAsset.filter(keys: ids).filter(sql: "hiddenAt IS NULL")
                .updateAll(db, Column("hiddenAt").set(to: now))
        }
    }

    /// Shows hidden photos again.
    public func unhide(_ ids: [String]) throws {
        try record(.unhide, ids) { db, ids, _ in
            try LocalAsset.filter(keys: ids).filter(sql: "hiddenAt IS NOT NULL")
                .updateAll(db, Column("hiddenAt").set(to: nil))
        }
    }
}

extension APIClient {
    /// Hides photos or shows them again; returns how many changed.
    public func setHidden(_ ids: [String], hidden: Bool) async throws -> Int {
        struct Body: Encodable {
            var ids: [String]
            var hidden: Bool
        }
        struct Answer: Decodable { var changed: Int }
        let answer: Answer = try await call("POST", "assets/hidden", json: Body(ids: ids, hidden: hidden))
        return answer.changed
    }
}
