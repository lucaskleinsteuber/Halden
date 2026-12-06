import Foundation

// Search: the server finds photos by plain English words, by the text in them and by filters
// (`POST /search`). The search field holds words and marks ("tokens": a person, a place, a year or
// month, a kind of photo, favourites); this turns them into a search, suggests marks while typing,
// keeps the recent searches, and applies the filters on the phone when there is no server.

// MARK: What is sent and what comes back

/// A circle on the map to search in.
public struct SearchPlace: Codable, Sendable, Equatable, Hashable {
    public var lat: Double
    public var lon: Double
    public var radiusM: Double

    public init(lat: Double, lon: Double, radiusM: Double) {
        self.lat = lat
        self.lon = lon
        self.radiusM = radiusM
    }
}

/// A search as the server takes it: everything is optional, all that is given must hold.
public struct SearchQuery: Codable, Sendable, Equatable {
    public var q: String?
    public var people: [String]?
    public var place: SearchPlace?
    /// `takenAt` from (inclusive) and to (exclusive), in milliseconds.
    public var from: Int64?
    public var to: Int64?
    public var kinds: [String]?
    public var favorite: Bool?
    public var limit: Int?

    public init(
        q: String? = nil, people: [String]? = nil, place: SearchPlace? = nil, from: Int64? = nil, to: Int64? = nil,
        kinds: [String]? = nil, favorite: Bool? = nil, limit: Int? = nil
    ) {
        self.q = q
        self.people = people
        self.place = place
        self.from = from
        self.to = to
        self.kinds = kinds
        self.favorite = favorite
        self.limit = limit
    }

    public var hasWords: Bool { !(q ?? "").trimmingCharacters(in: .whitespaces).isEmpty }

    public var isEmpty: Bool {
        !hasWords && (people ?? []).isEmpty && place == nil && from == nil && to == nil && (kinds ?? []).isEmpty
            && favorite == nil
    }

    /// Only filters the phone knows itself: no words, no people.
    public var worksOnThePhone: Bool { !hasWords && (people ?? []).isEmpty }
}

/// One photo found; `text` is the line read in it that matched, for text matches.
public struct SearchHit: Codable, Sendable, Equatable {
    public var id: String
    public var text: String?

    public init(id: String, text: String? = nil) {
        self.id = id
        self.text = text
    }
}

/// Best first. `understood` is `false` when the server has no search model: the words were then
/// looked for only in the text and titles.
public struct SearchResult: Codable, Sendable, Equatable {
    public var results: [SearchHit]
    public var understood: Bool
}

/// How far the server is with making the account's photos searchable.
public struct SearchStatus: Codable, Sendable, Equatable {
    /// Search by what photos show works (a search model is installed).
    public var enabled: Bool
    /// Text in photos is read.
    public var text: Bool
    public var model: String?
    public var textModel: String?
    public var total: Int
    public var searchable: Int
    public var textDone: Int
    public var etaSeconds: Int?

    public init(
        enabled: Bool, text: Bool, model: String? = nil, textModel: String? = nil, total: Int, searchable: Int,
        textDone: Int, etaSeconds: Int? = nil
    ) {
        self.enabled = enabled
        self.text = text
        self.model = model
        self.textModel = textModel
        self.total = total
        self.searchable = searchable
        self.textDone = textDone
        self.etaSeconds = etaSeconds
    }

    /// Photos done with everything that is switched on.
    public var ready: Int {
        switch (enabled, text) {
        case (true, true): min(searchable, textDone)
        case (true, false): searchable
        case (false, true): textDone
        case (false, false): total
        }
    }

    public var done: Bool { ready >= total }

    /// "12,400 of 20,000 photos searchable · about 3 hours left", or `nil` when all are.
    public var progressLine: String? {
        guard !done else { return nil }
        let line = "\(ready.formatted()) of \(total.formatted()) photos searchable"
        guard let etaSeconds else { return line }
        return "\(line) · \(Self.timeLeft(seconds: etaSeconds))"
    }

    /// "about 3 hours left", "about 20 minutes left", "less than a minute left".
    public static func timeLeft(seconds: Int) -> String {
        switch seconds {
        case ..<60: return "less than a minute left"
        case ..<3600:
            let minutes = Int((Double(seconds) / 60).rounded())
            return minutes == 1 ? "about a minute left" : "about \(minutes) minutes left"
        case ..<172_800:
            let hours = Int((Double(seconds) / 3600).rounded())
            return hours == 1 ? "about an hour left" : "about \(hours) hours left"
        default:
            return "about \(Int((Double(seconds) / 86_400).rounded())) days left"
        }
    }
}

extension APIClient {
    public func search(_ query: SearchQuery) async throws -> SearchResult {
        var result: SearchResult = try await call("POST", "search", json: query)
        result.results = result.results.map { SearchHit(id: $0.id.lowercased(), text: $0.text) }
        return result
    }

    public func searchStatus() async throws -> SearchStatus {
        try await get("search/status")
    }
}

// MARK: Marks in the search field

/// The kinds of photos the server can filter by.
public enum SearchKind: String, Codable, CaseIterable, Sendable, Hashable {
    case photo, video, live, burst, selfie, panorama, screenshot, document, slowmo, timelapse, cinematic, spatial
    case screenRecording = "screen_recording"

    public var title: String {
        switch self {
        case .photo: "Photos"
        case .video: "Videos"
        case .live: "Live Photos"
        case .burst: "Bursts"
        case .selfie: "Selfies"
        case .panorama: "Panoramas"
        case .screenshot: "Screenshots"
        case .document: "Documents"
        case .slowmo: "Slo-mo"
        case .timelapse: "Time-lapse"
        case .cinematic: "Cinematic"
        case .spatial: "Spatial"
        case .screenRecording: "Screen Recordings"
        }
    }

    public var symbol: String {
        switch self {
        case .photo: "photo"
        case .video: "video"
        case .live: "livephoto"
        case .burst: "square.stack.3d.down.right"
        case .selfie: "person.crop.square"
        case .panorama: "pano"
        case .screenshot: "camera.viewfinder"
        case .document: "doc.text.viewfinder"
        case .slowmo: "slowmo"
        case .timelapse: "timelapse"
        case .cinematic: "film"
        case .spatial: "pano.badge.play"
        case .screenRecording: "record.circle"
        }
    }

    /// Words that suggest it while typing.
    var words: [String] {
        switch self {
        case .photo: ["photos", "pictures", "images"]
        case .video: ["videos", "movies"]
        case .live: ["live photos"]
        case .burst: ["bursts"]
        case .selfie: ["selfies"]
        case .panorama: ["panoramas"]
        case .screenshot: ["screenshots"]
        case .document: ["documents", "scans"]
        case .slowmo: ["slo-mo", "slowmo", "slow motion"]
        case .timelapse: ["time-lapse", "timelapse"]
        case .cinematic: ["cinematic"]
        case .spatial: ["spatial"]
        case .screenRecording: ["screen recordings"]
        }
    }

    /// As the server decides it (`library/search.rs`).
    public func matches(_ asset: LocalAsset) -> Bool {
        switch self {
        case .photo: asset.kind == "photo"
        case .video: asset.isVideo
        case .live: asset.isLivePhoto
        case .burst: !asset.isVideo && asset.burstId != nil
        case .selfie, .panorama, .screenshot, .document, .slowmo, .timelapse, .cinematic, .spatial,
            .screenRecording:
            asset.captureMode == rawValue
        }
    }
}

/// A place with a name, to search in.
public struct NamedPlace: Sendable, Hashable, Codable {
    public var name: String
    public var area: SearchPlace

    public init(name: String, area: SearchPlace) {
        self.name = name
        self.area = area
    }
}

/// A mark in the search field.
public enum SearchToken: Codable, Sendable, Hashable, Identifiable {
    case person(id: String, name: String)
    case place(NamedPlace)
    case year(Int)
    case month(year: Int, month: Int)
    case kind(SearchKind)
    case favorites

    public var id: String {
        switch self {
        case .person(let id, _): "person-\(id)"
        case .place(let place): "place-\(place.name)"
        case .year(let year): "year-\(year)"
        case .month(let year, let month): "month-\(year)-\(month)"
        case .kind(let kind): "kind-\(kind.rawValue)"
        case .favorites: "favorites"
        }
    }

    public var title: String {
        switch self {
        case .person(_, let name): name
        case .place(let place): place.name
        case .year(let year): String(year)
        case .month(let year, let month): "\(Search.months[month - 1]) \(year)"
        case .kind(let kind): kind.title
        case .favorites: "Favourites"
        }
    }

    public var symbol: String {
        switch self {
        case .person: "person.crop.circle"
        case .place: "mappin.and.ellipse"
        case .year, .month: "calendar"
        case .kind(let kind): kind.symbol
        case .favorites: "heart"
        }
    }
}

/// A mark offered while typing; choosing it takes what matched out of the text.
public struct SearchSuggestion: Sendable, Hashable, Identifiable {
    public var token: SearchToken
    /// What is left in the search field once it is chosen.
    public var remainingText: String

    public var id: String { token.id }
}

/// A search as the field shows it, for "Recent".
public struct RecentSearch: Codable, Sendable, Hashable, Identifiable {
    public var text: String
    public var tokens: [SearchToken]

    public init(text: String, tokens: [SearchToken]) {
        self.text = text.trimmingCharacters(in: .whitespaces)
        self.tokens = tokens
    }

    public var id: String { (tokens.map(\.id) + [text.lowercased()]).joined(separator: "|") }

    public var title: String { (tokens.map(\.title) + [text]).filter { !$0.isEmpty }.joined(separator: " ") }

    public var isEmpty: Bool { text.isEmpty && tokens.isEmpty }
}

public enum Search {
    /// Month names as marks show them (the app speaks English).
    static let months = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
        "November", "December",
    ]
    /// Recent searches kept.
    public static let recentCount = 10
    /// Marks offered at once while typing.
    static let suggestionCount = 8

    /// The search the field describes. Several people: all of them; several dates: from the first
    /// to the last; several places: the last one.
    public static func query(text: String, tokens: [SearchToken], calendar: Calendar = .current) -> SearchQuery {
        var query = SearchQuery()
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if !words.isEmpty { query.q = words }
        var people: [String] = []
        var kinds: [String] = []
        for token in tokens {
            switch token {
            case .person(let id, _): if !people.contains(id) { people.append(id) }
            case .place(let place): query.place = place.area
            case .year(let year):
                widen(&query, start(calendar, year, 1), start(calendar, year + 1, 1))
            case .month(let year, let month):
                let next = month == 12 ? (year + 1, 1) : (year, month + 1)
                widen(&query, start(calendar, year, month), start(calendar, next.0, next.1))
            case .kind(let kind): if !kinds.contains(kind.rawValue) { kinds.append(kind.rawValue) }
            case .favorites: query.favorite = true
            }
        }
        if !people.isEmpty { query.people = people }
        if !kinds.isEmpty { query.kinds = kinds }
        return query
    }

    private static func start(_ calendar: Calendar, _ year: Int, _ month: Int) -> Int64 {
        let date = calendar.date(from: DateComponents(year: year, month: month, day: 1)) ?? Date(timeIntervalSince1970: 0)
        return Int64((date.timeIntervalSince1970 * 1000).rounded())
    }

    private static func widen(_ query: inout SearchQuery, _ from: Int64, _ to: Int64) {
        query.from = min(query.from ?? from, from)
        query.to = max(query.to ?? to, to)
    }

    /// Marks for what is being typed: people, places, kinds, favourites, years and months that
    /// match the whole text, its last word or its last two words. Ones already chosen aren't offered.
    public static func suggestions(
        for text: String, people: [Person], places: [NamedPlace], chosen: [SearchToken] = [], now: Date = Date(),
        calendar: Calendar = .current
    ) -> [SearchSuggestion] {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return [] }
        let words = trimmed.split(separator: " ").map(String.init)
        var fragments: [(fragment: String, rest: String)] = [(trimmed, "")]
        if words.count > 2 {
            fragments.append((words.suffix(2).joined(separator: " "), words.dropLast(2).joined(separator: " ")))
        }
        if words.count > 1 { fragments.append((words.last!, words.dropLast().joined(separator: " "))) }
        let taken = Set(chosen.map(\.id))
        var found: [SearchSuggestion] = []
        var seen = Set<String>()
        for (fragment, rest) in fragments {
            for token in tokens(matching: fold(fragment), people: people, places: places, now: now, calendar: calendar)
            where !taken.contains(token.id) && !seen.contains(token.id) {
                seen.insert(token.id)
                found.append(SearchSuggestion(token: token, remainingText: rest))
            }
        }
        return Array(found.prefix(suggestionCount))
    }

    private static func fold(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
    }

    /// The text, or one of its words, begins with `fragment`.
    private static func starts(_ text: String, with fragment: String) -> Bool {
        let folded = fold(text)
        return folded.hasPrefix(fragment) || folded.split(separator: " ").contains { $0.hasPrefix(fragment) }
    }

    private static func tokens(
        matching fragment: String, people: [Person], places: [NamedPlace], now: Date, calendar: Calendar
    ) -> [SearchToken] {
        guard fragment.count >= 2 else { return [] }
        var found: [SearchToken] = []
        let named = people.filter { !$0.hidden && $0.name != nil }.sorted { $0.photoCount > $1.photoCount }
        for person in named where starts(person.name!, with: fragment) {
            found.append(.person(id: person.id, name: person.name!))
            if found.count >= 4 { break }
        }
        found += places.filter { starts($0.name, with: fragment) }.prefix(4).map { .place($0) }
        if fragment.count >= 3 {
            if ["favourites", "favorites", "hearts"].contains(where: { $0.hasPrefix(fragment) }) {
                found.append(.favorites)
            }
            for kind in SearchKind.allCases
            where kind.words.contains(where: { $0.hasPrefix(fragment) }) {
                found.append(.kind(kind))
            }
        }
        found += dates(matching: fragment, now: now, calendar: calendar)
        return found
    }

    /// "2024" or "202" → years; "may", "mai 2024", "march 23" → months (English or the phone's
    /// language). Never in the future.
    static func dates(matching fragment: String, now: Date, calendar: Calendar) -> [SearchToken] {
        let thisYear = calendar.component(.year, from: now)
        let thisMonth = calendar.component(.month, from: now)
        if fragment.allSatisfy(\.isNumber) {
            guard (2...4).contains(fragment.count) else { return [] }
            return stride(from: thisYear, through: 1990, by: -1).filter { String($0).hasPrefix(fragment) }.prefix(4)
                .map { .year($0) }
        }
        let parts = fragment.split(separator: " ")
        guard (1...2).contains(parts.count), parts[0].count >= 3, parts[0].allSatisfy(\.isLetter) else { return [] }
        let local = calendar.monthSymbols.map(fold)
        let english = months.map(fold)
        guard
            let month = (0..<12).first(where: { english[$0].hasPrefix(parts[0]) || local[$0].hasPrefix(parts[0]) })
        else { return [] }
        if parts.count == 2 {
            guard let year = Int(parts[1]) else { return [] }
            let full = parts[1].count == 2 ? 2000 + year : year
            guard parts[1].count == 2 || parts[1].count == 4, full <= thisYear else { return [] }
            return [.month(year: full, month: month + 1)]
        }
        let latest = month + 1 <= thisMonth ? thisYear : thisYear - 1
        return (0..<3).map { .month(year: latest - $0, month: month + 1) }
    }

    /// Without the server: the photos that pass the filters (no words, no people), in the given
    /// order. Hidden photos and the trash are never found.
    public static func filter(_ library: [LocalAsset], by query: SearchQuery) -> [LocalAsset] {
        let kinds = (query.kinds ?? []).compactMap(SearchKind.init(rawValue:))
        return library.filter { asset in
            guard asset.hiddenAt == nil, asset.trashedAt == nil, asset.deletedAt == nil else { return false }
            if let from = query.from, asset.takenAt < from { return false }
            if let to = query.to, asset.takenAt >= to { return false }
            if query.favorite == true, asset.favoriteAt == nil { return false }
            if !kinds.isEmpty, !kinds.contains(where: { $0.matches(asset) }) { return false }
            if let place = query.place {
                guard let latitude = asset.latitude, let longitude = asset.longitude,
                    Trips.distance((latitude, longitude), (place.lat, place.lon)) * 1000 <= place.radiusM
                else { return false }
            }
            return true
        }
    }

    /// Places to search in from the names the phone looked up (`"lat,lon"` → name): one per name,
    /// around all its spots, at least 15 km across, at most 100.
    public static func places(from names: [String: String]) -> [NamedPlace] {
        var spots: [String: [(Double, Double)]] = [:]
        for (key, name) in names {
            let parts = key.split(separator: ",").compactMap { Double($0) }
            guard parts.count == 2, !name.isEmpty else { continue }
            spots[name, default: []].append((parts[0], parts[1]))
        }
        var places: [NamedPlace] = []
        for (name, points) in spots {
            let count = Double(points.count)
            var latitude = 0.0
            var longitude = 0.0
            for point in points {
                latitude += point.0 / count
                longitude += point.1 / count
            }
            var farthest = 0.0
            for point in points { farthest = max(farthest, Trips.distance(point, (latitude, longitude))) }
            let kilometres = min(100, max(15, farthest + 5))
            places.append(
                NamedPlace(name: name, area: SearchPlace(lat: latitude, lon: longitude, radiusM: kilometres * 1000)))
        }
        return places.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Recent searches with `search` first: the same search moves up, at most `recentCount`.
    public static func remember(_ search: RecentSearch, in recent: [RecentSearch]) -> [RecentSearch] {
        guard !search.isEmpty else { return recent }
        return Array(([search] + recent.filter { $0.id != search.id }).prefix(recentCount))
    }
}

extension HaldenDatabase {
    /// Searches made on this iPhone, newest first (never sent anywhere).
    public func recentSearches() -> [RecentSearch] {
        (try? meta("recentSearches")).flatMap { try? JSONDecoder().decode([RecentSearch].self, from: $0) } ?? []
    }

    public func setRecentSearches(_ searches: [RecentSearch]) {
        try? setMeta("recentSearches", searches.isEmpty ? nil : try? JSONEncoder().encode(searches))
    }

    /// Place names looked up for trips (`TripFinder`), as places to search in.
    public func searchPlaces() -> [NamedPlace] {
        let names =
            (try? meta("placeNames")).flatMap { try? JSONDecoder().decode([String: String].self, from: $0) } ?? [:]
        return Search.places(from: names)
    }
}
