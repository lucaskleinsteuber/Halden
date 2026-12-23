#if canImport(UIKit) && !os(watchOS)
    import SwiftUI
    import UIKit

    /// The look of what UIKit draws for SwiftUI: titles in navigation bars and segmented controls.
    @MainActor
    public enum FjordBars {
        /// Once at the start, and again when the accent changes (bars already on screen keep theirs).
        public static func apply(_ appearance: FjordAppearance) {
            let bar = UINavigationBar.appearance()
            bar.titleTextAttributes = [.font: UIFont.fjord(.bodyEmphasis), .foregroundColor: UIColor.fjord(.text)]
            bar.largeTitleTextAttributes = [.font: UIFont.fjord(.pageTitle), .foregroundColor: UIColor.fjord(.text)]

            let tabs = UITabBarItem.appearance()
            tabs.setTitleTextAttributes([.font: UIFont.fjord(.small)], for: .normal)

            let segments = UISegmentedControl.appearance()
            segments.selectedSegmentTintColor = appearance.accent.uiColor
            segments.backgroundColor = .fjord(.field)
            segments.setTitleTextAttributes(
                [.font: UIFont.fjord(.caption), .foregroundColor: UIColor.fjord(.textMuted)], for: .normal)
            segments.setTitleTextAttributes(
                [
                    .font: UIFont.fjord(.captionEmphasis),
                    .foregroundColor: FjordPalette.onAccent(for: appearance.accent).uiColor,
                ], for: .selected)
        }
    }
#endif
