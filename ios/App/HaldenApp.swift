import HaldenUI
import SwiftUI

@main
struct HaldenApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @Environment(\.scenePhase) private var phase
    @State private var look = FjordAppearanceStore()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(delegate.model)
                .environment(look)
                .fjordRoot(look.appearance)
                .onChange(of: look.appearance, initial: true) { _, now in FjordBars.apply(now) }
                .onChange(of: phase) { _, now in
                    switch now {
                    case .active: delegate.model.refresh()
                    case .background: delegate.model.enterBackground()
                    default: break
                    }
                }
        }
    }
}
