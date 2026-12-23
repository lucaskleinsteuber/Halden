import HaldenKit
import HaldenUI
import NetworkExtension
import SwiftUI
import UIKit

/// What the QR code on the picture does, and the button for the text on it, shown in the camera viewfinder when detected.
struct ViewfinderScannerBar: View {
    let qr: ScannedQRCode?
    let detectedText: String?
    let onTapQR: (ScannedQRCode) -> Void
    let onTapText: (String) -> Void

    var body: some View {
        HStack(spacing: 10) {
            if let qr {
                Button {
                    onTapQR(qr)
                } label: {
                    HStack(spacing: 6) {
                        FjordIcon(qr.symbol, size: 20)
                        Text(qr.pillTitle)
                            .font(.fjord(.captionEmphasis))
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                    .foregroundStyle(.fjord(.onAccent))
                    .padding(.horizontal, 16)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(.fjord(.accent), in: .capsule)
                }
                .accessibilityLabel(qr.accessibilityLabel)
                .accessibilityIdentifier("qr-action-pill")
            }
            if let detectedText, !detectedText.isEmpty {
                Button {
                    onTapText(detectedText)
                } label: {
                    FjordIcon("text.viewfinder", size: 22)
                        .foregroundStyle(.white)
                        .frame(width: 44, height: 44)
                        .background(Color.cameraShade, in: .circle)
                }
                .accessibilityLabel("Show detected text")
                .accessibilityIdentifier("live-text-button")
            }
        }
    }
}

/// Detail sheet for scanned Wi-Fi, contact, or plain-text QR codes.
struct ScannedQRSheet: View {
    let code: ScannedQRCode
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var statusMessage: String?

    var body: some View {
        NavigationStack {
            FjordForm {
                switch code.kind {
                case .url(let url):
                    Section {
                        Text(url.absoluteString)
                            .textSelection(.enabled)
                        Button("Open Link", fjordIcon: "safari") {
                            openURL(url)
                            dismiss()
                        }
                        .accessibilityIdentifier("qr-open-link")
                    } header: {
                        FjordGroupHeading("Link")
                    }
                case .wifi(let ssid, let password, let security, let hidden):
                    Section {
                        LabeledContent("Network", value: ssid)
                        LabeledContent("Security", value: security)
                        if let password {
                            LabeledContent("Password", value: password)
                        }
                        Button("Join Network", fjordIcon: "wifi") {
                            joinWiFi(ssid: ssid, password: password, security: security, hidden: hidden)
                        }
                        .accessibilityIdentifier("qr-join-wifi")
                        if let password {
                            Button("Copy Password", fjordIcon: "doc.on.doc") {
                                UIPasteboard.general.string = password
                                statusMessage = "Password copied."
                            }
                        }
                    } header: {
                        FjordGroupHeading("Wi-Fi Network")
                    }
                case .contact(let name, let phone, let email, _):
                    Section {
                        if !name.isEmpty { LabeledContent("Name", value: name) }
                        if let phone { LabeledContent("Phone", value: phone) }
                        if let email { LabeledContent("Email", value: email) }
                        Button("Copy Contact", fjordIcon: "doc.on.doc") {
                            UIPasteboard.general.string = code.raw
                            statusMessage = "Contact copied."
                        }
                    } header: {
                        FjordGroupHeading("Contact")
                    }
                case .haldenPairing(let link):
                    Section {
                        Text(link).font(.fjord(.mono))
                        Button("Copy Pairing Link", fjordIcon: "doc.on.doc") {
                            UIPasteboard.general.string = link
                            statusMessage = "Pairing link copied."
                        }
                    } header: {
                        FjordGroupHeading("Halden Server")
                    }
                case .text(let text):
                    Section {
                        Text(text).textSelection(.enabled)
                        Button("Copy Text", fjordIcon: "doc.on.doc") {
                            UIPasteboard.general.string = text
                            statusMessage = "Text copied."
                        }
                    } header: {
                        FjordGroupHeading("QR Text")
                    }
                }
                if let statusMessage {
                    Section {
                        Text(statusMessage)
                            .font(.fjord(.small))
                            .foregroundStyle(.fjord(.textMuted))
                    }
                }
            }
            .fjordPage()
            .navigationTitle("QR Code")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .accessibilityIdentifier("qr-sheet-done")
                }
                .sharedBackgroundVisibility(.hidden)
            }
        }
    }

    private func joinWiFi(ssid: String, password: String?, security: String, hidden: Bool) {
        let config: NEHotspotConfiguration
        if let password, security != "NOPASS" {
            config = NEHotspotConfiguration(ssid: ssid, passphrase: password, isWEP: security == "WEP")
        } else {
            config = NEHotspotConfiguration(ssid: ssid)
        }
        config.hidden = hidden
        NEHotspotConfigurationManager.shared.apply(config) { error in
            Task { @MainActor in
                if let error {
                    statusMessage = error.localizedDescription
                } else {
                    statusMessage = "Joined \"\(ssid)\"."
                }
            }
        }
    }
}

/// Sheet presenting Live Text recognized in the camera viewfinder for copying or sharing.
struct DetectedTextSheet: View {
    let text: String
    @Environment(\.dismiss) private var dismiss
    @State private var copied = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(text)
                        .font(.fjord(.body))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding()
                        .fjordFill(.field, .panel)
                        .accessibilityIdentifier("detected-text-content")
                    Button {
                        UIPasteboard.general.string = text
                        copied = true
                    } label: {
                        Label(copied ? "Copied" : "Copy Text", fjordIcon: copied ? "checkmark" : "doc.on.doc")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.fjord(.primary))
                    .accessibilityIdentifier("copy-detected-text")
                }
                .padding()
            }
            .fjordPage()
            .navigationTitle("Detected Text")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .accessibilityIdentifier("detected-text-done")
                }
                .sharedBackgroundVisibility(.hidden)
            }
        }
    }
}
