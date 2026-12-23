import Foundation
import HaldenKit
import UIKit

enum CameraMode: String, CaseIterable, Sendable {
    case photo, portrait, panorama, dual, video, cinematic, slowMotion, timeLapse, spatial

    /// Everything except still/panorama/dual modes is recorded as video with start/stop.
    var records: Bool {
        self == .video || self == .cinematic || self == .slowMotion || self == .timeLapse || self == .spatial
    }

    /// Still-photo capture modes (4:3 / 1:1 / 16:9 viewfinder).
    var isStill: Bool { self == .photo || self == .portrait }

    /// What the server calls videos taken this way.
    var captureMode: String? {
        switch self {
        case .cinematic: "cinematic"
        case .slowMotion: "slowmo"
        case .timeLapse: "timelapse"
        case .spatial: "spatial"
        default: nil
        }
    }
}

/// The iPhone the camera runs on (in the simulator, the one the stand-in camera pretends to be).
enum ThisIPhone {
    @MainActor static let profile: DeviceProfile? =
        StandInCamera.profile ?? DeviceProfile.named(DeviceProfile.currentIdentifier)
}

enum CameraSide: Sendable {
    case back, front
}

/// How the camera is set up (from the settings): photos, videos, and Live Photos.
struct CaptureOptions: Equatable, Sendable {
    var resolution: AppSettings.VideoResolution
    var frameRate: Int
    var hdr: Bool
    var autoLowLightFPS: Bool
    var live: Bool
    var photoResolution: PhotoResolution
    var captureRAW: Bool
    var captureProRAW: Bool
    var proVideoFormat: ProVideoFormat
    var recordToExternalStorage: Bool
    var macroControl: Bool
    var macroMode: MacroMode
    var prioritizeFasterShooting: Bool
    var allowAudioPlayback: Bool
    var mirrorFrontCamera: Bool
    var lensCorrection: Bool
    var lockVideoCamera: Bool
    var lockVideoWhiteBalance: Bool
    var style: PhotographicStyle?
    var filter: PhotoFilter?
    var filterIntensity: Double
    var autoDepth: Bool
    var portraitAperture: Double
    var portraitLighting: PortraitLighting
    var actionMode: Bool
    var cinematicAperture: Double
    var audioChannelMode: AudioChannelMode
    var windNoiseRemoval: Bool
    var allowAirPodsMic: Bool
    var showHistogram: Bool
    var showWaveform: Bool
    var scanQRCodes: Bool
    var showLiveText: Bool
    var viewOutsideTheFrame: Bool
    var slowMotionRate: Int
    /// Seconds between pictures of a time-lapse; `nil` for automatic.
    var timeLapseInterval: Double?

    init(_ settings: AppSettings) {
        resolution = settings.videoResolution
        frameRate = settings.videoFrameRate
        hdr = settings.videoHDR
        autoLowLightFPS = settings.autoLowLightFPS
        live = settings.livePhotos
        photoResolution = settings.photoResolution
        captureRAW = settings.captureRAW
        captureProRAW = settings.captureProRAW
        proVideoFormat = settings.proVideoFormat
        recordToExternalStorage = settings.recordToExternalStorage
        macroControl = settings.macroControl
        macroMode = settings.macroMode
        prioritizeFasterShooting = settings.prioritizeFasterShooting
        allowAudioPlayback = settings.allowAudioPlayback
        mirrorFrontCamera = settings.mirrorFrontCamera
        lensCorrection = settings.lensCorrection
        lockVideoCamera = settings.lockVideoCamera
        lockVideoWhiteBalance = settings.lockVideoWhiteBalance
        style = settings.photographicStyle
        filter = settings.photoFilter
        filterIntensity = settings.filterIntensity
        autoDepth = settings.autoDepth
        portraitAperture = settings.portraitAperture
        portraitLighting = settings.portraitLighting
        actionMode = settings.actionMode
        cinematicAperture = settings.cinematicAperture
        audioChannelMode = settings.audioChannelMode
        windNoiseRemoval = settings.windNoiseRemoval
        allowAirPodsMic = settings.allowAirPodsMic
        showHistogram = settings.showHistogram
        showWaveform = settings.showWaveform
        scanQRCodes = settings.scanQRCodes
        showLiveText = settings.showLiveText
        viewOutsideTheFrame = settings.viewOutsideTheFrame
        slowMotionRate = settings.slowMotionRate
        timeLapseInterval = settings.timeLapseInterval > 0 ? settings.timeLapseInterval : nil
    }
}

/// What the camera can do right now.
struct CameraState: Equatable, Sendable {
    var ready = false
    var problem: String?
    var side = CameraSide.back
    var canFlip = false
    /// Zoom as people know it from Apple's camera: 0.5 ultra wide, 1 main camera, 2, 3 or 5 tele.
    /// (The zoom itself changes every frame of a glide, so it is the backend's `zoomNow`, apart
    /// from this state that changes rarely: what reads only this isn't redrawn while zooming.)
    var presets: [Double] = [1]
    var zoomRange: ClosedRange<Double> = 1...1
    var hasFlash = false
    var hasTorch = false
    var focusLocked = false
    /// Live Photos can be taken (this camera, photo mode).
    var canLive = false
    /// Bayer RAW (DNG) can be captured on this camera in photo mode.
    var canRAW = false
    /// Photo resolutions the active camera supports (subset of 12 / 24 / 48 MP).
    var availableResolutions: [PhotoResolution] = [.mp12]
    /// True when the camera detects a smudged lens (where supported by hardware).
    var lensSmudged = false
    /// True when the custom Metal + Core Image viewfinder is active instead of the system layer.
    var customPreviewActive = false
    /// True when the active camera supports depth data delivery (for Portrait & auto-depth).
    var canDepth = false
    /// True when a person, dog or cat is detected in photo mode (auto-depth enabled).
    var subjectDetected = false
    /// Live distance / lighting guidance in Portrait mode.
    var portraitHint: PortraitHint?
    /// QR code currently detected in the camera viewfinder (Photo mode when enabled).
    var detectedQR: ScannedQRCode?
    /// Live Text recognized in the camera viewfinder (Photo mode when enabled).
    var detectedText: String?
    /// True when the active camera supports Cinematic Video capture (iOS 26+).
    var canCinematic = false
    /// True when the device supports simultaneous multi-camera capture (Dual Capture & Outside Frame).
    var canMultiCam = false
    /// True when hardware wind noise removal is available on the active microphone input.
    var canWindNoiseRemoval = false
    /// What this iPhone's camera can do: the runtime checks, narrowed by the model's
    /// `DeviceProfile` (ProRAW, ProRes, Log, SSD, Spatial, Macro, Camera Control, Action, …).
    var capabilities = DeviceCapabilities()
    /// Connected USB-C external storage device, if any.
    var externalStorage: ExternalStorageInfo?
    /// True when the camera is close enough for the Macro Control toggle button to appear.
    var macroActive = false
    /// True while the iPhone 16+ Camera Control overlay is in fullscreen appearance.
    var controlsFullscreen = false
    /// What can be set by hand on this camera now; `nil` when nothing.
    var manualLimits: ManualLimits?
    /// The video format actually used (the wished one may not exist on this camera).
    var videoFormat: String?
}

/// Whether the shutter can take the next photo, as the camera itself says.
enum ShutterReadiness: Sendable {
    case ready
    /// Busy for a moment (or not started yet): a tap is taken, and served shortly.
    case busy
    /// Busy for longer (flash, processing): a tap is still taken, but waits.
    case notReady
}

/// A photo as it comes out of the camera, ready to be written to disk.
struct TakenPhoto: Sendable {
    var data: Data
    var heic: Bool
    var width: Int
    var height: Int
    /// The short video of a Live Photo, in a temporary file.
    var liveVideo: URL? = nil
    /// Companion Bayer DNG when RAW was enabled.
    var rawData: Data? = nil
    /// Non-destructive crop/edit (such as 16:9 or 1:1 aspect ratio).
    var edit: EditRecipe? = nil
}

struct PhotoRequest: Sendable {
    var format: AppSettings.PhotoFormat
    var flash: AppSettings.Flash
    /// Written into the file, like Apple's camera does.
    var location: ClientLocation?
    var trueNorth: Bool
    var takenAt: Date
    /// When it was asked for, for the timings.
    var requested = ContinuousClock.now
    /// A Live Photo: with its short video (when the camera can).
    var live = false
    /// Target photo resolution (12 / 24 / 48 MP).
    var resolution = PhotoResolution.mp24
    /// Also capture Bayer DNG when supported.
    var raw = false
    /// Capture Apple ProRAW (up to 48 MP) when supported by the device.
    var proRAW = false
    /// Prefer faster capture over maximum processing latency.
    var prioritizeFaster = true
    /// As fast as the camera can (`.speed`): the frames of a Night Mode series.
    var prioritizeFastest = false
    /// Mirror front-camera photos so they match the preview.
    var mirrorFrontCamera = false
    /// Include depth data (Portrait mode or automatic person/pet detection in Photo mode).
    var captureDepth = false
    /// Include Portrait Effects Matte when supported (Portrait mode).
    var capturePortraitMatte = false
}

struct VideoRequest: Sendable {
    var url: URL
    var location: ClientLocation?
    var takenAt: Date
    var timeZone: TimeZone
    /// Video, slow motion, cinematic, spatial or time-lapse.
    var mode = CameraMode.video
    /// Write directly to a connected USB-C external storage device when available.
    var preferExternalStorage = false
}

extension CaptureBackend {
    func takePhoto(_ request: PhotoRequest) async -> TakenPhoto? {
        await takePhoto(request, preview: nil)
    }
}

/// A camera for the camera screen: the real one (`DeviceCamera`), or the stand-in that the
/// simulator and the UI tests use (`StandInCamera`).
@MainActor
protocol CaptureBackend: AnyObject {
    var state: CameraState { get }
    /// The zoom as shown (0.5, 1, 2, …) as the camera has it now: every frame of a glide.
    var zoomNow: Double { get }
    /// A small picture of what the camera sees (without any look), a few times a second while
    /// `sampleLooks(true)`: for the filter buttons that show each filter on the live picture.
    var lookSample: CGImage? { get }
    /// How often the capture session was rebuilt (tests check that a filter doesn't).
    var reconfigurations: Int { get }
    /// Whether the next photo can be taken now.
    var shutterReadiness: ShutterReadiness { get }
    /// ISO, shutter, white balance and focus as the camera has them now (a few times a second).
    var readings: CameraReadings { get }
    /// Live RGB+Luma histogram and luma waveform data when enabled (`nil` when scopes are off).
    var liveScopes: LiveScopesData? { get }
    /// Live secondary camera image for the Picture-in-Picture overlay in Dual Capture mode.
    var dualPipImage: UIImage? { get }
    /// Shows what the camera sees.
    var previewView: UIView { get }
    /// Gets everything ready without starting, so the picture is there the moment the camera
    /// screen opens. Does nothing until the camera may be used.
    func prepare(mode: CameraMode, options: CaptureOptions)
    /// Starts the camera. `requested` is when the person asked for it, for the timings.
    func start(requested: ContinuousClock.Instant)
    func stop()
    /// The camera screen was left but the camera keeps running for a moment (`start` or `stop`
    /// ends this): do nothing with its pictures meanwhile.
    func standBy()
    /// Returns once the camera works in the new mode and shows its first picture. `true` when
    /// that picture was really seen (only then is the time worth keeping).
    func setMode(_ mode: CameraMode, options: CaptureOptions) async -> Bool
    /// Only how the picture looks changed (style, filter, portrait): into the next frame, no
    /// reconfiguration.
    func applyLook(_ options: CaptureOptions)
    /// Settings the camera takes without rebuilding the session (lens correction, QR, mirroring).
    func applyDevice(_ options: CaptureOptions)
    /// Turns the small live picture for the filter buttons on or off.
    func sampleLooks(_ on: Bool)
    /// Returns once the other camera shows its first picture; `true` as for `setMode`.
    func flip() async -> Bool
    /// Zoom as shown (0.5, 1, 2, …). `glide` for the lens buttons (about 0.3 s for any
    /// distance); otherwise it follows a finger closely. `zoomNow` follows the camera (the
    /// screen shows `CameraModel.zoom`, the zoom asked for).
    func zoom(to factor: Double, glide: Bool)
    /// A point in `previewView`. `lock` keeps focus and exposure until the next tap.
    func focus(at point: CGPoint, lock: Bool)
    func setTorch(_ on: Bool)
    /// Values set by hand; what is `nil` the camera decides. Kept across lenses and modes.
    func setManual(_ settings: ManualSettings)
    /// `preview` gets a small picture as soon as the photo is processed, before a Live Photo's
    /// video is finished, for the button next to the shutter.
    func takePhoto(_ request: PhotoRequest, preview: (@Sendable (CGImage) -> Void)?) async -> TakenPhoto?
    /// Captures a rapid burst of short exposures for Night Mode stacking.
    func takeNightBurst(
        count: Int, request: PhotoRequest, onFrame: @MainActor @escaping (Int, Int) -> Void
    ) async -> [Data]
    /// Takes a still photo without interrupting an active video recording.
    func takeStillWhileRecording(_ request: PhotoRequest) async -> TakenPhoto?
    func startRecording(_ request: VideoRequest) -> Bool
    /// Starts a QuickTake video recording from photo mode (temporarily detaching Live Photos).
    func startQuickTake(_ request: VideoRequest) -> Bool
    func pauseRecording()
    func resumeRecording()
    /// The finished video file, or `nil` when nothing usable was recorded.
    func stopRecording() async -> URL?
    /// Starts collecting frames for a Panorama (locks exposure and white balance).
    func startPanorama(direction: PanoramaDirection) -> Bool
    /// Stops Panorama capture, unlocks AE/AWB, and stitches frames into a HEIC photo.
    func stopPanorama(request: PhotoRequest) async -> TakenPhoto?
    /// Takes a composited front+back Dual Capture photo as a single file.
    func takeDualPhoto(_ request: PhotoRequest, corner: PiPCorner, swapped: Bool) async -> TakenPhoto?
    /// Starts recording a composited front+back Dual Capture video as a single file.
    func startDualRecording(_ request: VideoRequest, corner: PiPCorner, swapped: Bool) -> Bool
    /// Updates PiP layout / camera swap while Dual Capture preview is live.
    func updateDualLayout(corner: PiPCorner, swapped: Bool)
    /// Streams throttled low-resolution preview JPEGs off the main thread when Apple Watch is connected.
    func setWatchFrameHandler(_ handler: (@Sendable (Data) -> Void)?)
}
