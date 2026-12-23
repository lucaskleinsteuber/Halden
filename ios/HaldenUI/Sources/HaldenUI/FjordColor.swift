import SwiftUI

/// An sRGB colour with the arithmetic the accent rules need (WCAG contrast and mixing).
public struct FjordRGB: Equatable, Hashable, Sendable {
    public var red: Double
    public var green: Double
    public var blue: Double
    public var alpha: Double

    public init(red: Double, green: Double, blue: Double, alpha: Double = 1) {
        (self.red, self.green, self.blue, self.alpha) = (red, green, blue, alpha)
    }

    public init(_ value: UInt32, alpha: Double = 1) {
        self.init(
            red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
            blue: Double(value & 0xFF) / 255, alpha: alpha)
    }

    public init?(hex: String) {
        let text = hex.trimmingCharacters(in: .whitespacesAndNewlines).drop { $0 == "#" }
        guard text.count == 6, text.allSatisfy(\.isHexDigit), let value = UInt32(text, radix: 16) else { return nil }
        self.init(value)
    }

    public static let white = FjordRGB(0xFFFFFF)
    public static let black = FjordRGB(0x000000)

    public var hex: String {
        let parts = [red, green, blue].map { Int(($0 * 255).rounded()) }
        return String(format: "#%02X%02X%02X", parts[0], parts[1], parts[2])
    }

    public func withAlpha(_ alpha: Double) -> FjordRGB {
        FjordRGB(red: red, green: green, blue: blue, alpha: alpha)
    }

    /// `amount` of `other` mixed into this colour (0 keeps it, 1 gives `other`).
    public func mixed(with other: FjordRGB, amount: Double) -> FjordRGB {
        func channel(_ a: Double, _ b: Double) -> Double { ((a + (b - a) * amount) * 255).rounded() / 255 }
        return FjordRGB(
            red: channel(red, other.red), green: channel(green, other.green), blue: channel(blue, other.blue))
    }

    public var relativeLuminance: Double {
        func linear(_ c: Double) -> Double { c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }

    public func contrast(with other: FjordRGB) -> Double {
        let (a, b) = (relativeLuminance, other.relativeLuminance)
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }

    public var color: Color { Color(.sRGB, red: red, green: green, blue: blue, opacity: alpha) }
}

public enum FjordToken: CaseIterable, Sendable {
    case text, textMuted, window, sidebar, field, line, hover, controlOff
    case accent, onAccent, accentText, danger, dangerText, warningText, scrim, camera, record
}

/// Every token for one combination of light or dark, accent and contrast (docs/DESIGN.md › Colour).
public struct FjordPalette: Equatable, Sendable {
    public var dark: Bool
    public var accent: FjordRGB
    public var increasedContrast: Bool

    public static let minimumTextContrast = 5.0
    static let darkWindow = FjordRGB(0x1C262E)
    static let lightWindow = FjordRGB(0xFBFCFD)

    public init(dark: Bool, accent: FjordRGB = FjordAccent.fjordBlue.rgb, increasedContrast: Bool = false) {
        (self.dark, self.accent, self.increasedContrast) = (dark, accent, increasedContrast)
    }

    public func rgb(_ token: FjordToken) -> FjordRGB {
        switch token {
        case .text: FjordRGB(dark ? 0xE6EDF2 : 0x1E2A33)
        case .textMuted: FjordRGB(dark ? 0xA3B3BF : 0x51616D)
        case .window: dark ? Self.darkWindow : Self.lightWindow
        case .sidebar: FjordRGB(dark ? 0x151E25 : 0xDCE5EB)
        case .field: FjordRGB(dark ? 0x26333D : 0xEEF2F5)
        case .line: FjordRGB(dark ? 0xFFFFFF : 0x1E2A33, alpha: increasedContrast ? 0.24 : dark ? 0.12 : 0.15)
        case .hover: FjordRGB(dark ? 0xFFFFFF : 0x1E2A33, alpha: 0.06)
        case .controlOff: FjordRGB(0x7E8E9A)
        case .accent: accent
        case .onAccent: Self.onAccent(for: accent)
        case .accentText: Self.accentText(for: accent, dark: dark)
        case .danger: FjordRGB(0xB5352C)
        case .dangerText: FjordRGB(dark ? 0xE07A70 : 0xB5352C)
        case .warningText: FjordRGB(dark ? 0xD9A441 : 0x775A24)
        case .scrim: FjordRGB(0x070F18)
        case .camera: FjordRGB(0x0B1116)
        case .record: FjordRGB(0xC8463C)
        }
    }

    /// The accent as text: on dark mixed with white (from 40 % in 5 % steps), on light mixed with
    /// black (from 0 %), until it reaches 5:1 against the window.
    public static func accentText(for accent: FjordRGB, dark: Bool) -> FjordRGB {
        let window = dark ? darkWindow : lightWindow
        let toward: FjordRGB = dark ? .white : .black
        var step = dark ? 8 : 0
        var candidate = accent.mixed(with: toward, amount: Double(step) / 20)
        while candidate.contrast(with: window) < minimumTextContrast, step < 20 {
            step += 1
            candidate = accent.mixed(with: toward, amount: Double(step) / 20)
        }
        return candidate
    }

    /// White or black, whichever reads better on the accent.
    public static func onAccent(for accent: FjordRGB) -> FjordRGB {
        accent.contrast(with: .white) >= accent.contrast(with: .black) ? .white : .black
    }
}

/// A token as a shape style: `.foregroundStyle(.fjord(.textMuted))`, `.background(.fjord(.field))`.
/// It follows the theme, accent and contrast of the view it is used in.
public struct FjordStyle: ShapeStyle {
    let token: FjordToken
    public func resolve(in environment: EnvironmentValues) -> Color {
        environment.fjordPalette.rgb(token).color
    }
}

extension ShapeStyle where Self == FjordStyle {
    public static func fjord(_ token: FjordToken) -> FjordStyle { FjordStyle(token: token) }
}

extension Color {
    /// A token as a `Color` that follows light and dark by itself, for places that take no shape
    /// style (tints, UIKit and AppKit). It doesn't follow the accent setting: pass the accent.
    public static func fjord(_ token: FjordToken, accent: FjordRGB = FjordAccent.fjordBlue.rgb) -> Color {
        #if os(watchOS)
            FjordPalette(dark: true, accent: accent).rgb(token).color
        #elseif canImport(UIKit)
            Color(uiColor: .fjord(token, accent: accent))
        #else
            Color(nsColor: .fjord(token, accent: accent))
        #endif
    }
}

#if canImport(UIKit) && !os(watchOS)
    import UIKit

    extension FjordRGB {
        public var uiColor: UIColor { UIColor(red: red, green: green, blue: blue, alpha: alpha) }
    }

    extension UIColor {
        public static func fjord(_ token: FjordToken, accent: FjordRGB = FjordAccent.fjordBlue.rgb) -> UIColor {
            UIColor { traits in
                FjordPalette(
                    dark: traits.userInterfaceStyle == .dark, accent: accent,
                    increasedContrast: traits.accessibilityContrast == .high
                ).rgb(token).uiColor
            }
        }
    }
#elseif canImport(AppKit)
    import AppKit

    extension FjordRGB {
        public var nsColor: NSColor { NSColor(srgbRed: red, green: green, blue: blue, alpha: alpha) }
    }

    extension NSColor {
        public static func fjord(_ token: FjordToken, accent: FjordRGB = FjordAccent.fjordBlue.rgb) -> NSColor {
            NSColor(name: nil) { appearance in
                let match = appearance.bestMatch(from: [
                    .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
                ])
                return FjordPalette(
                    dark: match == .darkAqua || match == .accessibilityHighContrastDarkAqua, accent: accent,
                    increasedContrast: match == .accessibilityHighContrastAqua
                        || match == .accessibilityHighContrastDarkAqua
                ).rgb(token).nsColor
            }
        }
    }
#endif
