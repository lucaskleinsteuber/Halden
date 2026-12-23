import Foundation
import GRDB
import Synchronization

/// Photos in the order a grid shows them, with what a grid needs to know about them already worked
/// out, so showing one costs the main thread nothing that grows with their number.
public struct GridContent: Sendable {
    public let assets: [LocalAsset]
    /// The ids of `assets`, in the same order.
    public let ids: [String]
    private let positions: [String: Int]

    /// `previous`: the content shown before. When the order is the same, its `ids` are kept as
    /// they are, so comparing the two is done without looking at a single one of them.
    public init(_ assets: [LocalAsset], reusing previous: GridContent? = nil) {
        self.assets = assets
        if let previous, previous.ids.count == assets.count,
            zip(previous.ids, assets).allSatisfy({ $0 == $1.id })
        {
            ids = previous.ids
            positions = previous.positions
        } else {
            ids = assets.map(\.id)
            var positions = [String: Int](minimumCapacity: assets.count)
            for (position, id) in ids.enumerated() where positions[id] == nil { positions[id] = position }
            self.positions = positions
        }
    }

    public func asset(_ id: String) -> LocalAsset? {
        positions[id].map { assets[$0] }
    }

    /// Those of `ids` that are here, in the order they are here.
    public func assets(withIds ids: some Sequence<String>) -> [LocalAsset] {
        Set(ids.compactMap { positions[$0] }).sorted().map { assets[$0] }
    }
}

extension Array where Element: Identifiable {
    /// Where the element with this id is, looked for from `hint` outwards: at once when it is
    /// still there or close by.
    public func position(ofID id: Element.ID, near hint: Int) -> Int? {
        guard !isEmpty else { return nil }
        let start = Swift.min(Swift.max(hint, 0), count - 1)
        for distance in 0..<count {
            let (before, after) = (start - distance, start + distance)
            if after < count, self[after].id == id { return after }
            if before >= 0, self[before].id == id { return before }
            if before < 0, after >= count { break }
        }
        return nil
    }
}

/// The rows the library is made from, as fetched.
public struct LibraryRows: Equatable, Sendable {
    /// What the library shows: neither hidden, in the trash nor deleted; newest first.
    public var visible: [LocalAsset]
    /// The hidden photos, newest first: not part of the library, but screens show them, and
    /// have to hear when one of them changes.
    public var hidden: [LocalAsset]

    public init(visible: [LocalAsset], hidden: [LocalAsset]) {
        self.visible = visible
        self.hidden = hidden
    }

    public static func fetch(_ db: Database) throws -> LibraryRows {
        LibraryRows(
            visible: try LocalAsset
                .filter(sql: "trashedAt IS NULL AND deletedAt IS NULL AND hiddenAt IS NULL")
                .order(sql: "takenAt DESC, id")
                .fetchAll(db),
            hidden: try LocalAsset
                .filter(sql: "hiddenAt IS NOT NULL AND trashedAt IS NULL AND deletedAt IS NULL")
                .order(sql: "takenAt DESC, id")
                .fetchAll(db))
    }
}

/// Everything the screens read from the library, worked out away from the main thread. It never
/// changes; a change to the library makes a new one. A class, so that handing it on and telling
/// two apart costs nothing.
public final class LibrarySnapshot: Sendable {
    /// Newest first, without trash and hidden photos.
    public let all: GridContent
    public let hidden: [LocalAsset]
    /// The library with multi-photo bursts collapsed to their cover photo, for the grid.
    public let grid: GridContent
    /// Cover asset id → shot count for bursts with at least two photos.
    public let burstCounts: [String: Int]
    /// The favourites, newest first.
    public let favorites: GridContent
    /// Burst id → its photos, oldest first, for bursts with at least two.
    private let bursts: [String: [LocalAsset]]

    public static let empty = LibrarySnapshot(LibraryRows(visible: [], hidden: []))

    public init(_ rows: LibraryRows, reusing previous: LibrarySnapshot? = nil) {
        let assets = rows.visible
        all = GridContent(assets, reusing: previous?.all)
        hidden = rows.hidden
        let stacks = Bursts.collapse(assets)
        var counts: [String: Int] = [:]
        var bursts: [String: [LocalAsset]] = [:]
        for stack in stacks where stack.count > 1 {
            counts[stack.cover.id] = stack.count
            if let burst = stack.burstId {
                bursts[burst] = stack.memberIds.compactMap { [all] in all.asset($0) }
                    .sorted { ($0.takenAt, $0.id) < ($1.takenAt, $1.id) }
            }
        }
        burstCounts = counts
        self.bursts = bursts
        // Without a burst the grid shows the library itself.
        grid = counts.isEmpty ? all : GridContent(stacks.map(\.cover), reusing: previous?.grid)
        favorites = GridContent(assets.filter { $0.favoriteAt != nil }, reusing: previous?.favorites)
    }

    /// The photos of `asset`'s burst, oldest first; `[asset]` when it stands alone.
    public func burstMembers(of asset: LocalAsset) -> [LocalAsset] {
        guard !asset.isVideo, let burst = asset.burstId, let members = bursts[burst] else { return [asset] }
        return members
    }
}

/// How far the uploads are.
public struct UploadProgress: Sendable, Equatable {
    /// Uploads not finished yet, by asset id: how much of the file the server has (0…1).
    public var shares: [String: Double]
    public var summary: UploadSummary

    /// The columns of an unfinished upload that the progress is made from.
    struct Row: Decodable, FetchableRecord, Sendable {
        var assetId: String
        var sent: Int64
        var size: Int64
    }

    init(rows: [Row], summary: UploadSummary) {
        // A Live Photo is two uploads: the grid shows them as one, by their bytes.
        var bytes: [String: (sent: Int64, size: Int64)] = [:]
        for row in rows {
            let before = bytes[row.assetId] ?? (0, 0)
            bytes[row.assetId] = (before.sent + row.sent, before.size + row.size)
        }
        shares = bytes.mapValues { $0.size > 0 ? Double($0.sent) / Double($0.size) : 0 }
        self.summary = summary
    }
}

/// Passes values on to the main thread, but not too often: the first at once, and while more
/// keep coming, the newest of them once per interval. The last one always arrives.
@MainActor
public final class Bundler<Value: Sendable> {
    private let pause: @Sendable () async -> Void
    private let deliver: (Value) -> Void
    private var waiting: Value?
    private var holding = false

    /// About four times a second.
    public nonisolated static var standardPause: @Sendable () async -> Void {
        { try? await Task.sleep(for: .milliseconds(250)) }
    }

    /// `pause` waits out one interval (tests decide themselves when it is over).
    public init(
        pause: @escaping @Sendable () async -> Void = Bundler.standardPause,
        deliver: @escaping (Value) -> Void
    ) {
        self.pause = pause
        self.deliver = deliver
    }

    public func submit(_ value: Value) {
        if holding {
            waiting = value
            return
        }
        holding = true
        deliver(value)
        Task { [weak self, pause] in
            repeat { await pause() } while self?.passOn() == true
        }
    }

    /// The interval is over: what has waited goes on, and another interval starts.
    private func passOn() -> Bool {
        guard let value = waiting else {
            holding = false
            return false
        }
        waiting = nil
        deliver(value)
        return true
    }
}

extension HaldenDatabase {
    /// The library as it is now and again whenever something in it changes: fetched and worked
    /// out away from the main thread, only passed on when a photo differs, and bundled.
    @MainActor
    public func observeLibrary(
        pause: @escaping @Sendable () async -> Void = Bundler<LibrarySnapshot>.standardPause,
        onChange: @escaping @MainActor (LibrarySnapshot) -> Void
    ) -> AnyDatabaseCancellable {
        let bundler = Bundler<LibrarySnapshot>(pause: pause) { onChange($0) }
        let last = LastSnapshot()
        // The tables read are always the same, so GRDB can fetch without holding up writes, and
        // fetches once for the changes that come while it is fetching.
        return
            ValueObservation
            .trackingConstantRegion { db in try LibraryRows.fetch(db) }
            .removeDuplicates()
            .map { rows in last.next(rows) }
            .start(in: writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { snapshot in
                MainActor.assumeIsolated { bundler.submit(snapshot) }
            }
    }

    /// The uploads' progress and the round's summary, bundled like the library.
    @MainActor
    public func observeUploads(
        pause: @escaping @Sendable () async -> Void = Bundler<UploadProgress>.standardPause,
        onChange: @escaping @MainActor (UploadProgress) -> Void
    ) -> AnyDatabaseCancellable {
        let bundler = Bundler<UploadProgress>(pause: pause) { onChange($0) }
        return
            ValueObservation
            .trackingConstantRegion { db in
                (
                    try UploadProgress.Row.fetchAll(
                        db, sql: "SELECT assetId, sent, size FROM upload WHERE state <> 'done'"),
                    try HaldenDatabase.uploadSummary(db)
                )
            }
            .map { rows, summary in UploadProgress(rows: rows, summary: summary) }
            .start(in: writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { progress in
                MainActor.assumeIsolated { bundler.submit(progress) }
            }
    }

    /// Whether anything waits to be uploaded, without reading the queue.
    public func hasPendingUploads() throws -> Bool {
        try writer.read { db in
            try Bool.fetchOne(db, sql: "SELECT EXISTS (SELECT 1 FROM upload WHERE state <> 'done')") ?? false
        }
    }
}

/// The snapshot made last, whose unchanged parts the next one takes over.
private final class LastSnapshot: Sendable {
    private let snapshot = Mutex<LibrarySnapshot?>(nil)

    func next(_ rows: LibraryRows) -> LibrarySnapshot {
        snapshot.withLock { previous in
            let next = LibrarySnapshot(rows, reusing: previous)
            previous = next
            return next
        }
    }
}
