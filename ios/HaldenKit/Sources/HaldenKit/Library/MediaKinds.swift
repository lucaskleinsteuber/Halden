import Foundation

/// The automatic views of the album list ("Media Types"): every photo of a kind, found from what
/// the camera, Apple Photos or the file said about it. Hidden photos are never in them.
public enum MediaKind: String, CaseIterable, Sendable, Identifiable, Hashable {
    case videos, selfies, livePhotos, panoramas, slowMotion, timeLapse, cinematic, bursts, screenshots,
        screenRecordings, editedWithModels

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .videos: "Videos"
        case .selfies: "Selfies"
        case .livePhotos: "Live Photos"
        case .panoramas: "Panoramas"
        case .slowMotion: "Slo-mo"
        case .timeLapse: "Time-lapse"
        case .cinematic: "Cinematic"
        case .bursts: "Bursts"
        case .screenshots: "Screenshots"
        case .screenRecordings: "Screen Recordings"
        case .editedWithModels: "Edited with AI"
        }
    }

    /// SF Symbol for the row.
    public var symbol: String {
        switch self {
        case .videos: "video"
        case .selfies: "person.crop.square"
        case .livePhotos: "livephoto"
        case .panoramas: "pano"
        case .slowMotion: "slowmo"
        case .timeLapse: "timelapse"
        case .cinematic: "film"
        case .bursts: "square.stack.3d.down.right"
        case .screenshots: "camera.viewfinder"
        case .screenRecordings: "record.circle"
        case .editedWithModels: "wand.and.rays"
        }
    }

    public func matches(_ asset: LocalAsset) -> Bool {
        guard asset.hiddenAt == nil, asset.trashedAt == nil, asset.deletedAt == nil else { return false }
        switch self {
        case .videos: return asset.isVideo
        case .selfies:
            return !asset.isVideo
                && (asset.captureMode == "selfie" || asset.lens?.localizedCaseInsensitiveContains("front") == true)
        case .livePhotos: return asset.isLivePhoto
        case .panoramas: return !asset.isVideo && asset.captureMode == "panorama"
        case .slowMotion: return asset.isSlowMotion
        case .timeLapse: return asset.isTimeLapse
        case .cinematic: return asset.isCinematic
        case .bursts: return !asset.isVideo && asset.burstId != nil
        case .screenshots: return !asset.isVideo && asset.captureMode == "screenshot"
        case .screenRecordings: return asset.isVideo && asset.captureMode == "screen_recording"
        case .editedWithModels: return asset.hasVersions
        }
    }

    /// The kinds that have at least one photo, with their photos (newest first, as given).
    public static func groups(in library: [LocalAsset]) -> [(kind: MediaKind, assets: [LocalAsset])] {
        allCases.compactMap { kind in
            let found = library.filter(kind.matches)
            return found.isEmpty ? nil : (kind, found)
        }
    }
}
