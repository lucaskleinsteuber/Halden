import HaldenKit
import SwiftUI

/// The shutter between the last photo and the button that turns the camera around (pause and
/// still photo while recording).
struct CameraShutterRow<Gallery: View>: View {
    let camera: CameraModel
    let gallery: () -> Gallery

    @State private var shutterHoldTask: Task<Void, Never>?
    @State private var shutterPressed = false
    @State private var shutterStartZoom = 1.0
    @State private var shutterConsumedGesture = false

    private var state: CameraState { camera.backend.state }

    var body: some View {
        HStack {
            if camera.canPauseAndSnapStill {
                Button {
                    camera.togglePauseRecording()
                } label: {
                    Image(systemName: camera.isRecordingPaused ? "play.fill" : "pause.fill")
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(camera.isRecordingPaused ? .yellow : .white)
                        .frame(width: 52, height: 52)
                        .background(.white.opacity(0.18), in: .circle)
                }
                .accessibilityLabel(camera.isRecordingPaused ? "Resume recording" : "Pause recording")
                .accessibilityIdentifier("pause-recording")
            } else if camera.recording || camera.burstCount > 0 {
                Color.clear.frame(width: 52, height: 52)
            } else {
                gallery()
                    .frame(width: 52, height: 52)
            }
            Spacer()
            shutterButton
            Spacer()
            if camera.canPauseAndSnapStill {
                Button {
                    camera.takeStillWhileRecording()
                } label: {
                    ZStack {
                        Circle().strokeBorder(.white.opacity(0.65), lineWidth: 2).frame(width: 52, height: 52)
                        Circle().fill(.white).frame(width: 40, height: 40)
                    }
                    .frame(width: 52, height: 52)
                }
                .accessibilityLabel("Take photo while recording")
                .accessibilityIdentifier("capture-still")
            } else if camera.isQuickTake && !camera.isQuickTakeLocked {
                Image(systemName: "lock.open")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(width: 52, height: 52)
                    .background(.white.opacity(0.22), in: .circle)
                    .accessibilityIdentifier("quicktake-lock-target")
            } else if camera.recording || camera.burstCount > 0 {
                Color.clear.frame(width: 52, height: 52)
            } else {
                Button {
                    camera.flip()
                } label: {
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .font(.title3.weight(.semibold))
                        .frame(width: 52, height: 52)
                        .background(.white.opacity(0.15), in: .circle)
                }
                .disabled(!state.canFlip)
                .accessibilityLabel("Switch camera")
                .accessibilityIdentifier("flip-camera")
            }
        }
        .padding(.horizontal, 28)
        .onDisappear {
            shutterHoldTask?.cancel()
            shutterHoldTask = nil
        }
    }

    private var shutterButton: some View {
        Button {
            if shutterConsumedGesture {
                shutterConsumedGesture = false
                return
            }
            camera.shutter()
        } label: {
            ZStack {
                Circle().strokeBorder(.white, lineWidth: 4).frame(width: 76, height: 76)
                if let progress = camera.nightCaptureProgress {
                    Circle()
                        .trim(from: 0, to: progress)
                        .stroke(.yellow, style: StrokeStyle(lineWidth: 4, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                        .frame(width: 72, height: 72)
                        .accessibilityIdentifier("night-progress")
                    Circle().fill(.yellow.opacity(0.22)).frame(width: 60, height: 60)
                    Image(systemName: "moon.stars.fill")
                        .font(.title3.bold())
                        .foregroundStyle(.yellow)
                } else if camera.panoramaStitching {
                    Circle().fill(.white.opacity(0.22)).frame(width: 64, height: 64)
                    ProgressView().tint(.yellow)
                } else if camera.isPanoramaCapturing {
                    RoundedRectangle(cornerRadius: 6).fill(.white).frame(width: 30, height: 30)
                } else if camera.burstCount > 0 {
                    Circle().fill(.yellow).frame(width: 64, height: 64)
                    Text("\(camera.burstCount)")
                        .font(.title2.bold().monospacedDigit())
                        .foregroundStyle(.black)
                } else {
                    // One shape that changes: white circle (photo), red circle (video), red square
                    // (recording), so switching modes or starting a video morphs instead of jumping.
                    let video =
                        camera.recording || camera.mode.records || (camera.mode == .dual && camera.dualKind == .video)
                    RoundedRectangle(cornerRadius: camera.recording ? 6 : 32)
                        .fill(video ? Color.red : Color.white)
                        .frame(width: camera.recording ? 30 : 62, height: camera.recording ? 30 : 62)
                }
            }
            .animation(.snappy(duration: 0.22), value: camera.recording)
            .animation(.easeInOut(duration: 0.2), value: camera.mode.records)
        }
        .disabled(!state.ready)
        .simultaneousGesture(shutterGesture)
        .accessibilityLabel(
            camera.countdown != nil
                ? "Stop the self-timer"
                : camera.isPanoramaCapturing
                    ? "Stop panorama"
                    : camera.recording
                        ? "Stop recording"
                        : camera.mode == .dual
                            ? (camera.dualKind == .video ? "Record dual video" : "Take dual photo")
                            : camera.mode.shutterLabel
        )
        .accessibilityIdentifier("shutter")
    }

    /// Hold in photo mode for QuickTake video (drag right to lock, drag up to zoom); drag left
    /// from the shutter for a photo burst.
    private var shutterGesture: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { drag in
                guard state.ready else { return }
                if !shutterPressed && camera.mode == .photo && !camera.recording && camera.countdown == nil {
                    shutterPressed = true
                    shutterConsumedGesture = false
                    shutterStartZoom = camera.zoom
                    shutterHoldTask?.cancel()
                    shutterHoldTask = Task {
                        try? await Task.sleep(for: .seconds(ShutterGestures.quickTakeHoldSeconds))
                        guard !Task.isCancelled, shutterPressed, camera.burstCount == 0,
                            camera.mode == .photo, !camera.recording
                        else { return }
                        shutterConsumedGesture = true
                        camera.startQuickTake()
                    }
                }
                guard shutterPressed else { return }
                let action = ShutterGestures.evaluateDrag(
                    dx: drag.translation.width, dy: drag.translation.height,
                    quickTaking: camera.isQuickTake, locked: camera.isQuickTakeLocked,
                    startZoom: shutterStartZoom, zoomRange: state.zoomRange)
                switch action {
                case .none: break
                case .burst:
                    shutterHoldTask?.cancel()
                    shutterHoldTask = nil
                    shutterConsumedGesture = true
                    camera.startBurst()
                case .lockQuickTake:
                    shutterConsumedGesture = true
                    camera.lockQuickTake()
                case .quickTakeZoom(let zoom):
                    shutterConsumedGesture = true
                    camera.zoom(to: zoom, glide: false)
                }
            }
            .onEnded { _ in
                shutterPressed = false
                shutterHoldTask?.cancel()
                shutterHoldTask = nil
                if camera.burstCount > 0 {
                    shutterConsumedGesture = true
                    camera.stopBurst()
                } else if camera.isQuickTake && !camera.isQuickTakeLocked {
                    shutterConsumedGesture = true
                    camera.finishQuickTake()
                }
            }
    }
}
