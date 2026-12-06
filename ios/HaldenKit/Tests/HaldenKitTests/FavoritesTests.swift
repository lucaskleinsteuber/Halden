import Foundation
import GRDB
import Testing

@testable import HaldenKit

@Suite struct FavoritesTests {
    func database(photos count: Int) throws -> HaldenDatabase {
        let database = try HaldenDatabase()
        try database.writer.write { db in
            for n in 0..<count {
                var asset = LocalAsset(id: "p\(n)", kind: "photo", takenAt: Int64(n))
                asset.backedUp = true
                try asset.insert(db)
            }
        }
        return database
    }

    /// Marked at once here, sent later; hidden and trashed ones stay out of Favourites.
    @Test func favouritesShowAtOnceAndWaitForTheServer() throws {
        let database = try database(photos: 4)
        let actions = Actions(database: database)
        try actions.favorite(["p0", "p1", "P2"])
        #expect(try database.favorites().map(\.id) == ["p2", "p1", "p0"], "newest first, ids in any case")
        try actions.hide(["p1"])
        try actions.trash(["p2"])
        #expect(try database.favorites().map(\.id) == ["p0"])
        let first = try #require(try database.asset("p0")?.favoriteAt)
        try actions.favorite(["p0"])
        #expect(try database.asset("p0")?.favoriteAt == first, "marking again keeps the first time")
        try actions.unfavorite(["p0"])
        #expect(try database.favorites().isEmpty)
        #expect(
            try actions.pending().map(\.kind) == ["favorite", "hide", "trash", "favorite", "unfavorite"])
    }

    /// A choice with some favourites: all become favourites; only when all are, the mark goes.
    @Test func toggleMarksAllUnlessAllAreMarked() throws {
        let database = try database(photos: 3)
        let actions = Actions(database: database)
        try actions.favorite(["p0"])
        #expect(try actions.toggleFavorite(["p0", "p1"]) == true)
        #expect(Set(try database.favorites().map(\.id)) == ["p0", "p1"])
        #expect(try actions.toggleFavorite(["p0", "p1"]) == false)
        #expect(try database.favorites().isEmpty)
    }

    /// The old app's settings don't know the new switches: both are on.
    @Test func favouriteSettingsDefaultOn() throws {
        let settings = try JSONDecoder().decode(AppSettings.self, from: Data(#"{"saveToPhotos": false}"#.utf8))
        #expect(settings.syncFavoritesWithPhotos && settings.showFavoritesInGrid)
        var off = AppSettings()
        off.syncFavoritesWithPhotos = false
        let again = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(off))
        #expect(!again.syncFavoritesWithPhotos)
    }
}

@Suite struct FavoritesWithApplePhotosTests {
    func world() throws -> (HaldenDatabase, FileLocations, StandInPhotoLibrary, PhotosSync, URL) {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let files = try FileLocations(root: root, caches: root.appendingPathComponent("caches"))
        let database = try HaldenDatabase()
        let library = StandInPhotoLibrary()
        return (database, files, library, PhotosSync(library: library, database: database, files: files), root)
    }

    func item(_ id: String, favorite: Bool = false, at seconds: Double = 1_800_000_000) -> PhotoItem {
        PhotoItem(
            localIdentifier: id, kind: .photo, creationDate: Date(timeIntervalSince1970: seconds), width: 64,
            height: 48, isFavorite: favorite)
    }

    func asset(_ database: HaldenDatabase, for identifier: String) throws -> LocalAsset? {
        try database.writer.read { db in
            guard let link = try PhotosLink.fetchOne(db, key: identifier) else { return nil }
            return try LocalAsset.fetchOne(db, key: link.assetId)
        }
    }

    /// A favourite in Apple Photos comes in as one, and tells the server with its upload.
    @Test func importedFavouritesStayFavourites() async throws {
        let (database, _, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        _ = try await sync.takeOverChanges(settings: AppSettings())
        library.add(item("loved", favorite: true))
        library.add(item("plain", at: 1_800_000_010))
        try await sync.takeOverChanges(settings: AppSettings())
        #expect(try asset(database, for: "loved")?.favoriteAt != nil)
        #expect(try asset(database, for: "plain")?.favoriteAt == nil)
        let uploads = try database.pendingUploads()
        #expect(uploads.compactMap(\.metadata?.favorite) == [true], "only the favourite says so")
        #expect(library.isFavorite("loved") && !library.isFavorite("plain"), "Apple Photos stays as it is")
    }

    /// Marked or unmarked there: the same here; marked here: the same there. Nothing goes back
    /// and forth.
    @Test func changesGoBothWaysOnce() async throws {
        let (database, _, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        _ = try await sync.takeOverChanges(settings: AppSettings())
        library.add(item("a"))
        library.add(item("b", at: 1_800_000_010))
        try await sync.takeOverChanges(settings: AppSettings())
        let a = try #require(try asset(database, for: "a")).id
        let b = try #require(try asset(database, for: "b")).id

        // In Apple Photos.
        library.mark("a", favorite: true)
        try await sync.takeOverChanges(settings: AppSettings())
        #expect(try database.favorites().map(\.id) == [a])
        #expect(try Actions(database: database).pending().last?.kind == "favorite", "and to the server")

        // In Halden (or on another device, through the sync).
        try Actions(database: database).favorite([b])
        try Actions(database: database).unfavorite([a])
        await sync.syncFavorites(settings: AppSettings())
        #expect(library.isFavorite("b") && !library.isFavorite("a"))

        // Apple Photos reports Halden's own change back: nothing moves.
        let before = try Actions(database: database).pending().count
        try await sync.takeOverChanges(settings: AppSettings())
        #expect(try Actions(database: database).pending().count == before)
        #expect(try database.favorites().map(\.id) == [b])
        #expect(library.isFavorite("b") && !library.isFavorite("a"))
    }

    /// Apple Photos refuses (no full access): tried again next time, Halden keeps its mark.
    @Test func refusedChangesAreTriedAgain() async throws {
        let (database, _, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        _ = try await sync.takeOverChanges(settings: AppSettings())
        library.add(item("a"))
        try await sync.takeOverChanges(settings: AppSettings())
        let a = try #require(try asset(database, for: "a")).id
        library.allowChanges = false
        try Actions(database: database).favorite([a])
        await sync.syncFavorites(settings: AppSettings())
        #expect(!library.isFavorite("a"))
        #expect(try database.favorites().map(\.id) == [a])
        library.allowChanges = true
        await sync.syncFavorites(settings: AppSettings())
        #expect(library.isFavorite("a"))
    }

    /// Links from before favourites were compared: favourites of both sides are kept.
    @Test func firstComparisonKeepsBothSidesFavourites() async throws {
        let (database, _, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        _ = try await sync.takeOverChanges(settings: AppSettings())
        library.add(item("there"))
        library.add(item("here", at: 1_800_000_010))
        library.add(item("neither", at: 1_800_000_020))
        try await sync.takeOverChanges(settings: AppSettings())
        // As an older app left them: not compared yet.
        try await database.writer.write { db in try db.execute(sql: "UPDATE photosLink SET favorite = NULL") }
        library.mark("there", favorite: true)
        let here = try #require(try asset(database, for: "here")).id
        try Actions(database: database).favorite([here])

        try await sync.takeOverChanges(settings: AppSettings())
        #expect(try asset(database, for: "there")?.favoriteAt != nil)
        #expect(try asset(database, for: "here")?.favoriteAt != nil)
        #expect(try asset(database, for: "neither")?.favoriteAt == nil)
        #expect(library.isFavorite("there") && library.isFavorite("here") && !library.isFavorite("neither"))
        let open = try await database.writer.read { db in
            try Int.fetchOne(db, sql: "SELECT count(*) FROM photosLink WHERE favorite IS NULL")
        }
        #expect(open == 0)
    }

    /// Turned off: neither side hears of the other's favourites.
    @Test func turnedOffNothingIsCompared() async throws {
        let (database, _, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        var off = AppSettings()
        off.syncFavoritesWithPhotos = false
        _ = try await sync.takeOverChanges(settings: off)
        library.add(item("a", favorite: true))
        try await sync.takeOverChanges(settings: off)
        let a = try #require(try asset(database, for: "a"))
        #expect(a.favoriteAt == nil)
        library.mark("a", favorite: false)
        try Actions(database: database).favorite([a.id])
        try await sync.takeOverChanges(settings: off)
        await sync.syncFavorites(settings: off)
        #expect(!library.isFavorite("a"))
    }

    /// A photo taken with Halden and marked as a favourite is one in Apple Photos too.
    @Test func haldensOwnFavouritesGoThere() async throws {
        let (database, files, library, sync, root) = try world()
        defer { try? FileManager.default.removeItem(at: root) }
        _ = try await sync.takeOverChanges(settings: AppSettings())
        try SampleMedia.photo(seed: 3, width: 64, height: 48)!.write(to: files.original("own.jpg"))
        try Uploader.enqueue(
            database: database, files: files, assetId: "own", fileName: "own.jpg", kind: "photo",
            mimeType: "image/jpeg", metadata: UploadMetadata(takenAt: 1))
        await sync.save(assetId: "own", settings: AppSettings())
        try Actions(database: database).favorite(["own"])
        try await sync.takeOverChanges(settings: AppSettings())
        let identifier = try await database.writer.read { db in
            try String.fetchOne(db, sql: "SELECT localIdentifier FROM photosLink WHERE assetId = 'own'")
        }
        #expect(library.isFavorite(try #require(identifier)))
        #expect(try database.favorites().map(\.id) == ["own"])
    }
}
