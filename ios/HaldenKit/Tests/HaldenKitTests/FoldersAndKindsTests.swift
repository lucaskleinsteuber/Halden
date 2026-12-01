import Foundation
import GRDB
import Testing

@testable import HaldenKit

@Suite struct MediaKindTests {
    private func asset(_ id: String, kind: String = "photo", mode: String? = nil) -> LocalAsset {
        var asset = LocalAsset(id: id, kind: kind, takenAt: 1)
        asset.captureMode = mode
        return asset
    }

    @Test func everyPhotoLandsInItsKinds() {
        var front = asset("front")
        front.lens = "iPhone 15 front camera 2.69mm f/1.9"
        var live = asset("live")
        live.pairedVideoSha256 = "aa"
        var burst = asset("burst")
        burst.burstId = "b1"
        var hidden = asset("hidden", mode: "selfie")
        hidden.hiddenAt = 5
        let library = [
            asset("plain"), asset("selfie", mode: "selfie"), front, live, burst, hidden,
            asset("pano", mode: "panorama"), asset("shot", mode: "screenshot"),
            asset("slow", kind: "video", mode: "slowmo"), asset("lapse", kind: "video", mode: "timelapse"),
            asset("screen", kind: "video", mode: "screen_recording"), asset("movie", kind: "video"),
        ]
        let groups = Dictionary(
            uniqueKeysWithValues: MediaKind.groups(in: library).map { ($0.kind, $0.assets.map(\.id)) })
        #expect(groups[.selfies] == ["selfie", "front"], "hidden photos are in no kind")
        #expect(groups[.livePhotos] == ["live"])
        #expect(groups[.bursts] == ["burst"])
        #expect(groups[.panoramas] == ["pano"])
        #expect(groups[.screenshots] == ["shot"])
        #expect(groups[.slowMotion] == ["slow"])
        #expect(groups[.timeLapse] == ["lapse"])
        #expect(groups[.screenRecordings] == ["screen"])
        #expect(groups[.videos] == ["slow", "lapse", "screen", "movie"])
        #expect(groups[.cinematic] == nil, "empty kinds are left out")
    }
}

@Suite struct FolderTests {
    @Test func foldersNestAndMoveUpWhenDeleted() throws {
        let database = try HaldenDatabase()
        let actions = Actions(database: database)
        let trips = try actions.createFolder(named: "Trips")
        let year = try actions.createFolder(named: "2026", in: trips)
        let italy = try actions.createFolder(named: "Italy", in: year)
        let album = try actions.createAlbum(named: "Rome")
        try actions.moveAlbum(album, toFolder: italy)

        let all = try database.folders()
        let italyFolder = try #require(all.first { $0.id == italy })
        #expect(HaldenDatabase.path(of: italyFolder, in: all).map(\.name) == ["Trips", "2026", "Italy"])
        #expect(HaldenDatabase.isInside(italy, trips, in: all))
        #expect(!HaldenDatabase.isInside(trips, italy, in: all))

        // Into its own inside: nothing happens.
        try actions.moveFolder(trips, into: italy)
        #expect(try database.folder(trips)?.parentId == nil)

        try actions.deleteFolder(year)
        #expect(try database.contents(ofFolder: trips).folders.map(\.name) == ["Italy"])
        try actions.deleteFolder(italy)
        #expect(try database.contents(ofFolder: trips).albums.map(\.album.name) == ["Rome"])
        #expect(try database.contents(ofFolder: nil).folders.map(\.name) == ["Trips"])
        #expect(try database.contents(ofFolder: nil).albums.isEmpty)
        #expect(try actions.pending().count == 7, "every change waits for the server")
    }

    @Test func hiddenPhotosLeaveTheLibraryAndAlbums() throws {
        let database = try HaldenDatabase()
        try database.writer.write { db in
            for n in 0..<3 {
                var asset = LocalAsset(id: "p\(n)", kind: "photo", takenAt: Int64(n))
                asset.backedUp = true
                try asset.insert(db)
            }
        }
        let actions = Actions(database: database)
        let album = try actions.createAlbum(named: "All", with: ["p0", "p1", "p2"])
        try actions.hide(["p1"])
        #expect(try database.library().map(\.id) == ["p2", "p0"])
        #expect(try database.hidden().map(\.id) == ["p1"])
        #expect(try database.photos(inAlbum: album).map(\.id) == ["p2", "p0"])
        #expect(try database.albums().first?.count == 2)
        try actions.unhide(["p1"])
        #expect(try database.hidden().isEmpty)
        #expect(try database.library().count == 3)
    }
}

@Suite struct PeopleTests {
    /// What `GET /people` answers reads as people with their cover face.
    @Test func peopleFromTheServerRead() throws {
        let json = """
            {"people":[{"id":"p1","name":"Buzz","hidden":false,"photoCount":2,"updatedAt":5,
              "cover":{"id":"f1","assetId":"A1","personId":"p1","x":0.1,"y":0.2,"width":0.05,"height":0.07,"manual":false}},
             {"id":"p2","name":null,"hidden":false,"photoCount":1,"updatedAt":4,"cover":null}]}
            """
        struct List: Decodable { var people: [Person] }
        let people = try JSONDecoder().decode(List.self, from: Data(json.utf8)).people
        #expect(people.map(\.title) == ["Buzz", "Unnamed"])
        #expect(people[0].cover?.width == 0.05)
        #expect(people[1].cover == nil)
    }
}
