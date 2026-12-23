import HaldenKit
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
                ForEach(left) { control in topControlView(control) }
                Spacer(minLength: 0)
                ForEach(right) { control in topControlView(control) }
            }
            topMiddle.frame(maxWidth: 180)
        }
        .font(.title3)
        .frame(height: CameraLayout.topBarHeight)
        .padding(.horizontal, 12)
        // Where the picture goes up to the top (videos, 16:9), a band behind the buttons keeps
        // them readable and the picture's edge from cutting through them.
        .background {
            if !camera.mode.isStill || settings.photoAspectRatio == .sixteenByNine {
                LinearGradient(colors: [.black.opacity(0.7), .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                    .padding(.bottom, -28)
                    .ignoresSafeArea(edges: .top)
                    // Only a shade: touches go through to what lies under it.
                    .allowsHitTesting(false)
            }
        }
    }

    @ViewBuilder private func topControlView(_ control: TopBarControl) -> some View {
        switch control {
        case .flash: lightButton.frame(width: 44, height: 44)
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
            withAnimation(.snappy(duration: 0.2)) {
                ui.showControls.toggle()
                if ui.showControls { ui.showManual = false }
            }
        } label: {
            Image(systemName: ui.showControls ? "chevron.down" : "chevron.up")
                .font(.body.weight(.semibold))
                .foregroundStyle(ui.showControls ? .yellow : .white)
                .frame(width: 44, height: 44)
                .background(.white.opacity(0.14), in: .circle)
                .frame(width: 44, height: 44)
        }
        .accessibilityLabel(ui.showControls ? "Hide camera controls" : "Show camera controls")
        .accessibilityIdentifier("camera-controls-toggle")
    }

    private var exposureTopButton: some View {
        Button {
            withAnimation(.snappy(duration: 0.2)) {
                ui.showControls = true
                ui.showManual = false
                ui.drawerPanel = .exposure
            }
        } label: {
            let bias = camera.manual.exposureBias
            Text(bias == 0 ? "±" : ManualText.bias(bias))
                .font(.caption.bold().monospacedDigit())
                .foregroundStyle(bias != 0 ? .yellow : .white)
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
                .font(.caption.bold().monospacedDigit())
                .foregroundStyle(settings.photoAspectRatio != .fourByThree ? .yellow : .white)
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
            Text("\(settings.photoResolution.shortLabel)MP")
                .font(.caption2.bold().monospacedDigit())
                .foregroundStyle(settings.photoResolution == .mp48 ? .yellow : .white)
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
                    .font(.caption2.bold())
                    .foregroundStyle(settings.captureRAW ? .yellow : .white)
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
                Image(systemName: flashSymbol)
                    .foregroundStyle(settings.flash == .on ? .yellow : .white)
                    .frame(width: 44, height: 44)
            }
            .disabled(!state.hasFlash)
            .accessibilityLabel("Flash \(settings.flash.rawValue)")
            .accessibilityIdentifier("flash")
        } else {
            Button {
                camera.setTorch(!camera.torch)
            } label: {
                Image(systemName: camera.torch ? "flashlight.on.fill" : "flashlight.off.fill")
                    .foregroundStyle(camera.torch ? .yellow : .white)
                    .frame(width: 44, height: 44)
            }
            .disabled(!state.hasTorch)
            .accessibilityLabel(camera.torch ? "Light on" : "Light off")
            .accessibilityIdentifier("torch")
        }
    }

    /// Shows or hides the manual values; yellow while any is set.
    @ViewBuilder private var manualButton: some View {
        if state.manualLimits != nil {
            Button {
                withAnimation(.snappy(duration: 0.2)) {
                    ui.showManual.toggle()
                    if ui.showManual { ui.showControls = false }
                }
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .foregroundStyle(camera.manual.isAutomatic ? .white : .yellow)
                    .frame(width: 44, height: 44)
            }
            .accessibilityLabel(ui.showManual ? "Hide manual settings" : "Manual settings")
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
                Image(systemName: "timer")
                if camera.timer > 0 { Text("\(camera.timer)s").font(.footnote.bold().monospacedDigit()) }
            }
            .foregroundStyle(camera.timer > 0 ? .yellow : .white)
            .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel(camera.timer == 0 ? "Self-timer off" : "Self-timer \(camera.timer) seconds")
        .accessibilityIdentifier("timer")
    }

    private var gridButton: some View {
        Button {
            update { $0.showGrid.toggle() }
        } label: {
            Image(systemName: "grid")
                .foregroundStyle(settings.showGrid ? .yellow : .white)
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
                Image(systemName: active ? "livephoto" : "livephoto.slash")
                    .foregroundStyle(active ? .yellow : .white)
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
                        Image(systemName: "pause.fill").font(.caption2)
                    }
                    Text(Duration.seconds(elapsed).formatted(.time(pattern: .minuteSecond)))
                }
                .font(.body.monospacedDigit())
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(camera.isRecordingPaused ? Color.gray : Color.red, in: .rect(cornerRadius: 4))
            }
            .accessibilityLabel(camera.isRecordingPaused ? "Recording paused" : "Recording time")
            .accessibilityIdentifier("recording-time")
        } else if camera.burstCount > 0 {
            Text("\(camera.burstCount)")
                .font(.body.bold().monospacedDigit())
                .foregroundStyle(.black)
                .padding(.horizontal, 10)
                .padding(.vertical, 2)
                .background(.yellow, in: .capsule)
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
                .font(.caption2.bold())
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .foregroundStyle(.white)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(.black.opacity(0.5), in: .capsule)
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
