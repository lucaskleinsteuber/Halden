import HaldenKit
import HaldenUI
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
                        FocusCorners()
                            .stroke(.white, lineWidth: 2)
                            .frame(width: 72, height: 72)
                        ZStack {
                            Rectangle()
                                .fill(.white.opacity(0.65))
                                .frame(width: 1.5, height: 72)
                            FjordIcon("sun.max.fill", size: 22)
                                .foregroundStyle(.white)
                                .padding(3)
                                .background(Color.cameraShade, in: .circle)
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

/// Four corners instead of a whole frame.
private struct FocusCorners: Shape {
    func path(in rect: CGRect) -> Path {
        let arm: CGFloat = 16
        var path = Path()
        for (x, y) in [(rect.minX, rect.minY), (rect.maxX, rect.minY), (rect.maxX, rect.maxY), (rect.minX, rect.maxY)] {
            let inX = x == rect.minX ? arm : -arm
            let inY = y == rect.minY ? arm : -arm
            path.move(to: CGPoint(x: x, y: y + inY))
            path.addLine(to: CGPoint(x: x, y: y))
            path.addLine(to: CGPoint(x: x + inX, y: y))
        }
        return path
    }
}
