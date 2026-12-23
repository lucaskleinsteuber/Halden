import HaldenKit
import UIKit

/// A library for the UI tests: any number of photos with real thumbnails on disk, so the grid can
/// be scrolled and measured without a server.
enum UITestWorld {
    static func fill(_ database: HaldenDatabase, files: FileLocations, with count: Int) throws {
        // A few dozen distinct thumbnails, shared by many photos (as many photos look alike).
        let colors = 24
        var shas: [String] = []
        for index in 0..<colors {
            let hue = CGFloat(index) / CGFloat(colors)
            let image = UIGraphicsImageRenderer(size: CGSize(width: 512, height: 384)).image { context in
                UIColor(hue: hue, saturation: 0.6, brightness: 0.85, alpha: 1).setFill()
                context.fill(CGRect(x: 0, y: 0, width: 512, height: 384))
                UIColor.white.withAlphaComponent(0.5).setFill()
                context.fill(CGRect(x: 40 + index * 12, y: 60, width: 120, height: 120))
            }
            let sha = String(format: "%064x", index + 1)
            try image.jpegData(compressionQuality: 0.8)?.write(to: files.thumbnail(sha256: sha))
            shas.append(sha)
        }
        let newest: Int64 = 1_795_443_730_000
        try database.writer.write { db in
            for index in 0..<count {
                var asset = LocalAsset(
                    id: String(format: "00000000-0000-4000-8000-%012d", index),
                    kind: index % 17 == 0 ? "video" : "photo",
                    takenAt: newest - Int64(index) * 3_600_000, width: 4032, height: 3024)
                asset.backedUp = index % 9 != 0
                asset.thumbnailSha256 = shas[index % colors]
                asset.durationMs = asset.isVideo ? Int64(5_000 + index % 60_000) : nil
                if count >= 10, (3...5).contains(index) {
                    asset.kind = "photo"
                    asset.durationMs = nil
                    asset.burstId = "00000000-0000-4000-8000-bbbbbbbbbbbb"
                }
                if count >= 10, index == 6 {
                    asset.kind = "photo"
                    asset.durationMs = nil
                    asset.pairedVideoSha256 = String(format: "%064x", 99)
                }
                asset.seq = Int64(count - index)
                // Places all over Europe (the same every time); one in ten has none, some are
                // estimated.
                if index % 10 != 0 {
                    let a = Double((index &* 7919) % 10_000) / 10_000
                    let b = Double((index &* 104_729) % 10_000) / 10_000
                    asset.latitude = 38 + a * 16
                    asset.longitude = -5 + b * 25
                    asset.locationSource = index % 19 == 2 ? "device" : (index % 13 == 0 ? "estimated" : "client")
                }
                try asset.insert(db)
            }
        }
    }
}

extension UITestWorld {
    /// Duplicates and a series made from the stand-in library (`-ui-testing-duplicates`, with at
    /// least 22 photos): photos 10–11 and 12–14 are copies of each other, 18–21 a series. Merging
    /// moves the copies to the trash on the phone only.
    @MainActor final class DuplicateStub {
        private var duplicates: [DuplicateGroup]
        private var series: [DuplicateGroup]

        init() {
            func id(_ index: Int) -> String { String(format: "00000000-0000-4000-8000-%012d", index) }
            func photo(_ index: Int, origin: String = "copy", width: Int = 1600, takes: [String] = []) -> DuplicatePhoto
            {
                DuplicatePhoto(
                    id: id(index), width: width, height: width * 3 / 4, bytes: Int64(width) * 900,
                    format: origin == "camera" ? "heic" : "jpeg", origin: origin, takes: takes)
            }
            duplicates = [
                DuplicateGroup(
                    id: id(10), keep: [id(11)],
                    photos: [photo(11, origin: "camera", width: 4032, takes: ["date", "place"]), photo(10)]),
                DuplicateGroup(
                    id: id(12), keep: [id(12)],
                    photos: [
                        photo(12, origin: "camera", width: 4032, takes: ["albums"]), photo(13),
                        photo(14, origin: "screenshot", width: 1179),
                    ]),
            ]
            series = [
                DuplicateGroup(
                    id: id(18), keep: [id(19)], photos: (18...21).map { photo($0, origin: "camera", width: 4032) })
            ]
        }

        var summary: DuplicateSummary {
            DuplicateSummary(
                duplicateGroups: duplicates.count, duplicatePhotos: duplicates.map(\.photos.count).reduce(0, +),
                similarGroups: series.count, similarPhotos: series.map(\.photos.count).reduce(0, +))
        }

        func groups(_ kind: DuplicateKind) -> [DuplicateGroup] { kind == .duplicate ? duplicates : series }

        func merge(_ groups: [MergeGroup]) -> MergeOutcome {
            let trashed = groups.flatMap(\.copies)
            dismiss(groups.flatMap { [$0.keep] + $0.copies })
            return MergeOutcome(merged: groups.count, trashed: trashed, skipped: [])
        }

        /// Takes the photos out of both lists.
        func dismiss(_ ids: [String]) {
            let gone = Set(ids)
            duplicates.removeAll { group in group.photos.contains { gone.contains($0.id) } }
            series.removeAll { group in group.photos.contains { gone.contains($0.id) } }
        }
    }
}
