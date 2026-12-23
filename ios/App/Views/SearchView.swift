import HaldenKit
import SwiftUI

/// The search tab: plain English words ("dog on the beach"), text in photos ("invoice") and marks
/// for people, places, dates, kinds and favourites. Words and people are searched on the server;
/// marks alone are applied on the iPhone, so they work without it.
struct SearchView: View {
    enum Route: Hashable {
        case photo(String)
    }

    enum Phase: Equatable {
        case idle
        case searching
        case done(understood: Bool)
        case offline
        case failed(String)
    }

    /// What starts a search: the field, and a tap on Search (which skips the pause).
    struct Request: Equatable {
        var query: SearchQuery
        var submits: Int
    }

    @Environment(AppModel.self) private var app
    @State private var path: [Route] = []
    @State private var text = ""
    @State private var tokens: [SearchToken] = []
    @State private var submits = 0
    @State private var lastSubmits = 0
    @State private var phase = Phase.idle
    @State private var results: [LocalAsset] = []
    @State private var captions: [String: String] = [:]
    @State private var version = 0
    @State private var status: SearchStatus?
    @State private var recent: [RecentSearch] = []
    @State private var places: [NamedPlace] = []
    @State private var kinds: [SearchKind] = []

    /// Words wait this long after the last key, so a search isn't sent for every letter.
    private static let pause = Duration.milliseconds(600)

    private var query: SearchQuery { Search.query(text: text, tokens: tokens) }

    private var suggestions: [SearchSuggestion] {
        Search.suggestions(for: text, people: app.people, places: places, chosen: tokens)
    }

    var body: some View {
        NavigationStack(path: $path) {
            content
                .navigationTitle("Search")
                .navigationDestination(for: Route.self) { route in
                    switch route {
                    case .photo(let id): PhotoView(start: id, assets: results)
                    }
                }
                // Always shown: it is what this tab is for.
                .searchable(
                    text: $text, tokens: $tokens, placement: .navigationBarDrawer(displayMode: .always),
                    prompt: Text("Photos, people, places, text")
                ) { token in
                    Label(token.title, systemImage: token.symbol)
                }
                .searchSuggestions {
                    ForEach(suggestions) { suggestion in
                        Button {
                            tokens.append(suggestion.token)
                            text = suggestion.remainingText
                        } label: {
                            Label(suggestion.token.title, systemImage: suggestion.token.symbol)
                        }
                        .accessibilityIdentifier("suggest-\(suggestion.id)")
                    }
                }
                .onSubmit(of: .search) {
                    remember()
                    submits += 1
                }
        }
        .task(id: Request(query: query, submits: submits)) { await run(query) }
        .task { await prepare() }
    }

    @ViewBuilder private var content: some View {
        if query.isEmpty {
            start
        } else {
            switch phase {
            case .offline:
                ContentUnavailableView(
                    "Search needs your server", systemImage: "wifi.slash",
                    description: Text(
                        "Words and people are searched on your server. Dates, places, kinds and Favourites work without it."
                    )
                )
                .accessibilityIdentifier("search-offline")
            case .failed(let message):
                ContentUnavailableView(
                    "Search didn't work", systemImage: "exclamationmark.magnifyingglass",
                    description: Text(message))
            case .idle, .searching, .done:
                found
            }
        }
    }

    /// The results, best first; text matches show the line that matched.
    @ViewBuilder private var found: some View {
        if results.isEmpty, phase == .searching || phase == .idle {
            ProgressView().controlSize(.large)
        } else if results.isEmpty {
            ContentUnavailableView.search(text: text.isEmpty ? tokens.map(\.title).joined(separator: " ") : text)
                .accessibilityIdentifier("search-nothing")
        } else {
            LibraryGrid(
                assets: results, version: version, uploads: app.uploads, pipeline: app.pipeline,
                showFavorites: app.settings.showFavoritesInGrid, captions: captions
            ) { id in
                remember()
                path.append(.photo(id))
            }
            .ignoresSafeArea(edges: .bottom)
            .safeAreaInset(edge: .top, spacing: 0) { notes }
        }
    }

    /// Above the results: that the server can only read text, or how far it is.
    @ViewBuilder private var notes: some View {
        let lines = [
            phase == .done(understood: false)
                ? "Only text and titles were searched: your server has no search model yet." : nil,
            query.worksOnThePhone ? nil : status?.progressLine.map { "Still working: \($0)" },
        ].compactMap { $0 }
        if !lines.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(lines, id: \.self) { Text($0) }
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal)
            .padding(.vertical, 6)
            .background(.bar)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("search-notes")
        }
    }

    /// Before typing: recent searches, people, places, kinds of photos.
    private var start: some View {
        List {
            if let line = status?.progressLine {
                Section {
                    Label(line, systemImage: "hourglass")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("search-progress")
                }
            } else if status?.enabled == false {
                Section {
                    Label(
                        "Your server searches text and titles only. A search model finds photos by what they show (Settings › Faces and Search).",
                        systemImage: "text.magnifyingglass"
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            if !recent.isEmpty {
                Section {
                    ForEach(recent) { search in
                        Button {
                            tokens = search.tokens
                            text = search.text
                        } label: {
                            Label(search.title, systemImage: "clock.arrow.circlepath")
                        }
                        .accessibilityIdentifier("recent-search")
                    }
                    .onDelete { offsets in
                        for offset in offsets { app.forgetSearch(recent[offset].id) }
                        recent = app.recentSearches()
                    }
                } header: {
                    HStack {
                        Text("Recent")
                        Spacer()
                        Button("Clear") {
                            app.forgetSearch(nil)
                            recent = []
                        }
                        .font(.footnote)
                        .accessibilityIdentifier("clear-recent-searches")
                    }
                }
            }
            let named = app.people.filter { !$0.hidden && $0.name != nil }
            if !named.isEmpty {
                Section("People") {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 14) {
                            ForEach(named.prefix(12)) { person in
                                Button {
                                    tokens.append(.person(id: person.id, name: person.title))
                                } label: {
                                    PersonBadge(person: person, size: 60)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("search-person-\(person.title)")
                            }
                        }
                        .padding(.vertical, 4)
                    }
                }
            }
            if !places.isEmpty {
                Section("Places") {
                    ForEach(places.prefix(8), id: \.name) { place in
                        add(.place(place))
                    }
                }
            }
            Section("Media Types") {
                add(.favorites)
                ForEach(kinds, id: \.self) { kind in add(.kind(kind)) }
            }
        }
        .accessibilityIdentifier("search-start")
    }

    private func add(_ token: SearchToken) -> some View {
        Button {
            tokens.append(token)
        } label: {
            Label(token.title, systemImage: token.symbol)
        }
        .accessibilityIdentifier("search-\(token.id)")
    }

    private func remember() {
        app.rememberSearch(RecentSearch(text: text, tokens: tokens))
        recent = app.recentSearches()
    }

    /// What the start screen offers, and how far the server is (asked again while it works).
    private func prepare() async {
        recent = app.recentSearches()
        places = app.searchPlaces()
        let library = app.library
        kinds = await Task.detached(priority: .utility) {
            let offered: [SearchKind] = [
                .document, .screenshot, .video, .selfie, .live, .panorama, .burst, .slowmo, .timelapse, .cinematic,
            ]
            return offered.filter { kind in library.contains(where: kind.matches) }
        }.value
        await app.loadPeople()
        while !Task.isCancelled {
            status = await app.searchStatus()
            guard let status, !status.done else { return }
            try? await Task.sleep(for: .seconds(30))
        }
    }

    private func run(_ query: SearchQuery) async {
        let submitted = submits != lastSubmits
        lastSubmits = submits
        guard !query.isEmpty else {
            phase = .idle
            results = []
            captions = [:]
            version += 1
            return
        }
        if query.worksOnThePhone {
            let library = app.library
            let found = await Task.detached(priority: .userInitiated) { Search.filter(library, by: query) }.value
            guard !Task.isCancelled else { return }
            results = found
            captions = [:]
            phase = .done(understood: true)
            version += 1
            return
        }
        if !submitted {
            do { try await Task.sleep(for: Self.pause) } catch { return }
        }
        phase = .searching
        do {
            let found = try await app.search(query)
            guard !Task.isCancelled else { return }
            results = found.assets
            captions = found.captions
            phase = .done(understood: found.understood)
            version += 1
        } catch {
            guard !Task.isCancelled else { return }
            results = []
            version += 1
            if let problem = error as? APIError, case .unreachable = problem {
                phase = .offline
            } else {
                phase = .failed(error.localizedDescription)
            }
        }
    }
}
