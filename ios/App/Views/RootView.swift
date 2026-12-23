import HaldenKit
import HaldenUI
import LockedCameraCapture
import SwiftUI

/// Before pairing: connect to a server. After: camera, photos, settings, and search.
struct RootView: View {
    enum Screen: Hashable {
        case camera, photos, settings, search
    }

    @Environment(AppModel.self) private var model
    @Environment(FjordAppearanceStore.self) private var look
    @State private var screen = Screen.camera
    @State private var tabBar = TabBarState()

    /// Between the tab bar and the bottom safe area, and between it and what lies above.
    private static let barGap: CGFloat = 2

    var body: some View {
        Group {
            if model.connection == nil {
                OnboardingView()
            } else {
                TabView(selection: $screen) {
                    Tab(value: Screen.camera) { CameraView().toolbar(.hidden, for: .tabBar) }
                    Tab(value: Screen.photos) { page { PhotosView() } }
                    Tab(value: Screen.settings) { page { SettingsView() } }
                    Tab(value: Screen.search) { page { SearchView() } }
                }
                .environment(tabBar)
                // The camera brings its own, slimmer one.
                .overlay(alignment: .bottom) {
                    if screen != .camera && !tabBar.isHidden {
                        HaldenTabBar(selected: screen) { screen = $0 }
                            .padding(.bottom, Self.barGap)
                            .transition(.opacity)
                    }
                }
                .animation(FjordMotion.quick, value: tabBar.isHidden)
                .ignoresSafeArea(.keyboard, edges: .bottom)
            }
        }
        .onChange(of: model.cameraRequests) { screen = .camera }
        .onChange(of: model.photosRequests) { screen = .photos }
        .onChange(of: model.settingsRequests) { screen = .settings }
        .onChange(of: model.searchRequests) { screen = .search }
        // The camera control, or "Open Halden" in the lock-screen camera.
        .onReceive(NotificationCenter.default.publisher(for: .haldenOpenCamera)) { _ in model.showCamera() }
        .onReceive(NotificationCenter.default.publisher(for: .haldenCameraAction)) { note in
            let mode = note.userInfo?["mode"] as? String ?? "photo"
            let front = note.userInfo?["front"] as? Bool ?? false
            let delay = note.userInfo?["delay"] as? Int ?? 3
            model.openCameraForAction(mode: mode, front: front, delay: delay)
        }
        .onContinueUserActivity(NSUserActivityTypeLockedCameraCapture) { _ in model.showCamera() }
        .fjordRoot(look.appearance, dark: model.connection != nil && screen == .camera)
    }

    /// A tab without the system's bar, and with room for ours at the end of what scrolls.
    private func page(@ViewBuilder _ content: () -> some View) -> some View {
        content()
            .toolbar(.hidden, for: .tabBar)
            .background { TabBarRoom(height: tabBar.isHidden ? 0 : HaldenTabBar.height + 2 * Self.barGap) }
    }
}
