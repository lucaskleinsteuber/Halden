#if canImport(UIKit) && !os(watchOS)
    import SwiftUI
    import UIKit

    /// The look of what UIKit draws for SwiftUI: titles in navigation bars and segmented controls.
    @MainActor
    public enum FjordBars {
        /// Once at the start, and again when the accent changes (bars already on screen keep theirs).
        public static func apply(_ appearance: FjordAppearance) {
            let bar = UINavigationBar.appearance()
            // Through the appearance objects: pages with a background of their own only look there.
            let look = UINavigationBarAppearance()
            look.configureWithOpaqueBackground()
            look.backgroundColor = .fjord(.window)
            look.shadowColor = .clear
            look.titleTextAttributes = [.font: UIFont.fjord(.bodyEmphasis), .foregroundColor: UIColor.fjord(.text)]
            look.largeTitleTextAttributes = [.font: UIFont.fjord(.pageTitle), .foregroundColor: UIColor.fjord(.text)]
            bar.standardAppearance = look
            bar.scrollEdgeAppearance = look
            bar.compactAppearance = look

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

    #if os(iOS)
        /// Halden's own back button: the system's always sits on a circle of glass. Swiping back
        /// from the edge, which goes with the system's button, is switched on again.
        struct FjordBackButton: ViewModifier {
            @Environment(\.dismiss) private var dismiss
            @State private var isPushed = false

            func body(content: Content) -> some View {
                content
                    .background { FjordStackReader(isPushed: $isPushed).accessibilityHidden(true) }
                    .navigationBarBackButtonHidden(isPushed)
                    .toolbar {
                        if #available(iOS 26.0, *) {
                            if isPushed {
                                ToolbarItem(placement: .topBarLeading) { button }.sharedBackgroundVisibility(.hidden)
                            }
                        } else if isPushed {
                            ToolbarItem(placement: .topBarLeading) { button }
                        }
                    }
            }

            private var button: some View {
                Button {
                    dismiss()
                } label: {
                    FjordIcon("chevron.left", size: 24)
                        .foregroundStyle(.fjord(.text))
                        .frame(width: 44, height: 44)
                        .contentShape(.rect)
                }
                .accessibilityLabel("Back")
                .accessibilityIdentifier("BackButton")
            }
        }

        /// Finds out whether the page around it was opened from another one.
        private struct FjordStackReader: UIViewControllerRepresentable {
            @Binding var isPushed: Bool

            func makeUIViewController(context: Context) -> Controller { Controller() }

            func updateUIViewController(_ controller: Controller, context: Context) {
                controller.found = { if isPushed != $0 { isPushed = $0 } }
                controller.useOurTitleFont()
            }

            final class Controller: UIViewController {
                var found: (Bool) -> Void = { _ in }

                override func loadView() {
                    view = UIView()
                    view.isUserInteractionEnabled = false
                }

                private var stack: (UINavigationController, page: UIViewController)? {
                    var page: UIViewController = self
                    while let parent = page.parent {
                        if let stack = parent as? UINavigationController { return (stack, page) }
                        page = parent
                    }
                    return nil
                }

                override func viewWillAppear(_ animated: Bool) {
                    super.viewWillAppear(animated)
                    if let (stack, page) = stack { found(stack.viewControllers.first !== page) }
                    useOurTitleFont()
                }

                override func viewDidLayoutSubviews() {
                    super.viewDidLayoutSubviews()
                    useOurTitleFont()
                }

                /// SwiftUI gives every page with a background for its bar a look of its own, with
                /// the system's font.
                func useOurTitleFont() {
                    guard let item = stack?.page.navigationItem else { return }
                    let font = UIFont.fjord(.bodyEmphasis)
                    func ours(_ look: UINavigationBarAppearance?) -> UINavigationBarAppearance? {
                        guard let look, look.titleTextAttributes[.font] as? UIFont != font else { return nil }
                        let copy = UINavigationBarAppearance(barAppearance: look)
                        copy.titleTextAttributes = [.font: font, .foregroundColor: UIColor.fjord(.text)]
                        return copy
                    }
                    let base = item.standardAppearance ?? stack?.0.navigationBar.standardAppearance
                    if let look = ours(base) { item.standardAppearance = look }
                    if let look = ours(item.scrollEdgeAppearance ?? base) { item.scrollEdgeAppearance = look }
                    if let look = ours(item.compactAppearance ?? base) { item.compactAppearance = look }
                }

                override func viewDidAppear(_ animated: Bool) {
                    super.viewDidAppear(animated)
                    guard let (stack, _) = stack, let swipe = stack.interactivePopGestureRecognizer else { return }
                    swipe.delegate = SwipeBack.shared
                    swipe.isEnabled = true
                }
            }
        }

        /// Lets the edge swipe begin whenever there is a page to go back to.
        private final class SwipeBack: NSObject, UIGestureRecognizerDelegate {
            static let shared = SwipeBack()

            func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
                var responder: UIResponder? = gesture.view
                while let next = responder {
                    if let stack = next as? UINavigationController {
                        return stack.viewControllers.count > 1 && stack.transitionCoordinator == nil
                    }
                    responder = next.next
                }
                return false
            }

            /// Before the pages' own scrolling (the photo viewer swipes sideways too).
            func gestureRecognizer(
                _ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
            ) -> Bool { other is UIPanGestureRecognizer }
        }
    #endif
#endif
