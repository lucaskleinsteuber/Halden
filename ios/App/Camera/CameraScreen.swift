import AVKit
import HaldenKit
import HaldenUI
import SwiftUI
import UIKit

/// What the parts of the camera screen share. Each part reads only what it shows, so a change
/// redraws that part and not the whole screen.
@MainActor
@Observable
final class CameraScreenState {
    var focusPoint: CGPoint?
    var focusTouches = 0
    /// The controls stand where the modes were.
    private(set) var showControls = false
    /// The one control whose panel is open.
    var drawerPanel: CameraDrawer.Panel?
    var manualValue = ManualPanel.Value.iso
    /// The focus is being turned by hand: the picture bigger, to see what is sharp.
    var focusing = false
    var focalBadge: FocalLength?
    var focalBadgeTicks = 0
    var smudgeDismissed = false
    var cameraVisible = false

    func openControls(_ panel: CameraDrawer.Panel? = nil) {
        withAnimation(FjordMotion.standard) {
            showControls = true
            drawerPanel = panel
        }
    }

    func closeControls() {
        withAnimation(FjordMotion.standard) {
            showControls = false
            drawerPanel = nil
        }
    }

    /// Opens a control's panel in place of the one that is open, or closes it.
    func toggle(_ panel: CameraDrawer.Panel) {
        withAnimation(FjordMotion.quick) { drawerPanel = drawerPanel == panel ? nil : panel }
    }
}

/// Sizes the parts of the camera screen share.
enum CameraLayout {
    static let topBarHeight: CGFloat = 44
    static let modeHeight: CGFloat = 44
    static let shutterHeight: CGFloat = 84
    static let bottomGap: CGFloat = 10
}

/// The camera screen, in the app and on the Lock Screen, always dark: flash and options on top, the picture as it will be taken (4:3 for photos, 16:9 for
/// videos), the zoom buttons over its lower edge, the modes, and the shutter between the last
/// photo and the button that turns the camera around. Nothing moves when the mode changes.
struct CameraScreen<Gallery: View>: View {
    let camera: CameraModel
    let settings: AppSettings
    /// Changes a setting (flash, grid, video format) and keeps it.
    let update: ((inout AppSettings) -> Void) -> Void
    /// Left of the shutter: the last photo in the app, "Open Halden" on the Lock Screen.
    @ViewBuilder let gallery: () -> Gallery

    @State private var ui = CameraScreenState()
    @State private var motion = MotionTracker()

    var body: some View {
        ZStack {
            Color.fjord(.camera).ignoresSafeArea()
            CameraViewfinder(camera: camera, settings: settings, update: update, ui: ui, motion: motion)
            if !camera.mode.isStill || settings.photoAspectRatio == .sixteenByNine {
                // Where the picture runs behind the modes and the shutter: a shade, so they stay readable.
                LinearGradient(
                    colors: [.fjord(.camera).opacity(0), .fjord(.camera).opacity(0.75)], startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 300)
                .frame(maxHeight: .infinity, alignment: .bottom)
                .ignoresSafeArea()
                .allowsHitTesting(false)
            }
            controls
            CameraCountdown(camera: camera)
            CameraShotFlash(camera: camera)
        }
        .environment(\.colorScheme, .dark)
        .background { CameraMotionLink(camera: camera, motion: motion) }
        // Another mode has other controls.
        .onChange(of: camera.mode) { _, _ in
            if ui.drawerPanel != .manual || camera.mode == .panorama || camera.mode == .dual { ui.drawerPanel = nil }
            if ui.showControls && ui.drawerPanel == nil && (camera.mode == .panorama || camera.mode == .dual) {
                ui.closeControls()
            }
        }
        .onAppear {
            ui.cameraVisible = true
            camera.appear()
            if let deviceCamera = camera.backend as? DeviceCamera {
                deviceCamera.onControlStyleChanged = { style in
                    update { $0.photographicStyle = style }
                    camera.settingsChanged()
                }
            }
            motion.showLevel = settings.showLevel
            motion.start()
            camera.isOnTripod = motion.isOnTripod
        }
        .onDisappear {
            ui.cameraVisible = false
            motion.stop()
            camera.disappear()
        }
        .onChange(of: settings.showLevel) { _, on in motion.showLevel = on }
    }

    /// Laid out like Apple's camera: the modes start where the 4:3 picture ends, so the lens
    /// buttons lie on its lower edge; the room left is shared out between the modes and the
    /// shutter and below the shutter, always at least `bottomGap` above the tab bar.
    private var controls: some View {
        GeometryReader { geometry in
            let below = geometry.size.height - CameraLayout.topBarHeight - geometry.size.width * 4 / 3
            let free = max(below - CameraLayout.modeHeight - CameraLayout.shutterHeight, CameraLayout.bottomGap)
            let gap = min(max((free - CameraLayout.bottomGap) * 0.4, 0), 20)
            CameraControlStack(
                camera: camera, settings: settings, update: update, ui: ui, gap: gap, gallery: gallery
            )
            .frame(width: geometry.size.width)
            .padding(.bottom, free - gap)
        }
    }
}

/// The controls over the picture, from the top bar down to the shutter.
private struct CameraControlStack<Gallery: View>: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState
    let gap: CGFloat
    let gallery: () -> Gallery

    var body: some View {
        VStack(spacing: 0) {
            CameraTopBar(camera: camera, settings: settings, update: update, ui: ui)
            CameraHintsRow(camera: camera, settings: settings, ui: ui)
            CameraVideoFormatMenu(camera: camera, settings: settings, update: update)
            Spacer(minLength: 0)
            CameraProblemText(camera: camera)
            CameraDrawerDetail(camera: camera, settings: settings, update: update, ui: ui)
            CameraNotices(camera: camera, settings: settings, ui: ui)
            CameraZoomRow(camera: camera, settings: settings, update: update, ui: ui)
            CameraModeRow(camera: camera, settings: settings, update: update, ui: ui)
            Color.clear.frame(height: gap)
            CameraShutterRow(camera: camera, gallery: gallery).frame(height: CameraLayout.shutterHeight)
        }
        .modifier(DimForCameraControl(camera: camera))
        .foregroundStyle(.fjord(.text))
        .tint(.fjord(.text))
        .buttonStyle(.fjordPlain)
    }
}

/// Fades the controls while the Camera Control overlay covers them.
private struct DimForCameraControl: ViewModifier {
    let camera: CameraModel

    func body(content: Content) -> some View {
        let fullscreen = camera.backend.state.controlsFullscreen
        content
            .opacity(fullscreen ? 0.15 : 1)
            .animation(FjordMotion.standard, value: fullscreen)
    }
}

/// The details of the chosen control, over the picture, above the lens buttons.
private struct CameraDrawerDetail: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState

    var body: some View {
        // The manual values stay while recording: to pull focus.
        if ui.showControls, let panel = ui.drawerPanel, !camera.recording || panel == .manual {
            CameraDrawer(camera: camera, settings: settings, update: update, ui: ui, part: .detail)
                .padding(.bottom, 6)
                .transition(.opacity)
        }
    }
}

/// The self-timer's seconds.
private struct CameraCountdown: View {
    let camera: CameraModel

    var body: some View {
        if let left = camera.countdown {
            Text("\(left)")
                .font(.fjordFixed(120))
                .foregroundStyle(.white)
                .accessibilityIdentifier("countdown")
        }
    }
}

/// The short flash of the screen when a photo is taken.
private struct CameraShotFlash: View {
    let camera: CameraModel
    @State private var flash = false

    var body: some View {
        Color.black.opacity(flash ? 0.6 : 0).ignoresSafeArea().allowsHitTesting(false)
            .onChange(of: camera.shots) {
                flash = true
                withAnimation(FjordMotion.standard) { flash = false }
            }
    }
}

/// Passes on what the camera and the motion sensors tell each other; draws nothing.
private struct CameraMotionLink: View {
    let camera: CameraModel
    let motion: MotionTracker

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onChange(of: motion.isOnTripod) { _, tripod in camera.isOnTripod = tripod }
            .onChange(of: camera.isNightCapturing) { _, active in
                if active { motion.anchorHoldStill() } else { motion.clearHoldStill() }
            }
            .onChange(of: camera.isPanoramaCapturing) { _, active in
                if active {
                    motion.startPanorama(direction: camera.panoramaDirection)
                } else {
                    motion.stopPanorama()
                }
            }
            .onChange(of: motion.panoramaCompleted) { _, done in
                if done && camera.isPanoramaCapturing { camera.stopPanorama() }
            }
    }
}

/// Whether the UI tests run (then the screen tells them a few inner values).
enum CameraTesting {
    static let exposesValues = ProcessInfo.processInfo.arguments.contains { $0.hasPrefix("-ui-testing") }
}

extension CameraScreen where Gallery == EmptyView {
    init(camera: CameraModel, settings: AppSettings, update: @escaping ((inout AppSettings) -> Void) -> Void) {
        self.init(camera: camera, settings: settings, update: update) { EmptyView() }
    }
}

extension CameraMode {
    /// The order on the screen, as in Apple's camera (`video` stays immediately left of `photo`).
    static let strip: [CameraMode] = [
        .timeLapse, .slowMotion, .cinematic, .video, .photo, .portrait, .panorama, .dual, .spatial,
    ]

    var title: String {
        switch self {
        case .photo: "Photo"
        case .portrait: "Portrait"
        case .panorama: "Pano"
        case .dual: "Dual"
        case .video: "Video"
        case .cinematic: "Cinematic"
        case .slowMotion: "Slo-mo"
        case .timeLapse: "Time-lapse"
        case .spatial: "Spatial"
        }
    }

    var shutterLabel: String {
        switch self {
        case .photo: "Take a photo"
        case .portrait: "Take a portrait"
        case .panorama: "Start panorama"
        case .dual: "Take dual photo"
        case .video: "Record a video"
        case .cinematic: "Record cinematic video"
        case .slowMotion: "Record slow motion"
        case .timeLapse: "Record a time-lapse"
        case .spatial: "Record spatial video"
        }
    }

    /// "0.5 s", "2 s".
    static func intervalText(_ seconds: Double) -> String {
        (seconds == seconds.rounded() ? String(Int(seconds)) : String(seconds)) + " s"
    }
}

/// The zoom as a dial: marks in doublings, a long one with its number at every lens, the zoom
/// now in the middle.
struct ZoomDial: View {
    let zoom: Double
    let range: ClosedRange<Double>
    let presets: [Double]

    var body: some View {
        let marks = Zoom.dialMarks(in: range, presets: presets)
        VStack(spacing: 2) {
            Text(Zoom.text(zoom) + "×")
                .font(.fjord(.captionEmphasis))
                .monospacedDigit()
                .foregroundStyle(.fjord(.accentText))
            Canvas { context, size in
                let middle = size.width / 2
                for mark in marks {
                    let x = middle + Zoom.dialOffset(of: mark.value, current: zoom)
                    guard x > -20, x < size.width + 20 else { continue }
                    var line = Path()
                    line.move(to: CGPoint(x: x, y: mark.major ? 2 : 8))
                    line.addLine(to: CGPoint(x: x, y: 18))
                    context.stroke(line, with: .color(.white.opacity(mark.major ? 1 : 0.55)), lineWidth: 1)
                    if mark.major {
                        context.draw(
                            Text(Zoom.text(mark.value)).font(.fjordFixed(13)).foregroundStyle(.white),
                            at: CGPoint(x: x, y: 30))
                    }
                }
                var pointer = Path()
                pointer.move(to: CGPoint(x: middle, y: 0))
                pointer.addLine(to: CGPoint(x: middle, y: 20))
                context.stroke(pointer, with: .color(.fjord(.accentText)), lineWidth: 3)
            }
            .frame(height: 40)
            .mask(
                LinearGradient(
                    stops: [
                        .init(color: .clear, location: 0), .init(color: .black, location: 0.2),
                        .init(color: .black, location: 0.8), .init(color: .clear, location: 1),
                    ], startPoint: .leading, endPoint: .trailing))
        }
        .padding(.top, 2)
        .fjordFill(.window, .panel)
        .padding(.horizontal, 24)
        .accessibilityElement()
        .accessibilityLabel("Zoom \(Zoom.text(zoom))")
        .accessibilityIdentifier("zoom-dial")
    }
}

/// Lines in thirds, to line up a picture.
struct ThirdsGrid: View {
    var body: some View {
        GeometryReader { geometry in
            Path { path in
                for third in [1.0 / 3, 2.0 / 3] {
                    path.move(to: CGPoint(x: geometry.size.width * third, y: 0))
                    path.addLine(to: CGPoint(x: geometry.size.width * third, y: geometry.size.height))
                    path.move(to: CGPoint(x: 0, y: geometry.size.height * third))
                    path.addLine(to: CGPoint(x: geometry.size.width, y: geometry.size.height * third))
                }
            }
            .stroke(.white.opacity(0.35), lineWidth: 0.5)
        }
    }
}

/// Puts the camera's picture on screen and turns touches into focus, zoom and mode: tap to focus,
/// hold to lock focus and exposure, pinch to zoom, swipe sideways for the next mode.
struct CameraPreviewHost: UIViewRepresentable {
    let preview: UIView
    let hasFocusPoint: Bool
    let hardwareEnabled: Bool
    let tap: (CGPoint) -> Void
    let hold: (CGPoint) -> Void
    /// The scale since the pinch began, and whether it just began.
    let pinch: (Double, Bool) -> Void
    /// A swipe sideways: `true` towards the left.
    let swipe: (Bool) -> Void
    /// Vertical drag while the focus box is visible to slide exposure (sun icon).
    let verticalDrag: (Double, Bool) -> Void
    /// Hardware Volume Up / primary capture button events.
    let hardwarePrimary: (AVCaptureEventPhase) -> Void
    /// Hardware Volume Down / AirPods stem secondary capture events.
    let hardwareSecondary: (AVCaptureEventPhase) -> Void

    func makeUIView(context: Context) -> UIView {
        let host = UIView()
        preview.frame = host.bounds
        preview.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        host.addSubview(preview)
        let coordinator = context.coordinator
        coordinator.host = host
        var recognizers: [UIGestureRecognizer] = [
            UITapGestureRecognizer(target: coordinator, action: #selector(Coordinator.tapped(_:))),
            UIPinchGestureRecognizer(target: coordinator, action: #selector(Coordinator.pinched(_:))),
        ]
        let press = UILongPressGestureRecognizer(target: coordinator, action: #selector(Coordinator.held(_:)))
        press.minimumPressDuration = 0.6
        recognizers.append(press)
        let pan = UIPanGestureRecognizer(target: coordinator, action: #selector(Coordinator.panned(_:)))
        coordinator.sunPan = pan
        recognizers.append(pan)
        for direction in [UISwipeGestureRecognizer.Direction.left, .right] {
            let swipe = UISwipeGestureRecognizer(target: coordinator, action: #selector(Coordinator.swiped(_:)))
            swipe.direction = direction
            recognizers.append(swipe)
        }
        for recognizer in recognizers {
            recognizer.delegate = coordinator
            host.addGestureRecognizer(recognizer)
        }
        let interaction = AVCaptureEventInteraction(
            primary: { [weak coordinator] event in coordinator?.parent.hardwarePrimary(event.phase) },
            secondary: { [weak coordinator] event in coordinator?.parent.hardwareSecondary(event.phase) })
        interaction.isEnabled = hardwareEnabled
        host.addInteraction(interaction)
        coordinator.captureInteraction = interaction
        return host
    }

    func updateUIView(_ host: UIView, context: Context) {
        context.coordinator.parent = self
        context.coordinator.captureInteraction?.isEnabled = hardwareEnabled
        if preview.superview !== host {
            preview.frame = host.bounds
            host.addSubview(preview)
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var parent: CameraPreviewHost
        weak var host: UIView?
        weak var sunPan: UIPanGestureRecognizer?
        var captureInteraction: AVCaptureEventInteraction?

        /// Only touches on the picture itself: a drag on a slider or the zoom buttons lying over
        /// the picture is theirs, not a swipe to the next mode.
        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let host, let view = touch.view else { return true }
            return view === host || view.isDescendant(of: host)
        }

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            if gestureRecognizer === sunPan, let pan = gestureRecognizer as? UIPanGestureRecognizer {
                guard parent.hasFocusPoint else { return false }
                let velocity = pan.velocity(in: host)
                return abs(velocity.y) > abs(velocity.x)
            }
            return true
        }

        init(parent: CameraPreviewHost) {
            self.parent = parent
        }

        @objc func tapped(_ gesture: UITapGestureRecognizer) {
            parent.tap(gesture.location(in: gesture.view))
        }

        @objc func held(_ gesture: UILongPressGestureRecognizer) {
            if gesture.state == .began { parent.hold(gesture.location(in: gesture.view)) }
        }

        @objc func swiped(_ gesture: UISwipeGestureRecognizer) {
            parent.swipe(gesture.direction == .left)
        }

        @objc func pinched(_ gesture: UIPinchGestureRecognizer) {
            switch gesture.state {
            case .began: parent.pinch(Double(gesture.scale), true)
            case .changed: parent.pinch(Double(gesture.scale), false)
            default: break
            }
        }

        @objc func panned(_ gesture: UIPanGestureRecognizer) {
            let dy = Double(gesture.translation(in: gesture.view).y)
            switch gesture.state {
            case .began: parent.verticalDrag(0, true)
            case .changed: parent.verticalDrag(dy, false)
            default: break
            }
        }
    }
}

/// The blur over the picture while the camera changes mode, as in Apple's camera: fades in
/// quickly, out a little slower.
struct SwitchBlur: UIViewRepresentable {
    let on: Bool

    func makeUIView(context: Context) -> UIVisualEffectView {
        let view = UIVisualEffectView(effect: nil)
        // Only to look at: touches go on to the picture and the controls.
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: UIVisualEffectView, context: Context) {
        let blurred = view.effect != nil
        guard blurred != on else { return }
        let effect: UIVisualEffect? = on ? UIBlurEffect(style: .systemUltraThinMaterialDark) : nil
        UIView.animate(withDuration: on ? 0.08 : 0.18, delay: 0, options: [.beginFromCurrentState]) {
            view.effect = effect
        }
    }
}
