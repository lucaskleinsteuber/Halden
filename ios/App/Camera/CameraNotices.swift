import HaldenKit
import SwiftUI

/// The hints under the top bar.
struct CameraHintsRow: View {
    let camera: CameraModel
    let settings: AppSettings
    let ui: CameraScreenState

    var body: some View {
        CameraHints(
            camera: camera, settings: settings,
            smudgeDismissed: Binding(get: { ui.smudgeDismissed }, set: { ui.smudgeDismissed = $0 }),
            openNight: {
                withAnimation(.snappy(duration: 0.2)) {
                    ui.showManual = false
                    ui.showControls = true
                    ui.drawerPanel = .night
                }
            }
        )
        .padding(.top, 6)
    }
}

/// What went wrong with the last photo or video.
struct CameraProblemText: View {
    let camera: CameraModel

    var body: some View {
        if let problem = camera.problem {
            Text(problem)
                .font(.footnote)
                .foregroundStyle(.yellow)
                .padding(6)
                .background(.black.opacity(0.5), in: .rect(cornerRadius: 6))
                .padding(.bottom, 8)
        }
    }
}

/// Above the lens buttons: the focal length just chosen, or what the camera sees to tap on (a QR
/// code, text), with their sheets.
struct CameraNotices: View {
    let camera: CameraModel
    let settings: AppSettings
    let ui: CameraScreenState

    @State private var activeQRSheet: ScannedQRCode?
    @State private var activeTextSheet: String?
    @Environment(\.openURL) private var openURL

    var body: some View {
        // A stack that is always there (and empty most of the time), so an open sheet stays when
        // the code or text leaves the picture.
        VStack(spacing: 0) {
            if let focalBadge = ui.focalBadge {
                Text(focalBadge.label)
                    .font(.caption.bold().monospacedDigit())
                    .foregroundStyle(.yellow)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(.black.opacity(0.65), in: .capsule)
                    .padding(.bottom, 4)
                    .transition(.opacity)
                    .accessibilityIdentifier("focal-length-badge")
            } else if camera.mode == .photo && !camera.recording && camera.burstCount == 0 && !ui.showControls {
                scanner
            }
        }
        .sheet(
            isPresented: Binding(
                get: { activeQRSheet != nil },
                set: { if !$0 { activeQRSheet = nil } })
        ) {
            if let qr = activeQRSheet { ScannedQRSheet(code: qr) }
        }
        .sheet(
            isPresented: Binding(
                get: { activeTextSheet != nil },
                set: { if !$0 { activeTextSheet = nil } })
        ) {
            if let text = activeTextSheet { DetectedTextSheet(text: text) }
        }
        .task(id: ui.focalBadgeTicks) {
            guard ui.focalBadge != nil else { return }
            try? await Task.sleep(for: .seconds(1.5))
            if !Task.isCancelled { withAnimation(.easeOut(duration: 0.2)) { ui.focalBadge = nil } }
        }
    }

    @ViewBuilder private var scanner: some View {
        let state = camera.backend.state
        if state.detectedQR != nil || state.detectedText != nil {
            ViewfinderScannerBar(
                qr: settings.scanQRCodes ? state.detectedQR : nil,
                detectedText: settings.showLiveText ? state.detectedText : nil,
                onTapQR: { code in
                    if case .url(let url) = code.kind {
                        openURL(url)
                    } else {
                        activeQRSheet = code
                    }
                },
                onTapText: { text in activeTextSheet = text }
            )
            .padding(.bottom, 6)
        }
    }
}
