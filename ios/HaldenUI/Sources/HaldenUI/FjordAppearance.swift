import Observation
import SwiftUI

public enum FjordTheme: String, CaseIterable, Identifiable, Sendable {
    case dark, light, auto
    public var id: String { rawValue }
    public var title: String {
        switch self {
        case .dark: "Dark"
        case .light: "Light"
        case .auto: "Auto"
        }
    }
    /// The scheme SwiftUI is asked for; `nil` follows the device.
    public var colorScheme: ColorScheme? {
        switch self {
        case .dark: .dark
        case .light: .light
        case .auto: nil
        }
    }
}

public enum FjordCorners: String, CaseIterable, Identifiable, Sendable {
    case square, sharp, medium, round
    public var id: String { rawValue }
    public var title: String {
        switch self {
        case .square: "Square"
        case .sharp: "Sharp"
        case .medium: "Medium"
        case .round: "Round"
        }
    }
    /// Windows, sheets and panels.
    public var panel: CGFloat {
        switch self {
        case .square: 0
        case .sharp: 4
        case .medium: 12
        case .round: 20
        }
    }
    /// Album covers and single pictures. The photo grid itself has no corners.
    public var artwork: CGFloat {
        switch self {
        case .square: 0
        case .sharp: 3
        case .medium: 10
        case .round: 17
        }
    }
    /// Buttons, fields and segmented controls.
    public var control: CGFloat {
        switch self {
        case .square: 0
        case .sharp: 2
        case .medium: 6
        case .round: 10
        }
    }
}

public struct FjordAccent: Identifiable, Sendable, Equatable {
    public let name: String
    public let rgb: FjordRGB
    public var id: String { rgb.hex }

    public static let fjordBlue = FjordAccent(name: "Fjord blue", rgb: FjordRGB(0x1F6F8B))
    public static let all: [FjordAccent] = [
        fjordBlue,
        FjordAccent(name: "Cloudberry", rgb: FjordRGB(0xAF5D0E)),
        FjordAccent(name: "Moss", rgb: FjordRGB(0x4F7A3A)),
        FjordAccent(name: "Heather", rgb: FjordRGB(0x7A4F9E)),
        FjordAccent(name: "Cabin red", rgb: FjordRGB(0xB5352C)),
        FjordAccent(name: "Slate", rgb: FjordRGB(0x566673)),
    ]
}

/// What Settings › Appearance stores on this device.
public struct FjordAppearance: Equatable, Sendable {
    public var theme: FjordTheme = .dark
    public var accent: FjordRGB = FjordAccent.fjordBlue.rgb
    public var corners: FjordCorners = .medium

    public init() {}

    enum Key {
        static let theme = "appearance.theme"
        static let accent = "appearance.accent"
        static let corners = "appearance.corners"
    }

    /// Reads the stored choices; anything unreadable falls back to the default.
    public init(from defaults: UserDefaults) {
        if let stored = defaults.string(forKey: Key.theme).flatMap(FjordTheme.init) { theme = stored }
        if let stored = defaults.string(forKey: Key.accent).flatMap(FjordRGB.init(hex:)) { accent = stored }
        if let stored = defaults.string(forKey: Key.corners).flatMap(FjordCorners.init) { corners = stored }
    }

    public func save(to defaults: UserDefaults) {
        defaults.set(theme.rawValue, forKey: Key.theme)
        defaults.set(accent.hex, forKey: Key.accent)
        defaults.set(corners.rawValue, forKey: Key.corners)
    }

    /// The name of the accent: a preset's, or "Custom".
    public var accentName: String { FjordAccent.all.first { $0.rgb == accent }?.name ?? "Custom" }
}

/// The appearance in use; changes are stored and reach every view at once.
@MainActor @Observable
public final class FjordAppearanceStore {
    public var appearance: FjordAppearance {
        didSet { if appearance != oldValue { appearance.save(to: defaults) } }
    }
    @ObservationIgnored private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        appearance = FjordAppearance(from: defaults)
    }
}

extension EnvironmentValues {
    @Entry public var fjordAppearance = FjordAppearance()

    /// The tokens for the scheme, accent and contrast in effect here.
    public var fjordPalette: FjordPalette {
        FjordPalette(
            dark: colorScheme == .dark, accent: fjordAppearance.accent,
            increasedContrast: colorSchemeContrast == .increased)
    }

    public var fjordCorners: FjordCorners { fjordAppearance.corners }
}

extension View {
    /// Theme, accent, corners, font and tint for everything inside: once at the root of a window.
    /// `dark`: dark whatever the theme, with the status bar (while the camera is shown).
    public func fjordRoot(_ appearance: FjordAppearance, dark: Bool = false) -> some View {
        FjordFonts.register()
        return environment(\.fjordAppearance, appearance)
            .font(.fjord(.body))
            .tint(Color.fjord(.accentText, accent: appearance.accent))
            .preferredColorScheme(dark ? .dark : appearance.theme.colorScheme)
    }
}

/// Short ease-out curves, no springs (docs/DESIGN.md › Motion).
public enum FjordMotion {
    public static let press = Animation.easeOut(duration: 0.12)
    public static let quick = Animation.timingCurve(0.2, 0.8, 0.2, 1, duration: 0.15)
    public static let standard = Animation.timingCurve(0.2, 0.8, 0.2, 1, duration: 0.18)
    public static let page = Animation.timingCurve(0.2, 0.8, 0.2, 1, duration: 0.24)
    public static let reduced = Animation.easeOut(duration: 0.1)
}
