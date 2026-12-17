import Foundation
import ImageIO
import Testing

@testable import HaldenFaces

/// What the server found in one photo (written by its `real_faces` test).
private struct ServerFace: Decodable {
    var x: Float
    var y: Float
    var width: Float
    var height: Float
    var embedding: [Float]
}

struct FaceFinderTests {
    @Test func aPictureKeepsItsColoursWhenResized() {
        let plain = Picture(width: 8, height: 6, rgb: Array(repeating: [10, 20, 30], count: 48).flatMap { $0 })
        let small = plain.resized(width: 3, height: 2)
        #expect(small.rgb == Array(repeating: [10, 20, 30], count: 6).flatMap { $0 })
        #expect(plain.turned(clockwise: true).width == 6)
    }

    /// With the real models (`HALDEN_TEST_MODELS`), photos (`HALDEN_TEST_FACES`) and what the
    /// server found in them (`HALDEN_TEST_SERVER_FACES`): the same faces with the same numbers.
    @Test func theSameFacesAsTheServer() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let models = environment["HALDEN_TEST_MODELS"], let photos = environment["HALDEN_TEST_FACES"],
            let expected = environment["HALDEN_TEST_SERVER_FACES"]
        else { return }
        let finder = try FaceFinder(
            finder: URL(filePath: models).appending(path: "yunet-sface/yunet.onnx"),
            recogniser: URL(filePath: models).appending(path: "yunet-sface/sface.onnx"))
        var alike: [Float] = []
        var missing = 0
        var extra = 0
        var seconds = 0.0
        let names = try FileManager.default.contentsOfDirectory(atPath: photos).filter { $0.hasSuffix(".jpg") }
        for name in names.sorted() {
            let source = try #require(
                CGImageSourceCreateWithURL(URL(filePath: photos).appending(path: name) as CFURL, nil))
            let image = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
            let started = Date()
            let mine = try finder.faces(in: image)
            seconds += Date().timeIntervalSince(started)
            let theirs = try JSONDecoder().decode(
                [ServerFace].self, from: Data(contentsOf: URL(filePath: expected).appending(path: name + ".json")))
            var unmatched = mine
            for face in theirs {
                let near = unmatched.firstIndex {
                    abs($0.x + $0.width / 2 - face.x - face.width / 2) < face.width / 4
                        && abs($0.y + $0.height / 2 - face.y - face.height / 2) < face.height / 4
                }
                guard let near else {
                    missing += 1
                    continue
                }
                let likeness = zip(unmatched.remove(at: near).embedding, face.embedding).reduce(0) { $0 + $1.0 * $1.1 }
                if likeness < 0.97 {
                    print(
                        "FACES low \(likeness) \(name) width \(face.width * Float(image.width)) px,",
                        image.colorSpace?.name ?? "no name" as CFString)
                }
                alike.append(likeness)
            }
            extra += unmatched.count
        }
        alike.sort()
        print(
            "FACES \(names.count) photos, \(alike.count) matched, \(missing) missing, \(extra) extra;",
            "likeness lowest \(alike.first ?? 0), median \(alike.isEmpty ? 0 : alike[alike.count / 2]);",
            "\(seconds / Double(max(names.count, 1))) s each")
        #expect(!alike.isEmpty)
        #expect(missing + extra <= alike.count / 20)
        // The same person from 0.40 up; a tiny painted face may differ more than the rest.
        #expect((alike.first ?? 0) > 0.7)
        #expect(alike[alike.count / 20] > 0.9)
    }
}
