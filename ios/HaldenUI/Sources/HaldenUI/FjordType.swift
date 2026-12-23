import CoreText
import SwiftUI

/// Schibsted Grotesk for the interface and JetBrains Mono for technical text, both in the package
/// (SIL Open Font License, docs/licenses). Two weights only: regular and medium.
public enum FjordFonts {
    public static let family = "Schibsted Grotesk"
    public static let monoFamily = "JetBrains Mono"

    /// Makes the fonts known to this process; the work is done once.
    public static func register() { _ = registered }

    private static let registered: Bool = {
        let files = Bundle.module.urls(forResourcesWithExtension: "ttf", subdirectory: nil) ?? []
        for file in files { CTFontManagerRegisterFontsForURL(file as CFURL, .process, nil) }
        return !files.isEmpty
    }()
}

/// The type scale (docs/DESIGN.md › Typography). Every role grows with Dynamic Type.
public enum FjordTextRole: CaseIterable, Sendable {
    case pageTitle, section, body, bodyEmphasis, caption, captionEmphasis, small, smallEmphasis, mono

    #if os(macOS)
        public var size: CGFloat {
            switch self {
            case .pageTitle: 24
            case .section: 20
            case .body, .bodyEmphasis: 15
            case .caption, .captionEmphasis, .small, .smallEmphasis, .mono: 13
            }
        }
    #else
        public var size: CGFloat {
            switch self {
            case .pageTitle: 28
            case .section: 20
            case .body, .bodyEmphasis: 17
            case .caption, .captionEmphasis, .mono: 15
            case .small, .smallEmphasis: 13
            }
        }
    #endif

    var style: Font.TextStyle {
        switch self {
        case .pageTitle: .title
        case .section: .title3
        case .body, .bodyEmphasis: .body
        case .caption, .captionEmphasis, .mono: .subheadline
        case .small, .smallEmphasis: .footnote
        }
    }

    var emphasized: Bool {
        switch self {
        case .pageTitle, .section, .bodyEmphasis, .captionEmphasis, .smallEmphasis: true
        case .body, .caption, .small, .mono: false
        }
    }
}

extension Font {
    public static func fjord(_ role: FjordTextRole) -> Font {
        let family = role == .mono ? FjordFonts.monoFamily : FjordFonts.family
        let font = Font.custom(family, size: role.size, relativeTo: role.style)
        return role.emphasized ? font.weight(.medium) : font
    }

    /// A size that doesn't grow with Dynamic Type, for the camera's round buttons. Never below 13.
    public static func fjordFixed(_ size: CGFloat, emphasized: Bool = false) -> Font {
        let font = Font.custom(FjordFonts.family, fixedSize: max(13, size))
        return emphasized ? font.weight(.medium) : font
    }
}

#if canImport(UIKit) && !os(watchOS)
    import UIKit

    extension UIFont {
        /// The same roles for UIKit (navigation bars, collection view cells).
        public static func fjord(_ role: FjordTextRole) -> UIFont {
            FjordFonts.register()
            let style: UIFont.TextStyle =
                switch role {
                case .pageTitle: .title1
                case .section: .title3
                case .body, .bodyEmphasis: .body
                case .caption, .captionEmphasis, .mono: .subheadline
                case .small, .smallEmphasis: .footnote
                }
            let weight: UIFont.Weight = role.emphasized ? .medium : .regular
            let descriptor = UIFontDescriptor(fontAttributes: [
                .family: role == .mono ? FjordFonts.monoFamily : FjordFonts.family,
                .traits: [UIFontDescriptor.TraitKey.weight: weight],
            ])
            return UIFontMetrics(forTextStyle: style).scaledFont(for: UIFont(descriptor: descriptor, size: role.size))
        }

        /// A size that doesn't grow with Dynamic Type, for marks on a picture. Never below 13.
        public static func fjordFixed(_ size: CGFloat, emphasized: Bool = false) -> UIFont {
            FjordFonts.register()
            let weight: UIFont.Weight = emphasized ? .medium : .regular
            let descriptor = UIFontDescriptor(fontAttributes: [
                .family: FjordFonts.family, .traits: [UIFontDescriptor.TraitKey.weight: weight],
            ])
            return UIFont(descriptor: descriptor, size: max(13, size))
        }
    }
#endif
