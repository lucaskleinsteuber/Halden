import HaldenKit
import SwiftUI

/// The square where the picture was tapped, with the exposure sun beside it; gone after a
/// moment unless focus and exposure are locked.
struct CameraFocusSquare: View {
    let camera: CameraModel
    let ui: CameraScreenState

    var body: some View {
        ZStack {
            if let focusPoint = ui.focusPoint {
                GeometryReader { geo in
                    let sunOnRight = focusPoint.x < geo.size.width - 72
                    let sunOffset = -camera.manual.exposureBias / 2.0 * 32.0
                    ZStack {
                        Rectangle()
                            .strokeBorder(.yellow, lineWidth: 1.5)
                            .frame(width: 72, height: 72)
                        ZStack {
                            Rectangle()
                                .fill(.yellow.opacity(0.65))
                                .frame(width: 1.5, height: 72)
                            Image(systemName: "sun.max.fill")
                                .font(.system(size: 16, weight: .semibold))
                                .foregroundStyle(.yellow)
                                .padding(3)
                                .background(.black.opacity(0.45), in: .circle)
                                .offset(y: sunOffset)
                        }
                        .offset(x: sunOnRight ? 52 : -52)
                        .accessibilityElement()
                        .accessibilityLabel("Exposure \(ManualText.bias(camera.manual.exposureBias))")
                        .accessibilityIdentifier("focus-exposure-sun")
                    }
                    .position(focusPoint)
                    .allowsHitTesting(false)
                }
            }
        }
        .task(id: "\(ui.focusPoint?.x ?? -1),\(ui.focusPoint?.y ?? -1),\(ui.focusTouches)") {
            guard ui.focusPoint != nil else { return }
            try? await Task.sleep(for: .seconds(2.0))
            if !Task.isCancelled, !camera.backend.state.focusLocked { ui.focusPoint = nil }
        }
    }
}
