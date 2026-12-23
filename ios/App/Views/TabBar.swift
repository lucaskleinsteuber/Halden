import HaldenUI
import SwiftUI
import UIKit

/// Which screens want the tab bar out of the way: a photo full screen, or while choosing photos.
@MainActor @Observable
final class TabBarState {
    private var hiding: Set<UUID> = []
    var isHidden: Bool { !hiding.isEmpty }

    func set(_ hidden: Bool, by screen: UUID) {
        if hidden { hiding.insert(screen) } else { hiding.remove(screen) }
    }
}

/// Halden's tab bar: Camera, Photos and Settings in a flat capsule, Search on its own beside it.
/// In the camera it is lower and has no names (`compact`).
struct HaldenTabBar: View {
    static let height: CGFloat = 56
    static let compactHeight: CGFloat = 44

    let selected: RootView.Screen
    var compact = false
    let open: (RootView.Screen) -> Void

    var body: some View {
        HStack(spacing: 10) {
            HStack(spacing: 0) {
                item(.camera, "Camera", icon: "camera")
                item(.photos, "Photos", icon: "photo")
                item(.settings, "Settings", icon: "gear")
            }
            .padding(.horizontal, 6)
            .background(surface, in: .capsule)
            .overlay { if !compact { Capsule().strokeBorder(.fjord(.line), lineWidth: 1) } }
            item(.search, "Search", icon: "search")
                .background(surface, in: .circle)
                .overlay { if !compact { Circle().strokeBorder(.fjord(.line), lineWidth: 1) } }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera-tab-bar")
    }

    private var surface: FjordStyle { compact ? .fjord(.window) : .fjord(.field) }
    private var height: CGFloat { compact ? Self.compactHeight : Self.height }

    private func item(_ screen: RootView.Screen, _ title: String, icon: String) -> some View {
        let chosen = screen == selected
        let alone = screen == .search
        return Button {
            open(screen)
        } label: {
            VStack(spacing: 2) {
                FjordIcon(icon, size: 22)
                // A fixed size, as in every tab bar; VoiceOver and the big preview read the name.
                if !compact && !alone { Text(title).font(.fjordFixed(13, emphasized: chosen)) }
            }
            .foregroundStyle(chosen ? .fjord(.accentText) : .fjord(.textMuted))
            .frame(width: alone ? height : compact ? 64 : 80, height: height)
        }
        .buttonStyle(.fjordPlain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier("camera-tab-\(title.lowercased())")
        .accessibilityShowsLargeContentViewer { Label(title, fjordIcon: icon) }
    }
}

extension View {
    /// Takes the tab bar away while this screen is shown (and `hidden` holds).
    func tabBarHidden(_ hidden: Bool = true) -> some View { modifier(HidesTabBar(hidden: hidden)) }
}

private struct HidesTabBar: ViewModifier {
    let hidden: Bool
    @Environment(TabBarState.self) private var bar: TabBarState?
    @State private var id = UUID()

    func body(content: Content) -> some View {
        content
            .onAppear { bar?.set(hidden, by: id) }
            .onChange(of: hidden) { _, now in bar?.set(now, by: id) }
            .onDisappear { bar?.set(false, by: id) }
    }
}

/// Tells the navigation stack beside it how much room the tab bar takes at the bottom. A SwiftUI
/// inset around a navigation stack doesn't reach the pages in it; the controller's own does, on
/// every page and not in sheets.
struct TabBarRoom: UIViewControllerRepresentable {
    let height: CGFloat

    func makeUIViewController(context: Context) -> Controller { Controller() }

    func updateUIViewController(_ controller: Controller, context: Context) {
        controller.height = height
        controller.apply()
    }

    final class Controller: UIViewController {
        var height: CGFloat = 0

        override func loadView() {
            view = UIView()
            view.isUserInteractionEnabled = false
        }

        override func viewDidLayoutSubviews() {
            super.viewDidLayoutSubviews()
            apply()
        }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            apply()
        }

        func apply() {
            var above = parent
            while let controller = above {
                if let stack = controller.children.compactMap({ $0 as? UINavigationController }).first {
                    if stack.additionalSafeAreaInsets.bottom != height {
                        stack.additionalSafeAreaInsets.bottom = height
                    }
                    return
                }
                above = controller is UITabBarController ? nil : controller.parent
            }
        }
    }
}
