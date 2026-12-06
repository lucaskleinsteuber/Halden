import Foundation
import GRDB

extension HaldenDatabase {
    /// Favourites that show in the library, newest first.
    public func favorites() throws -> [LocalAsset] {
        try writer.read { db in
            try LocalAsset
                .filter(
                    sql: "favoriteAt IS NOT NULL AND trashedAt IS NULL AND deletedAt IS NULL AND hiddenAt IS NULL")
                .order(sql: "takenAt DESC, id")
                .fetchAll(db)
        }
    }
}

extension Actions {
    /// Marks photos as favourites, on every device.
    public func favorite(_ ids: [String]) throws {
        try record(.favorite, ids) { db, ids, now in
            try LocalAsset.filter(keys: ids).filter(sql: "favoriteAt IS NULL")
                .updateAll(db, Column("favoriteAt").set(to: now))
        }
    }

    /// Takes the favourite mark off.
    public func unfavorite(_ ids: [String]) throws {
        try record(.unfavorite, ids) { db, ids, _ in
            try LocalAsset.filter(keys: ids).filter(sql: "favoriteAt IS NOT NULL")
                .updateAll(db, Column("favoriteAt").set(to: nil))
        }
    }

    /// Favourite or not, for a choice of photos: when some are not favourites yet, all become
    /// favourites (like Apple Photos); only when all are, the mark comes off.
    public func toggleFavorite(_ ids: [String]) throws -> Bool {
        let assets = try database.writer.read { db in try LocalAsset.fetchAll(db, keys: ids) }
        let makeFavorite = assets.contains { $0.favoriteAt == nil }
        if makeFavorite { try favorite(ids) } else { try unfavorite(ids) }
        return makeFavorite
    }
}

extension APIClient {
    /// Marks photos as favourites or not; returns how many changed.
    public func setFavorite(_ ids: [String], favorite: Bool) async throws -> Int {
        struct Body: Encodable {
            var ids: [String]
            var favorite: Bool
        }
        struct Answer: Decodable { var changed: Int }
        let answer: Answer = try await call(
            "POST", "assets/favorite", json: Body(ids: ids, favorite: favorite))
        return answer.changed
    }
}
