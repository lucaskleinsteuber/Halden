import HaldenKit
import HaldenUI
import SwiftUI

/// The controls pinned to the top, with the recording time, burst counter or the chevron for
/// more controls in the middle.
struct CameraTopBar: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState

    private var state: CameraState { camera.backend.state }

    private var visibleTopControls: [TopBarControl] {
        let configured = CameraControls.sanitizedTopBar(settings.topBarControls)
        return camera.mode.isStill ? configured : configured.filter { !$0.photoOnly }
    }

    var body: some View {
        let items = visibleTopControls
        let split = (items.count + 1) / 2
        let left = Array(items.prefix(split))
        let right = Array(items.dropFirst(split))
        // The middle is the middle of the screen, however many buttons each side has.
        return ZStack {
            HStack(spacing: 0) {
                ForEach(left) { control in named(control) }
                Spacer(minLength: 0)
                ForEach(right) { control in named(control) }
            }
            topMiddle.frame(maxWidth: 180)
        }
        .frame(height: CameraLayout.topBarHeight)
        .padding(.horizontal, 12)
        // Where the picture goes up to the top (videos, 16:9), a band behind the buttons keeps
        // them readable and the picture's edge from cutting through them.
        .background {
            if !camera.mode.isStill || settings.photoAspectRatio == .sixteenByNine {
                LinearGradient(
                    colors: [.fjord(.camera).opacity(0.8), .fjord(.camera).opacity(0)], startPoint: .top,
                    endPoint: .bottom
                )
                .padding(.bottom, -28)
                .ignoresSafeArea(edges: .top)
                // Only a shade: touches go through to what lies under it.
                .allowsHitTesting(false)
            }
        }
    }

    /// The button, with its name under the icon when Settings › Appearance asks for it.
    @ViewBuilder private func named(_ control: TopBarControl) -> some View {
        if settings.cameraButtonNames, isOffered(control) {
            topControlView(control)
                .offset(y: -8)
                .frame(minWidth: 60)
                .overlay(alignment: .bottom) {
                    Text(name(of: control))
                        .font(.fjordFixed(13))
                        .foregroundStyle(.fjord(.textMuted))
                        .fixedSize()
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
        } else {
            topControlView(control)
        }
    }

    /// Whether there is a button at all in this mode (else its place stays empty).
    private func isOffered(_ control: TopBarControl) -> Bool {
        switch control {
        case .live: camera.mode == .photo && state.canLive
        case .manual: state.manualLimits != nil
        case .raw: state.canRAW
        default: true
        }
    }

    private func name(of control: TopBarControl) -> String {
        switch control {
        case .flash: camera.mode.isStill ? "Flash" : "Light"
        case .manual: "Manual"
        case .timer: "Timer"
        case .grid: "Grid"
        case .live: "Live"
        case .exposure: "Exposure"
        case .aspectRatio: "Shape"
        case .resolution: "Size"
        case .raw: "File"
        }
    }

    @ViewBuilder private func topControlView(_ control: TopBarControl) -> some View {
        switch control {
        case .flash: lightButton.frame(minWidth: 44, minHeight: 44)
        case .manual: manualButton.frame(width: 44, height: 44)
        case .timer: timerButton.frame(height: 44)
        case .grid: gridButton.frame(width: 44, height: 44)
        case .live: liveButton.frame(width: 44, height: 44)
        case .exposure: exposureTopButton.frame(height: 44)
        case .aspectRatio: aspectTopButton.frame(height: 44)
        case .resolution: resolutionTopButton.frame(height: 44)
        case .raw: rawTopButton.frame(height: 44)
        }
    }

    private var drawerToggleButton: some View {
        Button {
            if ui.showControls { ui.closeControls() } else { ui.openControls() }
        } label: {
            FjordIcon(ui.showControls ? "chevron.down" : "chevron.up", size: 22)
                .foregroundStyle(ui.showControls ? .fjord(.accentText) : .fjord(.text))
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .accessibilityLabel(ui.showControls ? "Hide camera controls" : "Show camera controls")
        .accessibilityIdentifier("camera-controls-toggle")
    }

    private var exposureTopButton: some View {
        Button {
            if ui.drawerPanel == .exposure { ui.closeControls() } else { ui.openControls(.exposure) }
        } label: {
            let bias = camera.manual.exposureBias
            Text(bias == 0 ? "±" : ManualText.bias(bias))
                .font(.fjord(.caption))
                .monospacedDigit()
                .foregroundStyle(bias != 0 ? .fjord(.accentText) : .fjord(.text))
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("Exposure \(ManualText.bias(camera.manual.exposureBias))")
        .accessibilityIdentifier("top-exposure")
    }

    private var aspectTopButton: some View {
        Button {
            let all = PhotoAspectRatio.allCases
            let next = all[((all.firstIndex(of: settings.photoAspectRatio) ?? 0) + 1) % all.count]
            update { $0.photoAspectRatio = next }
        } label: {
            Text(settings.photoAspectRatio.label)
                .font(.fjord(.caption))
                .monospacedDigit()
                .foregroundStyle(settings.photoAspectRatio != .fourByThree ? .fjord(.accentText) : .fjord(.text))
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("Aspect ratio \(settings.photoAspectRatio.label)")
        .accessibilityIdentifier("top-aspect")
    }

    private var resolutionTopButton: some View {
        Button {
            let options = state.availableResolutions
            guard !options.isEmpty else { return }
            let next = options[((options.firstIndex(of: settings.photoResolution) ?? 0) + 1) % options.count]
            update { $0.photoResolution = next }
            camera.settingsChanged()
        } label: {
            Text("\(settings.photoResolution.shortLabel) MP")
                .font(.fjord(.caption))
                .monospacedDigit()
                .foregroundStyle(settings.photoResolution == .mp48 ? .fjord(.accentText) : .fjord(.text))
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("Resolution \(settings.photoResolution.label)")
        .accessibilityIdentifier("top-resolution")
    }

    @ViewBuilder private var rawTopButton: some View {
        if state.canRAW {
            Button {
                update {
                    $0.captureRAW.toggle()
                    if $0.captureRAW { $0.livePhotos = false }
                }
                camera.settingsChanged()
            } label: {
                Text("RAW")
                    .font(.fjord(.caption))
                    .foregroundStyle(settings.captureRAW ? .fjord(.accentText) : .fjord(.text))
                    .frame(minWidth: 44, minHeight: 44)
            }
            .accessibilityLabel(settings.captureRAW ? "RAW on" : "RAW off")
            .accessibilityIdentifier("top-raw")
        } else {
            Color.clear.frame(width: 44, height: 44)
        }
    }

    /// Flash for photos and portraits, the light for videos.
    @ViewBuilder private var lightButton: some View {
        if camera.mode.isStill {
            Button {
                let next: AppSettings.Flash =
                    switch settings.flash {
                    case .auto: .on
                    case .on: .off
                    case .off: .auto
                    }
                update { $0.flash = next }
            } label: {
                HStack(spacing: 4) {
                    FjordIcon(flashSymbol, size: 24)
                    if settings.flash == .auto { Text("Auto").font(.fjord(.caption)).fixedSize() }
                }
                .foregroundStyle(settings.flash == .on ? .fjord(.accentText) : .fjord(.text))
                .frame(minWidth: 44, minHeight: 44)
            }
            .disabled(!state.hasFlash)
            .accessibilityLabel("Flash \(settings.flash.rawValue)")
            .accessibilityIdentifier("flash")
        } else {
            Button {
                camera.setTorch(!camera.torch)
            } label: {
                FjordIcon(camera.torch ? "flashlight.on.fill" : "flashlight.off.fill", size: 24)
                    .foregroundStyle(camera.torch ? .fjord(.accentText) : .fjord(.text))
                    .frame(width: 44, height: 44)
            }
            .disabled(!state.hasTorch)
            .accessibilityLabel(camera.torch ? "Light on" : "Light off")
            .accessibilityIdentifier("torch")
        }
    }

    private var manualOpen: Bool { ui.showControls && ui.drawerPanel == .manual }

    /// Shows or hides the manual values; blue while any is set.
    @ViewBuilder private var manualButton: some View {
        if state.manualLimits != nil {
            Button {
                if manualOpen { ui.closeControls() } else { ui.openControls(.manual) }
            } label: {
                FjordIcon("slider.horizontal.3", size: 24)
                    .foregroundStyle(camera.manual.isAutomatic ? .fjord(.text) : .fjord(.accentText))
                    .frame(width: 44, height: 44)
            }
            .accessibilityLabel(manualOpen ? "Hide manual settings" : "Manual settings")
            .accessibilityValue(camera.manual.isAutomatic ? "automatic" : "set")
            .accessibilityIdentifier("manual")
        } else {
            Color.clear
        }
    }

    private var timerButton: some View {
        Button {
            camera.timer = CameraControls.nextTimer(after: camera.timer)
        } label: {
            HStack(spacing: 3) {
                FjordIcon("timer", size: 24)
                if camera.timer > 0 { Text("\(camera.timer) s").font(.fjord(.caption)).monospacedDigit().fixedSize() }
            }
            .foregroundStyle(camera.timer > 0 ? .fjord(.accentText) : .fjord(.text))
            .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel(camera.timer == 0 ? "Self-timer off" : "Self-timer \(camera.timer) seconds")
        .accessibilityIdentifier("timer")
    }

    private var gridButton: some View {
        Button {
            update { $0.showGrid.toggle() }
        } label: {
            FjordIcon("grid", size: 24)
                .foregroundStyle(settings.showGrid ? .fjord(.accentText) : .fjord(.text))
                .frame(width: 44, height: 44)
        }
        .accessibilityLabel(settings.showGrid ? "Hide grid" : "Show grid")
        .accessibilityIdentifier("grid")
    }

    /// Live Photos on or off; in its place for videos, so nothing moves.
    @ViewBuilder private var liveButton: some View {
        if camera.mode == .photo && state.canLive {
            Button {
                update {
                    $0.livePhotos.toggle()
                    if $0.livePhotos { $0.captureRAW = false }
                }
                camera.settingsChanged()
            } label: {
                let active = settings.livePhotos && !settings.captureRAW
                FjordIcon(active ? "livephoto" : "livephoto.slash", size: 24)
                    .foregroundStyle(active ? .fjord(.accentText) : .fjord(.text))
                    .frame(width: 44, height: 44)
            }
            .accessibilityLabel(settings.livePhotos && !settings.captureRAW ? "Live Photo on" : "Live Photo off")
            .accessibilityIdentifier("live")
        } else {
            Color.clear
        }
    }

    /// Recording time while recording, burst counter while bursting, the format menu for videos,
    /// or the drawer chevron for photos.
    @ViewBuilder private var topMiddle: some View {
        if let since = camera.recordingSince {
            TimelineView(.periodic(from: since, by: 1)) { context in
                let elapsed = ShutterGestures.recordingElapsed(
                    started: since, pausedAt: camera.recordingPausedAt, totalPaused: camera.recordingPausedTotal,
                    now: context.date)
                HStack(spacing: 4) {
                    if camera.isRecordingPaused {
                        FjordIcon("pause.fill", size: 16)
                    }
                    Text(Duration.seconds(elapsed).formatted(.time(pattern: .minuteSecond)))
                }
                .font(.fjord(.bodyEmphasis))
                .monospacedDigit()
                .foregroundStyle(.white)
                .padding(.horizontal, 12)
                .frame(minHeight: 32)
                .fjordFill(camera.isRecordingPaused ? .field : .danger, .control)
            }
            .accessibilityLabel(camera.isRecordingPaused ? "Recording paused" : "Recording time")
            .accessibilityIdentifier("recording-time")
        } else if camera.burstCount > 0 {
            Text("\(camera.burstCount)")
                .font(.fjord(.bodyEmphasis))
                .monospacedDigit()
                .foregroundStyle(.fjord(.onAccent))
                .padding(.horizontal, 12)
                .frame(minHeight: 32)
                .fjordFill(.accent, .control)
                .accessibilityLabel("Burst \(camera.burstCount) photos")
                .accessibilityIdentifier("burst-counter")
        } else if camera.mode == .panorama || camera.mode == .dual {
            Color.clear
        } else {
            drawerToggleButton
        }
    }

    private var flashSymbol: String {
        switch settings.flash {
        case .auto: "bolt.badge.automatic"
        case .on: "bolt.fill"
        case .off: "bolt.slash"
        }
    }
}

/// The video format, under the top bar, in the video modes while nothing is recorded.
struct CameraVideoFormatMenu: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void

    private var state: CameraState { camera.backend.state }

    var body: some View {
        if camera.mode.records && !camera.recording && camera.mode != .spatial {
            videoFormatMenu.padding(.top, 2)
        }
    }

    /// The video format, under the top bar: tap for size, frame rate, HDR and more.
    private var videoFormatMenu: some View {
        Menu {
            switch camera.mode {
            case .cinematic:
                Picker("Depth of field", selection: videoSetting(\.cinematicAperture)) {
                    ForEach([2.0, 2.8, 4.0, 5.6, 8.0, 11.0, 16.0], id: \.self) { f in
                        Text(CinematicRules.formatAperture(f)).tag(f)
                    }
                }
                Picker("Audio", selection: videoSetting(\.audioChannelMode)) {
                    ForEach(availableAudioChannels) { channel in
                        Text(channel.title).tag(channel)
                    }
                }
            case .slowMotion:
                Picker("Frame rate", selection: videoSetting(\.slowMotionRate)) {
                    Text("240 fps").tag(240)
                    Text("120 fps").tag(120)
                }
            case .timeLapse:
                Picker("A picture", selection: videoSetting(\.timeLapseInterval)) {
                    Text("Automatic").tag(0.0)
                    ForEach([0.5, 1, 2, 5, 10], id: \.self) { seconds in
                        Text("every \(CameraMode.intervalText(seconds))").tag(seconds)
                    }
                }
            default:
                Picker("Size", selection: videoSetting(\.videoResolution)) {
                    Text("4K").tag(AppSettings.VideoResolution.uhd4K)
                    Text("1080p").tag(AppSettings.VideoResolution.hd1080)
                }
                Picker("Frame rate", selection: videoSetting(\.videoFrameRate)) {
                    ForEach(CameraControls.videoFrameRates, id: \.self) { rate in
                        Text(CameraControls.frameRateLabel(rate)).tag(rate)
                    }
                }
                Toggle("HDR", isOn: videoSetting(\.videoHDR))
                if state.capabilities.hasProVideo {
                    Picker("Pro video", selection: videoSetting(\.proVideoFormat)) {
                        ForEach(ProVideoFormat.available(for: state.capabilities)) { format in
                            Text(format.title).tag(format)
                        }
                    }
                }
                Toggle("Auto low-light FPS", isOn: videoSetting(\.autoLowLightFPS))
            }
        } label: {
            Text(state.videoFormat ?? "Video")
                .font(.fjord(.caption))
                .lineLimit(1)
                .minimumScaleFactor(0.8)
                .foregroundStyle(.white)
                .padding(.horizontal, 12)
                .frame(minHeight: 32)
                .background(Color.cameraShade, in: .capsule)
                .frame(minHeight: 44)
                .contentShape(.rect)
        }
        .accessibilityIdentifier("video-format")
    }

    /// A video setting changed right here; the camera takes it at once.
    private func videoSetting<Value>(_ keyPath: WritableKeyPath<AppSettings, Value>) -> Binding<Value> {
        Binding(
            get: { settings[keyPath: keyPath] },
            set: { value in
                update { $0[keyPath: keyPath] = value }
                camera.settingsChanged()
            })
    }

    private var availableAudioChannels: [AudioChannelMode] {
        state.capabilities.canSpatialAudio ? [.spatial, .stereo, .mono] : [.stereo, .mono]
    }
}
