import Foundation
import GRDB
import Testing

@testable import HaldenKit

private func photo(_ id: String, at time: Int64, _ change: (inout LocalAsset) -> Void = { _ in }) -> LocalAsset {
    var asset = LocalAsset(id: id, kind: "photo", takenAt: time)
    change(&asset)
    return asset
}

/// An interval that is over when the test says so.
actor Intervals {
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private(set) var started = 0

    func pause() async {
        started += 1
        await withCheckedContinuation { waiting.append($0) }
    }

    func end() {
        waiting.forEach { $0.resume() }
        waiting = []
    }
}

/// Waits until something the code under test does on its own has happened; a failure, not a
/// hang, when it never does.
func eventually(
    isolation: isolated (any Actor)? = #isolation, sourceLocation: SourceLocation = #_sourceLocation,
    _ condition: () async -> Bool
) async {
    let deadline = ContinuousClock.now + .seconds(20)
    while !(await condition()) {
        if ContinuousClock.now > deadline {
            Issue.record("it never happened", sourceLocation: sourceLocation)
            return
        }
        await Task.yield()
    }
}

@Suite struct LibrarySnapshotTests {
    private func addresses(_ ids: [String]) -> UnsafeRawPointer? {
        ids.withUnsafeBytes { $0.baseAddress }
    }

    @Test func burstsFavouritesAndCounts() {
        let visible = [
            photo("e", at: 50) { $0.favoriteAt = 1 },
            photo("d", at: 40) { $0.burstId = "b" },
            photo("c", at: 30) { $0.burstId = "b" },
            photo("v", at: 25) {
                $0.kind = "video"
                $0.burstId = "b"
            },
            photo("a", at: 20) {
                $0.burstId = "b"
                $0.favoriteAt = 2
            },
            photo("lonely", at: 10) { $0.burstId = "one" },
        ]
        let snapshot = LibrarySnapshot(LibraryRows(visible: visible, hidden: []))
        #expect(snapshot.all.ids == ["e", "d", "c", "v", "a", "lonely"])
        #expect(snapshot.grid.ids == ["e", "d", "v", "lonely"])
        #expect(snapshot.burstCounts == ["d": 3])
        #expect(snapshot.favorites.ids == ["e", "a"])
        #expect(snapshot.burstMembers(of: visible[2]).map(\.id) == ["a", "c", "d"], "oldest first")
        #expect(snapshot.burstMembers(of: visible[3]).map(\.id) == ["v"], "a video stands alone")
        #expect(snapshot.burstMembers(of: visible[5]).map(\.id) == ["lonely"])
    }

    @Test func photosAreFoundByIdInTheOrderOfTheLibrary() {
        let content = GridContent([photo("c", at: 3), photo("b", at: 2), photo("a", at: 1)])
        #expect(content.asset("b")?.takenAt == 2)
        #expect(content.asset("x") == nil)
        #expect(content.assets(withIds: ["a", "x", "c", "a"]).map(\.id) == ["c", "a"])
    }

    @Test func anUnchangedOrderKeepsTheSameIdsAndShowsTheNewPhotos() {
        let before = LibrarySnapshot(LibraryRows(visible: [photo("b", at: 2), photo("a", at: 1)], hidden: []))
        let backedUp = photo("a", at: 1) { $0.backedUp = true }
        let after = LibrarySnapshot(LibraryRows(visible: [photo("b", at: 2), backedUp], hidden: []), reusing: before)
        #expect(addresses(after.all.ids) == addresses(before.all.ids), "compared without looking at the ids")
        #expect(after.all.asset("a")?.backedUp == true)
        #expect(after.grid.asset("a")?.backedUp == true)

        // Another order, also with the same number of photos.
        let moved = LibrarySnapshot(LibraryRows(visible: [backedUp, photo("b", at: 2)], hidden: []), reusing: after)
        #expect(moved.all.ids == ["a", "b"])
        #expect(moved.all.asset("a")?.id == "a")
        let more = LibrarySnapshot(
            LibraryRows(visible: [photo("c", at: 3), photo("b", at: 2), backedUp], hidden: []), reusing: after)
        #expect(more.all.ids == ["c", "b", "a"])
        #expect(more.all.asset("c") != nil)
    }

    @Test func aPositionIsFoundFromAnyHint() {
        let photos = (0..<10).map { photo("\($0)", at: Int64($0)) }
        for hint in [-3, 0, 4, 9, 40] {
            for index in 0..<10 { #expect(photos.position(ofID: "\(index)", near: hint) == index) }
            #expect(photos.position(ofID: "x", near: hint) == nil)
        }
        #expect([LocalAsset]().position(ofID: "0", near: 0) == nil)
    }
}

@Suite(.timeLimit(.minutes(1))) @MainActor struct BundlerTests {
    @Test func theFirstAtOnceThenTheNewestOncePerInterval() async {
        let intervals = Intervals()
        var delivered: [Int] = []
        let bundler = Bundler<Int>(pause: { await intervals.pause() }) { delivered.append($0) }
        bundler.submit(1)
        #expect(delivered == [1], "a single change shows at once")
        bundler.submit(2)
        bundler.submit(3)
        bundler.submit(4)
        #expect(delivered == [1], "the following ones wait")
        await eventually { await intervals.started >= 1 }
        await intervals.end()
        await eventually { delivered.count == 2 }
        #expect(delivered == [1, 4], "the last one is not lost")

        // It came out of an interval, so another one runs: what comes now waits for its end.
        await eventually { await intervals.started >= 2 }
        bundler.submit(5)
        #expect(delivered == [1, 4])
        await intervals.end()
        await eventually { delivered.count == 3 }
        #expect(delivered == [1, 4, 5])

        // A quiet interval, then a change shows at once again.
        await eventually { await intervals.started >= 3 }
        await intervals.end()
        for _ in 0..<100 { await Task.yield() }
        bundler.submit(6)
        #expect(delivered == [1, 4, 5, 6])
    }
}

@Suite(.timeLimit(.minutes(1))) @MainActor struct LibraryObservationTests {
    private func write(_ database: HaldenDatabase, _ asset: LocalAsset) throws {
        try database.writer.write { db in try asset.save(db) }
    }

    /// Lets the observation fetch and hand on what was written.
    private func settle(_ database: HaldenDatabase) async throws {
        for _ in 0..<20 {
            try await database.writer.write { _ in }
            await withCheckedContinuation { continuation in DispatchQueue.main.async { continuation.resume() } }
            try await Task.sleep(for: .milliseconds(1))
        }
    }

    @Test func onlyRealChangesArriveAndTheLastOneAlwaysDoes() async throws {
        let database = try HaldenDatabase()
        try write(database, photo("a", at: 1))
        let intervals = Intervals()
        var seen: [LibrarySnapshot] = []
        let observation = database.observeLibrary(pause: { await intervals.pause() }) { seen.append($0) }
        defer { observation.cancel() }
        await eventually { seen.count == 1 }
        #expect(seen[0].all.ids == ["a"])
        await eventually { await intervals.started >= 1 }
        await intervals.end()
        try await settle(database)

        // The same row written again is no change.
        try write(database, photo("a", at: 1))
        // Neither is what concerns only the trash.
        try write(database, photo("t", at: 9) { $0.trashedAt = 5 })
        try await settle(database)
        #expect(seen.count == 1)

        // A hidden photo is not in the library, but screens have to hear of it.
        try write(database, photo("h", at: 3) { $0.hiddenAt = 1 })
        await eventually { seen.count == 2 }
        #expect(seen[1].hidden.map(\.id) == ["h"])
        #expect(seen[1].all.ids == ["a"])

        // Many changes within one interval: one more delivery, with all of them.
        for index in 0..<30 { try write(database, photo("n\(index)", at: Int64(100 + index))) }
        try await settle(database)
        #expect(seen.count == 2)
        await eventually { await intervals.started >= 2 }
        await intervals.end()
        await eventually { seen.count == 3 }
        #expect(seen[2].all.ids.count == 31)
        #expect(seen[2].all.ids.first == "n29")
    }

    @Test func uploadProgressCountsALivePhotoAsOne() async throws {
        let database = try HaldenDatabase()
        #expect(try database.hasPendingUploads() == false)
        try await database.writer.write { db in
            try photo("a", at: 1).insert(db)
            for (role, sent, size) in [("original", 30, 60), ("paired_video", 0, 40)] {
                try UploadItem(
                    assetId: "a", role: role, file: role, mimeType: "image/heic", size: Int64(size),
                    sent: Int64(sent), state: "waiting", attempts: 0, retryAt: 0, createdAt: 1
                ).insert(db)
            }
        }
        #expect(try database.hasPendingUploads())
        try database.setMeta("uploadRound", Data("0".utf8))
        let intervals = Intervals()
        var seen: [UploadProgress] = []
        let observation = database.observeUploads(pause: { await intervals.pause() }) { seen.append($0) }
        defer { observation.cancel() }
        await eventually { seen.count == 1 }
        #expect(seen[0].shares == ["a": 0.3])
        #expect(seen[0].summary.total == 1)
        #expect(seen[0].summary.bytesSent == 30)

        try await database.writer.write { db in try db.execute(sql: "UPDATE upload SET state = 'done'") }
        try await settle(database)
        await eventually { await intervals.started >= 1 }
        await intervals.end()
        await eventually { seen.count >= 2 }
        #expect(seen.last?.shares == [:])
        #expect(seen.last?.summary.done == 1)
        #expect(try database.hasPendingUploads() == false)
    }
}
