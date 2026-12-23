import Foundation
import Testing

@testable import HaldenKit

/// What the main thread does for one change to a big library. A measurement, not a check: run it
/// with `HALDEN_MEASURE=1 swift test -c release -Xswiftc -enable-testing --filter MainThreadCost`.
@Suite(.enabled(if: ProcessInfo.processInfo.environment["HALDEN_MEASURE"] != nil)) struct MainThreadCostTests {
    static func library(_ count: Int) -> [LocalAsset] {
        (0..<count).map { index in
            var asset = LocalAsset(
                id: String(format: "00000000-0000-4000-8000-%012d", index), kind: index % 17 == 0 ? "video" : "photo",
                takenAt: 1_795_443_730_000 - Int64(index) * 3_600_000, width: 4032, height: 3024)
            asset.thumbnailSha256 = String(format: "%064x", index)
            asset.backedUp = index % 9 != 0
            if index % 50 < 3 { asset.burstId = "burst-\(index / 50)" }
            if index % 40 == 0 { asset.favoriteAt = 1 }
            return asset
        }
    }

    static func time(_ name: String, runs: Int = 15, _ work: () throws -> Void) rethrows {
        var times: [Double] = []
        let clock = ContinuousClock()
        for _ in 0..<runs {
            let spent = try clock.measure { try work() }
            times.append(Double(spent.components.attoseconds) / 1e15 + Double(spent.components.seconds) * 1000)
        }
        times.sort()
        print(String(format: "MEASURE %@: %.3f ms (median of %d)", name, times[runs / 2], runs))
    }

    @Test func mainThreadBefore() throws {
        // Two fetches, as two observations would see them: equal content in separate memory.
        let old = Self.library(50_000)
        var new = Self.library(50_000)
        new[25_000].backedUp.toggle()
        var assets: [String: LocalAsset] = [:]
        for asset in old { assets[asset.id] = asset }
        let shownIds = old.map(\.id)
        Self.time("before: AppModel.observe on main (collapse, counts, favourites)") {
            let stacks = Bursts.collapse(new)
            let grid = stacks.map(\.cover)
            var counts: [String: Int] = [:]
            for stack in stacks where stack.count > 1 { counts[stack.cover.id] = stack.count }
            let favorites = new.filter { $0.favoriteAt != nil }
            precondition(grid.count > 0 && favorites.count > 0 && !counts.isEmpty)
        }
        let grid = Bursts.collapse(new).map(\.cover)
        Self.time("before: GridController.show on main (dictionary, ids, changed)") {
            var byId: [String: LocalAsset] = [:]
            byId.reserveCapacity(grid.count)
            var changed = Set<String>()
            for asset in grid {
                if let old = assets[asset.id], old != asset { changed.insert(asset.id) }
                byId[asset.id] = asset
            }
            precondition(grid.map(\.id) != shownIds && !byId.isEmpty)
        }
        let database = try HaldenDatabase()
        try database.writer.write { db in
            for index in 0..<5_000 {
                var asset = old[index]
                asset.backedUp = false
                try asset.insert(db)
                try UploadItem(
                    assetId: asset.id, file: "f", mimeType: "image/heic", size: 1_000_000, sent: 0, state: "waiting",
                    attempts: 0, retryAt: 0, createdAt: 1
                ).insert(db)
            }
        }
        let items = try database.pendingUploads()
        try Self.time("before: upload change on main, 5,000 waiting (sums, summary query)") {
            var progress: [String: (sent: Int64, size: Int64)] = [:]
            for item in items {
                let before = progress[item.assetId] ?? (0, 0)
                progress[item.assetId] = (before.sent + item.sent, before.size + item.size)
            }
            let shares = progress.mapValues { $0.size > 0 ? Double($0.sent) / Double($0.size) : 0 }
            let summary = try database.uploadSummary()
            precondition(shares.count == summary.total)
        }
    }

    /// The same changes as above, with the work moved away: what is left to the main thread is
    /// to take the snapshot and look up the photos on screen.
    @Test func mainThreadAfter() throws {
        let old = Self.library(50_000)
        var new = Self.library(50_000)
        new[25_000].backedUp.toggle()
        let before = LibrarySnapshot(LibraryRows(visible: old, hidden: []))
        var after = before
        Self.time("after: building the snapshot (away from the main thread)") {
            after = LibrarySnapshot(LibraryRows(visible: new, hidden: []), reusing: before)
        }
        let visible = Array(after.grid.ids[100..<130])
        var kept = before
        var version = 0
        Self.time("after: main thread per change (assign, compare ids, 30 cells on screen)") {
            for _ in 0..<1 {
                precondition(after !== kept)
                let same = after.grid.ids == kept.grid.ids
                kept = after
                version += 1
                let found = visible.compactMap { kept.grid.asset($0) }
                precondition(same && found.count == visible.count && kept.burstCounts.count > 0)
                kept = before
            }
        }
        var added = new
        added.insert(Self.library(1)[0], at: 0)
        added[0].id = "new"
        let grown = LibrarySnapshot(LibraryRows(visible: added, hidden: []), reusing: before)
        Self.time("after: main thread for a photo taken, without UIKit's apply") {
            let same = grown.grid.ids == before.grid.ids
            let found = visible.compactMap { grown.grid.asset($0) }
            precondition(!same && found.count == visible.count)
        }
        let rows = (0..<5_000).map { UploadProgress.Row(assetId: "a\($0)", sent: 0, size: 1_000_000) }
        let progress = UploadProgress(rows: rows, summary: UploadSummary(total: 5_000))
        let previous = UploadProgress(rows: rows, summary: UploadSummary(total: 5_000)).shares
        Self.time("after: upload change on main, 5,000 waiting") {
            precondition(progress.shares == previous && progress.summary.total == 5_000)
        }
    }
}
