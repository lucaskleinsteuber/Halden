import HaldenKit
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
            // Like Apple's camera: the controls take the place of the modes while open.
            CameraDrawer(
                camera: camera, settings: settings, update: update,
                expanded: Binding(get: { ui.drawerPanel }, set: { ui.drawerPanel = $0 }), part: .chips
            )
            .frame(height: CameraLayout.modeHeight)
            .transition(.opacity)
            .simultaneousGesture(
                DragGesture(minimumDistance: 18)
                    .onEnded { value in
                        guard abs(value.translation.height) > abs(value.translation.width),
                            value.translation.height > 24
                        else { return }
                        withAnimation(.snappy(duration: 0.2)) { ui.showControls = false }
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
                            withAnimation(.snappy(duration: 0.2)) {
                                if value.translation.height < -24 {
                                    ui.showControls = true
                                    ui.showManual = false
                                } else if value.translation.height > 24 {
                                    ui.showControls = false
                                }
                            }
                        }
                )
        }
    }
}

struct CameraModeStrip: View {
    let camera: CameraModel
    @ScaledMetric(relativeTo: .footnote) private var textScale = 1.0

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
                            Text(mode.title.uppercased())
                                .font(.footnote.weight(.semibold))
                                .lineLimit(1)
                                .fixedSize()
                                .foregroundStyle(mode == camera.mode ? .yellow : .white)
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
                .animation(.snappy(duration: 0.25), value: camera.mode)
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
