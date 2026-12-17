import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import HaldenKit

@Suite struct DuplicatesTests {
    let group = DuplicateGroup(
        id: "a", keep: ["b"],
        photos: [
            DuplicatePhoto(
                id: "b", width: 4032, height: 3024, bytes: 3_200_000, format: "heic", origin: "camera",
                takes: ["place", "date"]),
            DuplicatePhoto(id: "a", width: 1600, height: 1200, bytes: 200_000, format: "jpeg", origin: "copy"),
            DuplicatePhoto(id: "c", width: 1179, height: 2556, bytes: 900_000, format: "png", origin: "screenshot"),
        ])

    /// Merging keeps the suggestion unless another photo of the group was chosen.
    @Test func mergeKeepsTheChosenPhoto() {
        #expect(Duplicates.merge(group) == MergeGroup(keep: "b", copies: ["a", "c"]))
        #expect(Duplicates.merge(group, keeping: "c") == MergeGroup(keep: "c", copies: ["b", "a"]))
        #expect(Duplicates.merge(group, keeping: "elsewhere") == MergeGroup(keep: "b", copies: ["a", "c"]))
    }

    /// Groups with a cropped photo are merged one by one, never by "Merge All".
    @Test func mergeAllLeavesCroppedGroups() throws {
        let plain = DuplicateGroup(id: "a", keep: ["a"], photos: [])
        let cut = DuplicateGroup(id: "b", keep: ["b"], photos: [], cropped: true)
        #expect(Duplicates.mergeableAtOnce([plain, cut]) == [plain])
        // A server that doesn't tell: nothing is cropped.
        let old = try JSONDecoder().decode(
            DuplicateGroup.self, from: Data(#"{"id":"c","keep":["c"],"photos":[]}"#.utf8))
        #expect(!old.isCropped)
    }

    /// "Merge All" sends at most 500 groups per request, each with its choice.
    @Test func mergeAllGoesInRequestsTheServerTakes() {
        let many = (0..<1_001).map { n in
            DuplicateGroup(
                id: "g\(n)", keep: ["k\(n)"], photos: [DuplicatePhoto(id: "k\(n)"), DuplicatePhoto(id: "c\(n)")])
        }
        let requests = Duplicates.mergeAll(many, choices: ["g3": "c3"])
        #expect(requests.map(\.count) == [500, 500, 1])
        #expect(requests[0][3] == MergeGroup(keep: "c3", copies: ["k3"]))
        #expect(requests[2][0] == MergeGroup(keep: "k1000", copies: ["c1000"]))
        #expect(Duplicates.mergeAll([]).isEmpty)
    }

    /// The line under a group says what the photo kept gets, in a fixed order.
    @Test func theTakesLineReadsWell() {
        #expect(Duplicates.takesLine(["place", "date"], copies: 1) == "Takes the date and place from the copy")
        #expect(Duplicates.takesLine(["albums"], copies: 2) == "Takes the albums from the copies")
        #expect(
            Duplicates.takesLine(["people", "favorite", "title", "date"], copies: 3)
                == "Takes the date, title, favourite and people from the copies")
        #expect(Duplicates.takesLine([], copies: 1) == nil)
    }

    /// Size, file size, format and origin side by side, for comparing.
    @Test func detailsCompareTheFiles() {
        let details = Duplicates.details(group.photos[0])
        #expect(details.hasPrefix("4032 × 3024 · "))
        #expect(details.hasSuffix(" · HEIC · Camera"))
        #expect(Duplicates.details(DuplicatePhoto(id: "x", format: "png", origin: "screenshot")) == "PNG · Screenshot")
        #expect(Duplicates.origin("copy") == "Copy")
    }

    /// A series keeps what is chosen and deletes the rest; the button says how many.
    @Test func aSeriesKeepsWhatIsChosen() {
        #expect(Duplicates.toDelete(group, keeping: ["b"]) == ["a", "c"])
        #expect(Duplicates.resolveTitle(keep: 1, delete: 7) == "Keep 1, Delete 7")
        #expect(Duplicates.resolveTitle(keep: 3, delete: 0) == "Keep All")
    }

    /// After a merge the groups left lose the photos that went; a group of one is gone.
    @Test func groupsShrinkAsPhotosGo() {
        let other = DuplicateGroup(id: "x", keep: ["x"], photos: [DuplicatePhoto(id: "x"), DuplicatePhoto(id: "y")])
        let left = Duplicates.remaining([group, other], without: ["b", "y"])
        #expect(left.count == 1)
        #expect(left[0].photos.map(\.id) == ["a", "c"])
        #expect(left[0].keep.isEmpty && left[0].suggested == "a")
    }

    /// The server's JSON as the app reads it.
    @Test func theServersAnswerDecodes() throws {
        let json = """
            {"groups":[{"id":"A1","keep":["A1"],"photos":[{"id":"A1","width":4000,"height":3000,"bytes":5,
            "format":"heic","origin":"camera","takes":["date"]},{"id":"b2","width":null,"height":null,"bytes":7,
            "format":"jpeg","origin":"copy","takes":[],"quality":1.5}]}]}
            """
        struct List: Decodable { var groups: [DuplicateGroup] }
        let list = try JSONDecoder().decode(List.self, from: Data(json.utf8))
        #expect(list.groups[0].photos[1].quality == 1.5 && list.groups[0].photos[1].width == nil)
        let summary = try JSONDecoder().decode(
            DuplicateSummary.self,
            from: Data(
                #"{"enabled":true,"duplicateGroups":2,"duplicatePhotos":5,"similarGroups":1,"similarPhotos":8,"checking":3}"#
                    .utf8))
        #expect(summary == DuplicateSummary(duplicateGroups: 2, duplicatePhotos: 5, similarGroups: 1, similarPhotos: 8, checking: 3))
    }
}

/// A photo with shapes in it (a plain colour would be too little picture to compare), and a
/// smaller, more compressed copy of it, as a messenger sends it.
func patternJPEGs(original: URL, copy: URL) throws {
    let (width, height) = (1600, 1200)
    let space = CGColorSpaceCreateDeviceRGB()
    let context = try #require(
        CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    var seed: UInt64 = 42
    func next() -> CGFloat {
        seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
        return CGFloat(seed >> 33) / CGFloat(UInt64(1) << 31)
    }
    context.setFillColor(CGColor(red: 0.3, green: 0.5, blue: 0.7, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    for n in 0..<80 {
        context.setFillColor(CGColor(red: next(), green: next(), blue: next(), alpha: 1))
        let rect = CGRect(
            x: next() * CGFloat(width), y: next() * CGFloat(height), width: 40 + next() * 300,
            height: 40 + next() * 300)
        if n.isMultiple(of: 2) { context.fillEllipse(in: rect) } else { context.fill(rect) }
    }
    let image = try #require(context.makeImage())
    try writeJPEG(image, to: original, quality: 0.9)
    let small = try #require(
        CGContext(
            data: nil, width: 800, height: 600, bitsPerComponent: 8, bytesPerRow: 0, space: space,
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    small.interpolationQuality = .high
    small.draw(image, in: CGRect(x: 0, y: 0, width: 800, height: 600))
    try writeJPEG(try #require(small.makeImage()), to: copy, quality: 0.6)
}

private func writeJPEG(_ image: CGImage, to url: URL, quality: Double) throws {
    let destination = try #require(
        CGImageDestinationCreateWithURL(url as CFURL, UTType.jpeg.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(
        destination, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
    #expect(CGImageDestinationFinalize(destination))
}

@Suite(.serialized, .enabled(if: RealServer.available, "build the server first: cd server && cargo build"))
struct DuplicatesAgainstTheServerTests {
    /// A photo and its messenger copy (smaller, newer date, a favourite) become one group; merging
    /// keeps the original, makes it the favourite and puts the copy in Recently Deleted.
    @Test func aCopyIsFoundAndMerged() async throws {
        let server = try RealServer()
        let info = try await server.ready()
        let (connection, token) = try await Connector.login(
            address: "127.0.0.1", port: server.port, fingerprint: info.fingerprint,
            username: "lucas", password: RealServer.password,
            device: DeviceDescription(name: "phone", platform: "ios", installationId: "install-e2e-duplicates"))
        let client = APIClient(
            base: APIClient.base(address: "127.0.0.1", port: server.port)!, trust: .pinned(connection.fingerprint),
            token: token)
        let database = try HaldenDatabase()
        try database.save(
            server: StoredServer(serverId: connection.serverId, connection: connection, syncSince: 0, backup: nil))
        let root = server.folder.appendingPathComponent("phone")
        let files = try FileLocations(root: root, caches: root.appendingPathComponent("caches"))
        try patternJPEGs(original: files.original("original.jpg"), copy: files.original("copy.jpg"))
        let original = UUID().uuidString.lowercased()
        let copy = UUID().uuidString.lowercased()
        try Uploader.enqueue(
            database: database, files: files, assetId: original, fileName: "original.jpg", kind: "photo",
            mimeType: "image/jpeg", metadata: UploadMetadata(takenAt: 1_700_000_000_000))
        var copied = UploadMetadata(takenAt: 1_760_000_000_000)
        copied.favorite = true
        try Uploader.enqueue(
            database: database, files: files, assetId: copy, fileName: "copy.jpg", kind: "photo",
            mimeType: "image/jpeg", metadata: copied)
        #expect(await Uploader(database: database, files: files, client: client).drain() == 2)

        var summary = try await client.duplicateSummary()
        for _ in 0..<600 where summary.checking > 0 || summary.duplicateGroups == 0 {
            try await Task.sleep(for: .milliseconds(50))
            summary = try await client.duplicateSummary()
        }
        #expect(summary.enabled && summary.duplicateGroups == 1 && summary.duplicatePhotos == 2)
        let groups = try await client.duplicates(.duplicate)
        let group = try #require(groups.first)
        #expect(group.suggested == original)
        #expect(Set(group.photos.map(\.id)) == [original, copy])
        #expect(group.photo(original)?.takes == ["favorite"])
        #expect(try await client.duplicates(.similar).isEmpty)

        let outcome = try await client.mergeDuplicates([Duplicates.merge(group)])
        #expect(outcome == MergeOutcome(merged: 1, trashed: [copy], skipped: []))
        #expect(try await client.duplicateSummary().duplicateGroups == 0)
        try await Syncer(database: database, client: client).run()
        #expect(try database.asset(copy)?.trashedAt != nil)
        let kept = try #require(try database.asset(original))
        #expect(kept.favoriteAt != nil && kept.trashedAt == nil)
    }
}
