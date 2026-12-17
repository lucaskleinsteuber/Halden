import Foundation

// Duplicates and similar photos: the server finds photos that show the same picture (a copy from a
// messenger, a smaller or cropped copy, a screenshot of a photo) by the picture alone, and series of
// near-identical shots. Merging keeps the best file and gives it what the copies knew (date, place,
// title, albums, favourite, people); the copies go to Recently Deleted. A series keeps the photos
// chosen and deletes the rest. All of it needs the server: nothing is queued offline.

// MARK: What comes from the server

public enum DuplicateKind: String, Codable, Sendable, Hashable {
    /// The same picture in several files.
    case duplicate
    /// A series of near-identical shots.
    case similar
}

/// One photo of a group, with what the server knows about its file.
public struct DuplicatePhoto: Codable, Sendable, Equatable, Hashable, Identifiable {
    public var id: String
    public var width: Int?
    public var height: Int?
    public var bytes: Int64
    /// `heic`, `jpeg`, `png`, `dng`, `webp`, …
    public var format: String
    /// `camera` (the camera's file), `screenshot` or `copy` (a file without the camera's data).
    public var origin: String
    /// What it would take from the others if it were kept: `date`, `place`, `title`,
    /// `description`, `favorite`, `albums`, `people`.
    public var takes: [String]
    /// How good the photo is, for series: higher is better.
    public var quality: Double?

    public init(
        id: String, width: Int? = nil, height: Int? = nil, bytes: Int64 = 0, format: String = "jpeg",
        origin: String = "camera", takes: [String] = [], quality: Double? = nil
    ) {
        self.id = id
        self.width = width
        self.height = height
        self.bytes = bytes
        self.format = format
        self.origin = origin
        self.takes = takes
        self.quality = quality
    }
}

/// A group of duplicates, or a series.
public struct DuplicateGroup: Codable, Sendable, Equatable, Hashable, Identifiable {
    /// Stays the same while the group does.
    public var id: String
    /// The photos the server suggests keeping (one).
    public var keep: [String]
    /// Duplicates: the one to keep first, then the rest. Series: in time order.
    public var photos: [DuplicatePhoto]
    /// One photo is a part cut out of another (`nil`: not told, older servers).
    public var cropped: Bool?

    public init(id: String, keep: [String], photos: [DuplicatePhoto], cropped: Bool? = nil) {
        self.id = id
        self.keep = keep
        self.photos = photos
        self.cropped = cropped
    }

    public var isCropped: Bool { cropped == true }

    /// The photo suggested for keeping.
    public var suggested: String { keep.first ?? photos.first?.id ?? id }

    public func photo(_ id: String) -> DuplicatePhoto? { photos.first { $0.id == id } }
}

/// How many groups each list has; `checking` photos are still to be looked at.
public struct DuplicateSummary: Codable, Sendable, Equatable {
    public var enabled: Bool
    public var duplicateGroups: Int
    public var duplicatePhotos: Int
    public var similarGroups: Int
    public var similarPhotos: Int
    public var checking: Int

    public init(
        enabled: Bool = true, duplicateGroups: Int = 0, duplicatePhotos: Int = 0, similarGroups: Int = 0,
        similarPhotos: Int = 0, checking: Int = 0
    ) {
        self.enabled = enabled
        self.duplicateGroups = duplicateGroups
        self.duplicatePhotos = duplicatePhotos
        self.similarGroups = similarGroups
        self.similarPhotos = similarPhotos
        self.checking = checking
    }
}

/// A group to merge: the photo to keep and its copies.
public struct MergeGroup: Codable, Sendable, Equatable {
    public var keep: String
    public var copies: [String]

    public init(keep: String, copies: [String]) {
        self.keep = keep
        self.copies = copies
    }
}

/// What a merge did: the copies now in Recently Deleted, and the groups that were left alone
/// (their photos changed meanwhile), named by the photo that was to be kept.
public struct MergeOutcome: Codable, Sendable, Equatable {
    public var merged: Int
    public var trashed: [String]
    public var skipped: [String]

    public init(merged: Int, trashed: [String], skipped: [String]) {
        self.merged = merged
        self.trashed = trashed
        self.skipped = skipped
    }
}

private struct DuplicateList: Codable { var groups: [DuplicateGroup] }
private struct MergeBody: Codable { var groups: [MergeGroup] }
private struct DismissBody: Codable {
    var ids: [String]
    var kind: DuplicateKind
}
private struct Dismissed: Codable { var pairs: Int }
private struct ResolveBody: Codable {
    var keep: [String]
    var trash: [String]
}
private struct Resolved: Codable { var trashed: Int }

extension DuplicateGroup {
    /// Ids in lower case, as the phone keeps them.
    fileprivate var lowercased: DuplicateGroup {
        var group = self
        group.id = id.lowercased()
        group.keep = keep.map { $0.lowercased() }
        group.photos = photos.map { photo in
            var photo = photo
            photo.id = photo.id.lowercased()
            return photo
        }
        return group
    }
}

extension APIClient {
    public func duplicates(_ kind: DuplicateKind) async throws -> [DuplicateGroup] {
        let list: DuplicateList = try await get("duplicates", query: [URLQueryItem(name: "kind", value: kind.rawValue)])
        return list.groups.map(\.lowercased)
    }

    public func duplicateSummary() async throws -> DuplicateSummary {
        try await get("duplicates/summary")
    }

    /// Merges each group into its photo to keep (at most 500 groups at once).
    public func mergeDuplicates(_ groups: [MergeGroup]) async throws -> MergeOutcome {
        var outcome: MergeOutcome = try await call("POST", "duplicates/merge", json: MergeBody(groups: groups))
        outcome.trashed = outcome.trashed.map { $0.lowercased() }
        outcome.skipped = outcome.skipped.map { $0.lowercased() }
        return outcome
    }

    /// "Not Duplicates" (or "not a series"): these photos are never offered together again.
    @discardableResult
    public func dismissDuplicates(_ ids: [String], kind: DuplicateKind) async throws -> Int {
        let result: Dismissed = try await call("POST", "duplicates/dismiss", json: DismissBody(ids: ids, kind: kind))
        return result.pairs
    }

    /// Keeps some photos of a series and moves the rest to Recently Deleted.
    @discardableResult
    public func resolveSimilar(keep: [String], trash: [String]) async throws -> Int {
        let result: Resolved = try await call("POST", "similar/resolve", json: ResolveBody(keep: keep, trash: trash))
        return result.trashed
    }
}

// MARK: Choices and words

public enum Duplicates {
    /// The most groups one merge request takes (the server's limit).
    public static let groupsPerRequest = 500

    /// What merging a group sends, keeping `keep` (the suggestion when `nil` or not in the group).
    public static func merge(_ group: DuplicateGroup, keeping keep: String? = nil) -> MergeGroup {
        let kept = keep.flatMap { group.photo($0)?.id } ?? group.suggested
        return MergeGroup(keep: kept, copies: group.photos.map(\.id).filter { $0 != kept })
    }

    /// The groups "Merge All" takes: those with a part cut out of a picture are left to be
    /// looked at one by one.
    public static func mergeableAtOnce(_ groups: [DuplicateGroup]) -> [DuplicateGroup] {
        groups.filter { !$0.isCropped }
    }

    /// "Merge All": every group with its chosen photo, in requests the server takes.
    public static func mergeAll(_ groups: [DuplicateGroup], choices: [String: String] = [:]) -> [[MergeGroup]] {
        let all = groups.map { merge($0, keeping: choices[$0.id]) }
        return stride(from: 0, to: all.count, by: groupsPerRequest).map {
            Array(all[$0..<min($0 + groupsPerRequest, all.count)])
        }
    }

    /// "Takes the date and place from the copy": what the photo kept gets from the others, or
    /// `nil` when it needs nothing.
    public static func takesLine(_ takes: [String], copies: Int) -> String? {
        let order = ["date", "place", "title", "description", "favorite", "albums", "people"]
        let words: [String] = order.filter(takes.contains).map {
            switch $0 {
            case "date": "the date"
            case "place": "the place"
            case "title": "the title"
            case "description": "the description"
            case "favorite": "the favourite"
            case "albums": "the albums"
            default: "the people"
            }
        }
        guard !words.isEmpty else { return nil }
        let list: String
        switch words.count {
        case 1: list = words[0]
        case 2: list = "\(words[0]) and \(words[1])"
        default: list = words.dropLast().joined(separator: ", ") + " and " + words.last!
        }
        // "the date, the place and the albums" reads long; one "the" is enough.
        let short = words.count > 1 ? "the " + list.replacingOccurrences(of: "the ", with: "") : list
        return "Takes \(short) from the \(copies == 1 ? "copy" : "copies")"
    }

    /// "4032 × 3024 · 3.2 MB · HEIC · Camera".
    public static func details(_ photo: DuplicatePhoto) -> String {
        var parts: [String] = []
        if let width = photo.width, let height = photo.height { parts.append("\(width) × \(height)") }
        if photo.bytes > 0 {
            parts.append(ByteCountFormatter.string(fromByteCount: photo.bytes, countStyle: .file))
        }
        parts.append(photo.format.uppercased())
        parts.append(origin(photo.origin))
        return parts.joined(separator: " · ")
    }

    public static func origin(_ origin: String) -> String {
        switch origin {
        case "camera": "Camera"
        case "screenshot": "Screenshot"
        default: "Copy"
        }
    }

    /// The series' button: "Keep 1, Delete 7" (or "Keep All" when nothing is deleted).
    public static func resolveTitle(keep: Int, delete: Int) -> String {
        delete == 0 ? "Keep All" : "Keep \(keep), Delete \(delete)"
    }

    /// The photos to delete from a series when `keep` are kept.
    public static func toDelete(_ group: DuplicateGroup, keeping keep: Set<String>) -> [String] {
        group.photos.map(\.id).filter { !keep.contains($0) }
    }

    /// The groups left after some were merged or resolved (their photos gone).
    public static func remaining(_ groups: [DuplicateGroup], without gone: Set<String>) -> [DuplicateGroup] {
        groups.compactMap { group in
            let left = group.photos.filter { !gone.contains($0.id) }
            guard left.count > 1 else { return nil }
            var group = group
            group.photos = left
            group.keep = group.keep.filter { id in left.contains { $0.id == id } }
            return group
        }
    }
}
