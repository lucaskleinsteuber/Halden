import HaldenKit
import HaldenUI
import SwiftUI

/// The row under the lens buttons: the modes, or the camera's controls while they are open
/// (swipe up and down between them), or nothing while recording.
struct CameraModeRow: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState

    var body: some View {
        if camera.recording || camera.burstCount > 0 || camera.isPanoramaCapturing {
            Color.clear.frame(height: CameraLayout.modeHeight)
        } else if ui.showControls {
            CameraDrawer(camera: camera, settings: settings, update: update, ui: ui, part: .chips)
                .frame(height: CameraLayout.modeHeight)
                .transition(.opacity)
                .simultaneousGesture(
                    DragGesture(minimumDistance: 18)
                        .onEnded { value in
                            guard abs(value.translation.height) > abs(value.translation.width),
                                value.translation.height > 24
                            else { return }
                            ui.closeControls()
                        }
                )
        } else {
            CameraModeStrip(camera: camera)
                .frame(height: CameraLayout.modeHeight)
                .transition(.opacity)
                .simultaneousGesture(
                    DragGesture(minimumDistance: 18)
                        .onEnded { value in
                            guard !camera.recording,
                                abs(value.translation.height) > abs(value.translation.width)
                            else { return }
                            let hasControls = camera.mode != .panorama && camera.mode != .dual
                            if value.translation.height < -24, hasControls { ui.openControls() }
                        }
                )
        }
    }
}

struct CameraModeStrip: View {
    let camera: CameraModel
    /// The fill that glides to the chosen mode.
    @Namespace private var chosenMode
    @ScaledMetric(relativeTo: .subheadline) private var textScale = 1.0

    private var state: CameraState { camera.backend.state }

    /// The modes this iPhone can do, the chosen one in the middle; also changed by swiping over
    /// the picture.
    private var visibleModes: [CameraMode] {
        CameraMode.strip.filter { CameraMode.available($0, state: state) }
    }

    var body: some View {
        let modes = visibleModes
        let widths = modes.map { CameraMode.labelWidth($0.title, scale: textScale) }
        let chosen = modes.firstIndex(of: camera.mode) ?? 0
        // Each label as wide as its text; the chosen one's centre in the middle of the screen.
        let before = widths.prefix(chosen).reduce(0, +)
        let total = widths.reduce(0, +)
        let shift = total / 2 - (before + widths[min(chosen, widths.count - 1)] / 2)
        return Color.clear
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay {
                HStack(spacing: 0) {
                    ForEach(Array(modes.enumerated()), id: \.element) { index, mode in
                        Button {
                            camera.switchTo(mode)
                        } label: {
                            Text(mode.title)
                                .font(.fjord(mode == camera.mode ? .captionEmphasis : .caption))
                                .lineLimit(1)
                                .fixedSize()
                                .foregroundStyle(mode == camera.mode ? .fjord(.onAccent) : .fjord(.text))
                                .padding(.horizontal, 12)
                                .frame(minHeight: 32)
                                .background {
                                    if mode == camera.mode {
                                        Color.clear.fjordFill(.accent, .control)
                                            .matchedGeometryEffect(id: "mode", in: chosenMode)
                                    }
                                }
                                .frame(width: widths[index], height: 44)
                                .contentShape(.rect)
                        }
                        .disabled(camera.recording)
                        .accessibilityAddTraits(mode == camera.mode ? .isSelected : [])
                        .accessibilityIdentifier("mode-\(mode.rawValue)")
                    }
                }
                .fixedSize()
                .offset(x: shift)
                .animation(FjordMotion.standard, value: camera.mode)
            }
            .clipped()
            .mask(
                LinearGradient(
                    stops: [
                        .init(color: .clear, location: 0), .init(color: .black, location: 0.12),
                        .init(color: .black, location: 0.88), .init(color: .clear, location: 1),
                    ], startPoint: .leading, endPoint: .trailing)
            )
            .opacity(camera.recording || camera.burstCount > 0 ? 0 : 1)
            .accessibilityHidden(camera.recording || camera.burstCount > 0)
    }
}
