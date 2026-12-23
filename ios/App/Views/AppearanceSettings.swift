import HaldenKit
import HaldenUI
import SwiftUI

/// How Halden looks on this iPhone: theme, accent, corners and what is shown.
struct AppearanceSettings: View {
    @Environment(AppModel.self) private var app
    @Environment(FjordAppearanceStore.self) private var look

    var body: some View {
        @Bindable var look = look
        FjordForm {
            Section {
                choice("Theme", "Auto follows the iPhone. The camera is always dark.") {
                    FjordSegmented(FjordTheme.allCases, selection: $look.appearance.theme, title: \.title)
                        .accessibilityElement(children: .contain)
                        .accessibilityIdentifier("appearance-theme")
                }
                choice("Accent colour", "Marks what is chosen or can be tapped.") {
                    AccentSwatches(accent: $look.appearance.accent)
                }
                choice("Corners", "How round pictures, panels and buttons are.") {
                    FjordSegmented(FjordCorners.allCases, selection: $look.appearance.corners, title: \.title)
                        .accessibilityElement(children: .contain)
                        .accessibilityIdentifier("appearance-corners")
                }
            }
            Section {
                Toggle(isOn: app.setting(\.showFavoritesInGrid)) {
                    Explained("Favourites in the grid", "Shows a small heart on favourite photos and videos.")
                }
                .accessibilityIdentifier("show-favorites-in-grid")
                Toggle(isOn: app.setting(\.showBackedUpInGrid)) {
                    Explained(
                        "Check mark when backed up",
                        "Marks what is safely on your server. An arrow always marks what isn't there yet.")
                }
                .accessibilityIdentifier("show-backed-up-in-grid")
                Toggle(isOn: app.setting(\.cameraButtonNames)) {
                    Explained("Text under camera icons", "Adds a name to every button at the top of the camera.")
                }
                .accessibilityIdentifier("camera-button-names")
            }
            Section {
                Button("Back to the standard look") { look.appearance = FjordAppearance() }
                    .disabled(look.appearance == FjordAppearance())
                    .accessibilityIdentifier("appearance-reset")
            }
        }
        .fjordPage()
        .navigationTitle("Appearance")
    }

    private func choice(
        _ title: String, _ explanation: String, @ViewBuilder control: () -> some View
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Explained(title, explanation)
            control()
        }
        .padding(.vertical, 4)
    }
}

private struct AccentSwatches: View {
    @Binding var accent: FjordRGB

    var body: some View {
        HStack(spacing: 4) {
            ForEach(FjordAccent.all) { item in
                let chosen = item.rgb == accent
                Button {
                    accent = item.rgb
                } label: {
                    Circle().fill(item.rgb.color)
                        .frame(width: 32, height: 32)
                        .overlay {
                            if chosen {
                                FjordIcon("check", size: 18)
                                    .foregroundStyle(FjordPalette.onAccent(for: item.rgb).color)
                            }
                        }
                        .padding(4)
                        .overlay { if chosen { Circle().strokeBorder(.fjord(.accentText), lineWidth: 2) } }
                        .frame(width: 44, height: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.fjordPlain)
                .accessibilityLabel(item.name)
                .accessibilityAddTraits(chosen ? .isSelected : [])
                .accessibilityIdentifier("accent-\(item.name.lowercased().replacing(" ", with: "-"))")
            }
        }
    }
}
