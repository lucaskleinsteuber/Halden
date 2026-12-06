import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import HaldenKit

@Suite struct SearchTests {
    /// German phone, in UTC, on 6 December 2026.
    var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        calendar.locale = Locale(identifier: "de_DE")
        return calendar
    }
    let now = Date(timeIntervalSince1970: 1_796_558_400)  // 06.12.2026 12:00 UTC

    let people = [
        Person(id: "anna", name: "Anna", hidden: false, photoCount: 40, cover: nil),
        Person(id: "annika", name: "Annika Berg", hidden: false, photoCount: 90, cover: nil),
        Person(id: "x", name: nil, hidden: false, photoCount: 300, cover: nil),
        Person(id: "secret", name: "Anne", hidden: true, photoCount: 5, cover: nil),
    ]
    let rome = NamedPlace(name: "Rome", area: SearchPlace(lat: 41.9, lon: 12.5, radiusM: 15_000))
    let cologne = NamedPlace(name: "Köln", area: SearchPlace(lat: 50.94, lon: 6.96, radiusM: 15_000))

    func ms(_ year: Int, _ month: Int) -> Int64 {
        Int64(calendar.date(from: DateComponents(year: year, month: month, day: 1))!.timeIntervalSince1970 * 1000)
    }

    /// Words, people, a place, dates, kinds and favourites become one search.
    @Test func theFieldBecomesOneSearch() throws {
        let query = Search.query(
            text: "  snow in the mountains ",
            tokens: [
                .person(id: "anna", name: "Anna"), .place(cologne), .place(rome), .year(2024),
                .month(year: 2023, month: 12), .kind(.video), .kind(.selfie), .kind(.video), .favorites,
                .person(id: "anna", name: "Anna"),
            ], calendar: calendar)
        #expect(query.q == "snow in the mountains")
        #expect(query.people == ["anna"])
        #expect(query.place == rome.area, "the last place")
        #expect(query.from == ms(2023, 12) && query.to == ms(2025, 1), "from the first date to the last")
        #expect(query.kinds == ["video", "selfie"])
        #expect(query.favorite == true)
        #expect(!query.worksOnThePhone)

        let december = Search.query(text: "", tokens: [.month(year: 2025, month: 12)], calendar: calendar)
        #expect(december.q == nil && december.from == ms(2025, 12) && december.to == ms(2026, 1))
        #expect(december.worksOnThePhone && !december.isEmpty)
        #expect(Search.query(text: " ", tokens: []).isEmpty)

        // Only what is set goes to the server.
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(december)) as! [String: Any]
        #expect(Set(json.keys) == ["from", "to"])
    }

    @Test func peopleAndPlacesAreSuggestedWhileTyping() {
        let tokens = { (text: String) in
            Search.suggestions(for: text, people: people, places: [rome, cologne], now: now, calendar: calendar)
                .map(\.token)
        }
        #expect(
            tokens("an") == [.person(id: "annika", name: "Annika Berg"), .person(id: "anna", name: "Anna")],
            "named and not hidden, most photos first")
        #expect(tokens("berg") == [.person(id: "annika", name: "Annika Berg")], "any word of the name")
        #expect(tokens("a").isEmpty, "one letter is too little")
        #expect(tokens("koln") == [.place(cologne)], "without accents")
        #expect(tokens("RO") == [.place(rome)])

        // The last word: choosing it leaves the words before.
        let snow = Search.suggestions(for: "snow anna", people: people, places: [], now: now, calendar: calendar)
        #expect(snow.map(\.token) == [.person(id: "anna", name: "Anna")])
        #expect(snow.first?.remainingText == "snow")
        #expect(
            Search.suggestions(
                for: "anna", people: people, places: [], chosen: [.person(id: "anna", name: "Anna")], now: now,
                calendar: calendar
            ).isEmpty, "not offered twice")
    }

    @Test func kindsFavouritesAndDatesAreSuggested() {
        let tokens = { (text: String) in
            Search.suggestions(for: text, people: [], places: [], now: now, calendar: calendar).map(\.token)
        }
        #expect(tokens("screen") == [.kind(.screenshot), .kind(.screenRecording)])
        #expect(tokens("scans") == [.kind(.document)])
        #expect(tokens("vid") == [.kind(.video)])
        #expect(tokens("fav") == [.favorites])
        #expect(tokens("2024") == [.year(2024)])
        #expect(tokens("20") == [.year(2026), .year(2025), .year(2024), .year(2023)], "never in the future")
        #expect(tokens("2030").isEmpty)
        #expect(
            tokens("may") == [.month(year: 2026, month: 5), .month(year: 2025, month: 5), .month(year: 2024, month: 5)],
            "the last three Mays")
        #expect(tokens("mai 2024").first == .month(year: 2024, month: 5), "in the phone's language too")
        #expect(tokens("dec") == [.month(year: 2026, month: 12), .month(year: 2025, month: 12), .month(year: 2024, month: 12)])
        #expect(tokens("march 23") == [.month(year: 2023, month: 3)])
        // Natural words aren't taken for marks.
        #expect(tokens("dog on the beach").isEmpty)
        let lastTwo = Search.suggestions(for: "beach may 2025", people: [], places: [], now: now, calendar: calendar)
        #expect(lastTwo.first?.token == .month(year: 2025, month: 5))
        #expect(lastTwo.first?.remainingText == "beach")
        #expect(SearchToken.month(year: 2025, month: 5).title == "May 2025", "marks speak English")
    }

    /// Without the server, filters still work on what the phone has.
    @Test func filtersWorkOnThePhone() {
        func asset(
            _ id: String, at takenAt: Int64, kind: String = "photo", mode: String? = nil, place: (Double, Double)? = nil
        ) -> LocalAsset {
            var asset = LocalAsset(id: id, kind: kind, takenAt: takenAt)
            asset.captureMode = mode
            asset.latitude = place?.0
            asset.longitude = place?.1
            return asset
        }
        var favourite = asset("fav", at: ms(2024, 6))
        favourite.favoriteAt = 1
        var hidden = asset("hidden", at: ms(2024, 6))
        hidden.hiddenAt = 1
        hidden.favoriteAt = 1
        var trashed = asset("trashed", at: ms(2024, 6), mode: "screenshot")
        trashed.trashedAt = 1
        let library = [
            asset("shot", at: ms(2025, 2), mode: "screenshot"),
            asset("video", at: ms(2024, 8), kind: "video", place: (41.91, 12.49)),
            favourite, hidden, trashed,
            asset("rome", at: ms(2023, 4), place: (41.89, 12.51)),
            asset("milan", at: ms(2023, 4), place: (45.46, 9.19)),
        ]
        let found = { (tokens: [SearchToken]) in
            Search.filter(library, by: Search.query(text: "", tokens: tokens, calendar: calendar)).map(\.id)
        }
        #expect(found([.kind(.screenshot)]) == ["shot"], "the trash stays out")
        #expect(found([.favorites]) == ["fav"], "hidden ones too")
        #expect(found([.year(2024)]) == ["video", "fav"])
        #expect(found([.place(rome)]) == ["video", "rome"])
        #expect(found([.place(rome), .kind(.photo)]) == ["rome"])
        #expect(found([.kind(.video), .kind(.screenshot)]) == ["shot", "video"])
        #expect(found([.month(year: 2023, month: 4), .place(rome)]) == ["rome"])
    }

    @Test func placesComeFromTheNamesThePhoneLookedUp() {
        let places = Search.places(from: [
            "41.90,12.50": "Rome", "41.70,12.70": "Rome", "50.94,6.96": "Köln", "bad": "Nowhere", "1,2": "",
        ])
        #expect(places.map(\.name) == ["Köln", "Rome"])
        let rome = places[1].area
        #expect(abs(rome.lat - 41.80) < 0.001 && abs(rome.lon - 12.60) < 0.001)
        #expect(rome.radiusM > 15_000 && rome.radiusM < 20_000, "around both spots, with room")
        #expect(places[0].area.radiusM == 15_000, "at least 15 km")
    }

    @Test func recentSearchesAreKeptOnThePhone() throws {
        let database = try HaldenDatabase()
        #expect(database.recentSearches().isEmpty)
        var recent: [RecentSearch] = []
        for n in 0..<12 {
            recent = Search.remember(RecentSearch(text: "search \(n)", tokens: []), in: recent)
        }
        recent = Search.remember(RecentSearch(text: "  SEARCH 5 ", tokens: []), in: recent)
        recent = Search.remember(RecentSearch(text: "", tokens: []), in: recent)
        #expect(recent.count == Search.recentCount)
        #expect(recent.first?.text == "SEARCH 5" && recent.filter { $0.text.lowercased() == "search 5" }.count == 1)
        let anna = RecentSearch(text: "snow", tokens: [.person(id: "anna", name: "Anna"), .year(2024)])
        #expect(anna.title == "Anna 2024 snow")
        recent = Search.remember(anna, in: recent)
        database.setRecentSearches(recent)
        #expect(database.recentSearches() == recent, "tokens survive")
        database.setRecentSearches([])
        #expect(database.recentSearches().isEmpty)
    }

    @Test func progressReadsLikeASentence() throws {
        let json = #"""
            {"enabled": true, "text": true, "model": "siglip2-b32", "textModel": "ppocr-v5-latin",
             "total": 20000, "searchable": 12400, "textDone": 15000, "etaSeconds": 10800}
            """#
        let status = try JSONDecoder().decode(SearchStatus.self, from: Data(json.utf8))
        #expect(status.ready == 12400 && !status.done)
        #expect(status.progressLine?.hasSuffix("photos searchable · about 3 hours left") == true)
        #expect(SearchStatus.timeLeft(seconds: 30) == "less than a minute left")
        #expect(SearchStatus.timeLeft(seconds: 1200) == "about 20 minutes left")
        #expect(SearchStatus.timeLeft(seconds: 3500) == "about 58 minutes left")
        #expect(SearchStatus.timeLeft(seconds: 3700) == "about an hour left")
        #expect(SearchStatus.timeLeft(seconds: 400_000) == "about 5 days left")
        let textOnly = SearchStatus(enabled: false, text: true, total: 10, searchable: 0, textDone: 10)
        #expect(textOnly.done && textOnly.progressLine == nil, "without a search model, text is all there is")
    }

    @Test func kindsMatchAsOnTheServer() {
        var live = LocalAsset(id: "l", kind: "photo", takenAt: 1)
        live.pairedVideoSha256 = "abc"
        var burst = LocalAsset(id: "b", kind: "photo", takenAt: 1)
        burst.burstId = "burst-1"
        var recording = LocalAsset(id: "r", kind: "video", takenAt: 1)
        recording.captureMode = "screen_recording"
        #expect(SearchKind.live.matches(live) && SearchKind.photo.matches(live))
        #expect(SearchKind.burst.matches(burst) && !SearchKind.burst.matches(recording))
        #expect(SearchKind.screenRecording.matches(recording) && SearchKind.video.matches(recording))
        #expect(!SearchKind.photo.matches(recording))
    }
}

/// A one-colour JPEG (what the server's stand-in search model tells apart).
func colourJPEG(at url: URL, red: UInt8, green: UInt8, blue: UInt8) throws {
    let (width, height) = (320, 240)
    var pixels = [UInt8](repeating: 255, count: width * height * 4)
    for index in stride(from: 0, to: pixels.count, by: 4) {
        pixels[index] = red
        pixels[index + 1] = green
        pixels[index + 2] = blue
    }
    let image = pixels.withUnsafeMutableBytes { buffer -> CGImage? in
        CGContext(
            data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        )?.makeImage()
    }
    let destination = try #require(
        CGImageDestinationCreateWithURL(url as CFURL, UTType.jpeg.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(destination, try #require(image), nil)
    #expect(CGImageDestinationFinalize(destination))
}

@Suite(.serialized, .enabled(if: RealServer.available, "build the server first: cd server && cargo build"))
struct SearchAgainstTheServerTests {
    /// Photos sent from the phone become searchable from the preview it made; words, filters and
    /// the progress come back as the app reads them.
    @Test func photosSentFromThePhoneAreFound() async throws {
        let server = try RealServer(environment: ["HALDEN_FAKE_MODELS": "1"])
        let info = try await server.ready()
        let (connection, token) = try await Connector.login(
            address: "127.0.0.1", port: server.port, fingerprint: info.fingerprint,
            username: "lucas", password: RealServer.password,
            device: DeviceDescription(name: "phone", platform: "ios", installationId: "install-e2e-search"))
        let client = APIClient(
            base: APIClient.base(address: "127.0.0.1", port: server.port)!, trust: .pinned(connection.fingerprint),
            token: token)
        let database = try HaldenDatabase()
        try database.save(
            server: StoredServer(serverId: connection.serverId, connection: connection, syncSince: 0, backup: nil))
        let root = server.folder.appendingPathComponent("phone")
        let files = try FileLocations(root: root, caches: root.appendingPathComponent("caches"))
        let colours: [(String, UInt8, UInt8, UInt8)] = [("red", 220, 30, 30), ("blue", 30, 60, 220)]
        var ids: [String: String] = [:]
        for (n, (name, r, g, b)) in colours.enumerated() {
            let id = UUID().uuidString.lowercased()
            try colourJPEG(at: files.original("\(name).jpg"), red: r, green: g, blue: b)
            var metadata = UploadMetadata(takenAt: 1_700_000_000_000 + Int64(n) * 100_000_000_000)
            metadata.favorite = name == "blue"
            try Uploader.enqueue(
                database: database, files: files, assetId: id, fileName: "\(name).jpg", kind: "photo",
                mimeType: "image/jpeg", metadata: metadata)
            ids[name] = id
        }
        #expect(await Uploader(database: database, files: files, client: client).drain() == 2)

        var status = try await client.searchStatus()
        for _ in 0..<600 where !status.done {
            try await Task.sleep(for: .milliseconds(50))
            status = try await client.searchStatus()
        }
        #expect(status.done && status.total == 2 && status.enabled && status.model == "fake-search")

        let red = try await client.search(Search.query(text: "a red car", tokens: []))
        #expect(red.results.map(\.id) == [ids["red"]!] && red.understood)
        #expect(try await client.search(Search.query(text: "dog on the beach", tokens: [])).results.isEmpty)
        let favourites = try await client.search(Search.query(text: "", tokens: [.favorites]))
        #expect(favourites.results.map(\.id) == [ids["blue"]!])
        let both = try await client.search(Search.query(text: "red blue", tokens: [.kind(.photo)]))
        #expect(Set(both.results.map(\.id)) == Set(ids.values))
        // A search the server refuses comes back as an error, not as "nothing found".
        await #expect(throws: APIError.self) {
            _ = try await client.search(SearchQuery(q: String(repeating: "x", count: 501)))
        }
    }
}
