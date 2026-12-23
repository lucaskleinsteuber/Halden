import HaldenKit
import SwiftUI

/// The lens buttons and the zoom dial, with the macro button beside them.
struct CameraZoomRow: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState

    var body: some View {
        ZoomButtons(
            camera: camera,
            focalBadge: Binding(get: { ui.focalBadge }, set: { ui.focalBadge = $0 }),
            focalBadgeTicks: Binding(get: { ui.focalBadgeTicks }, set: { ui.focalBadgeTicks = $0 })
        )
        .frame(height: 56)
        .overlay(alignment: .leading) {
            CameraMacroButton(camera: camera, settings: settings, update: update)
        }
    }
}

private struct CameraMacroButton: View {
    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void

    var body: some View {
        let state = camera.backend.state
        if state.capabilities.canMacroControl && settings.macroControl
            && (camera.mode == .photo || camera.mode == .video)
            && (state.macroActive || settings.macroMode != .auto)
        {
            let macroOn = settings.macroMode != .off
            Button {
                update { $0.macroMode = macroOn ? .off : .on }
                camera.settingsChanged()
            } label: {
                Image(systemName: "camera.macro")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(macroOn ? .black : .white)
                    .frame(width: 44, height: 44)
                    .background(macroOn ? Color.yellow : Color.black.opacity(0.55), in: .circle)
            }
            .padding(.leading, 16)
            .accessibilityLabel(macroOn ? "Macro on" : "Macro off")
            .accessibilityIdentifier("macro-toggle")
        }
    }
}
