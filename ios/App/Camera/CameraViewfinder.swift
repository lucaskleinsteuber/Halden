import AVKit
import HaldenKit
import HaldenUI
import SwiftUI

/// The picture on the camera screen, with what lies on it, and the hardware buttons.
struct CameraViewfinder: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState
    let motion: MotionTracker

    /// Where the drag on the exposure sun started.
    @State private var focusSunStartBias: Double?
    @State private var pinchStart = 1.0
    @State private var hardwareBurstTask: Task<Void, Never>?

    private var state: CameraState { camera.backend.state }

    /// The picture as it will be taken: 4:3, 1:1 or 16:9 for photos, 16:9 in the middle for
    /// videos (like Apple's camera, the controls lie over it).
    var body: some View {
        let still = camera.mode.isStill
        let ratio = still ? settings.photoAspectRatio.portraitRatio : (9.0 / 16.0)
        let fullFrame = !still || settings.photoAspectRatio == .sixteenByNine
        Group {
            if state.ready {
                CameraPreviewHost(
                    preview: camera.backend.previewView,
                    hasFocusPoint: ui.focusPoint != nil,
                    hardwareEnabled: ui.cameraVisible && state.ready,
                    tap: { point in
                        // The first tap puts the open controls away, the next one focuses.
                        guard !ui.showControls else { return ui.closeControls() }
                        ui.focusPoint = point
                        ui.focusTouches += 1
                        camera.backend.focus(at: point, lock: false)
                    },
                    hold: { point in
                        ui.focusPoint = point
                        ui.focusTouches += 1
                        camera.backend.focus(at: point, lock: true)
                    },
                    pinch: { scale, began in
                        if began { pinchStart = camera.zoom }
                        camera.zoom(
                            to: Zoom.pinched(from: pinchStart, scale: scale, in: state.zoomRange), glide: false)
                    },
                    swipe: { towardsLeft in camera.switchMode(by: towardsLeft ? 1 : -1) },
                    verticalDrag: { dy, began in
                        if began { focusSunStartBias = camera.manual.exposureBias }
                        let start = focusSunStartBias ?? camera.manual.exposureBias
                        let bias = ShutterGestures.sunExposureBias(from: start, dy: dy)
                        camera.setManual { $0.exposureBias = bias }
                        ui.focusTouches += 1
                    },
                    hardwarePrimary: { phase in handleHardwarePrimary(phase) },
                    hardwareSecondary: { phase in handleHardwareSecondary(phase) }
                )
                // In the same place as the picture, so a tap and its square line up.
                .overlay {
                    if settings.showGrid { ThirdsGrid().allowsHitTesting(false) }
                }
                // While the mode changes: blurred and still, as in Apple's camera.
                .overlay {
                    SwitchBlur(on: camera.switching).allowsHitTesting(false)
                    if camera.switching {
                        Color.clear.allowsHitTesting(false).accessibilityIdentifier("camera-switching")
                    }
                }
                .scaleEffect(ui.focusing ? 2.5 : 1)
                .clipped()
                .animation(FjordMotion.standard, value: ui.focusing)
                .accessibilityIdentifier("camera-preview")
                // For the UI tests: how often the camera was rebuilt (a filter must not do it).
                .accessibilityValue(CameraTesting.exposesValues ? "\(camera.backend.reconfigurations)" : "")
            } else {
                Text(state.problem ?? "Starting the camera…")
                    .font(.fjord(.body))
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.fjord(.text))
                    .padding()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityIdentifier("no-camera")
            }
        }
        .aspectRatio(ratio, contentMode: .fit)
        .overlay(alignment: .topTrailing) {
            if state.ready, settings.showHistogram || settings.showWaveform {
                ScopesLayer(backend: camera.backend, settings: settings)
                    .padding(.top, fullFrame ? CameraLayout.topBarHeight + 56 : 12)
                    .padding(.trailing, 12)
            }
        }
        .overlay {
            if state.ready {
                if camera.mode == .dual {
                    DualPreviewOverlay(
                        corner: Binding(get: { camera.dualCorner }, set: { camera.dualCorner = $0 }),
                        kind: Binding(get: { camera.dualKind }, set: { camera.dualKind = $0 }),
                        swapped: camera.dualSwapped,
                        recording: camera.recording,
                        backend: camera.backend,
                        onSwap: { camera.swapDualCameras() }
                    )
                } else if camera.mode == .panorama {
                    PanoramaLayer(camera: camera, motion: motion)
                } else if camera.isNightCapturing {
                    NightHoldLayer(camera: camera, motion: motion)
                } else if settings.showLevel {
                    LevelLayer(motion: motion)
                }
                if settings.viewOutsideTheFrame && camera.mode == .photo {
                    OutsideFrameLayer(camera: camera)
                }
                CameraFocusSquare(camera: camera, ui: ui)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: fullFrame ? .center : .top)
        .padding(.top, fullFrame ? 0 : CameraLayout.topBarHeight)
        .ignoresSafeArea(edges: fullFrame ? .all : [])
        // No glide between 4:3 and 16:9: the picture and everything on it change shape together,
        // at once, under the short blur, so nothing moves out of step.
        .onChange(of: state.side) { _, _ in ui.smudgeDismissed = false }
        .onChange(of: state.lensSmudged) { _, smudged in if !smudged { ui.smudgeDismissed = false } }
        .onChange(of: ui.showControls && ui.drawerPanel == .filter) { _, open in camera.backend.sampleLooks(open) }
        .onDisappear {
            hardwareBurstTask?.cancel()
            hardwareBurstTask = nil
        }
    }

    /// Volume Up: tap captures / toggles recording; hold in photo mode shoots a burst when enabled.
    private func handleHardwarePrimary(_ phase: AVCaptureEventPhase) {
        switch phase {
        case .began:
            guard camera.mode == .photo, !camera.recording, settings.volumeUpForBurst else { return }
            hardwareBurstTask?.cancel()
            hardwareBurstTask = Task {
                try? await Task.sleep(for: .seconds(ShutterGestures.quickTakeHoldSeconds))
                guard !Task.isCancelled, camera.mode == .photo, !camera.recording else { return }
                camera.startBurst()
            }
        case .ended:
            hardwareBurstTask?.cancel()
            hardwareBurstTask = nil
            if camera.burstCount > 0 {
                camera.stopBurst()
            } else {
                camera.shutter()
            }
        case .cancelled:
            hardwareBurstTask?.cancel()
            hardwareBurstTask = nil
            if camera.burstCount > 0 { camera.stopBurst() }
        @unknown default:
            break
        }
    }

    /// Volume Down / AirPods stem: tap captures or starts/stops recording.
    private func handleHardwareSecondary(_ phase: AVCaptureEventPhase) {
        if phase == .ended { camera.shutter() }
    }
}
