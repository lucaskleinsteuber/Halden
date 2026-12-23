import HaldenKit
import HaldenUI
import LocalAuthentication
import SwiftUI

/// The hidden photos. With "Lock Hidden" on (the standard), Face ID or the passcode opens them,
/// and they lock again when the app goes to the background.
struct HiddenView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var scenePhase
    let openPhoto: (String) -> Void
    @State private var unlocked = false
    @State private var photos: [LocalAsset] = []
    @State private var loaded = 0
    @State private var selection: Set<String>?
    @State private var failure: String?

    private var locked: Bool { app.settings.lockHidden && !unlocked }

    var body: some View {
        Group {
            if locked {
                ContentUnavailableView {
                    Label("Hidden is locked", fjordIcon: "lock.fill")
                } description: {
                    Text(failure ?? "Use Face ID or your passcode to see the hidden photos.")
                } actions: {
                    Button("View Album") { Task { await unlock() } }
                        .buttonStyle(.fjord(.primary))
                        .accessibilityIdentifier("unlock-hidden")
                }
            } else {
                LibraryGrid(
                    assets: photos, version: loaded, uploads: app.uploads, pipeline: app.pipeline,
                    selection: selection
                ) { id in
                    if var chosen = selection {
                        if chosen.contains(id) { chosen.remove(id) } else { chosen.insert(id) }
                        selection = chosen
                    } else {
                        openPhoto(id)
                    }
                }
                .ignoresSafeArea(edges: .bottom)
                .overlay {
                    if photos.isEmpty {
                        FjordEmpty(
                            "No hidden photos", icon: "eye.slash",
                            explanation: "Hidden photos stay out of the library, albums and the map.")
                    }
                }
            }
        }
        .fjordPage()
        .navigationTitle("Hidden")
        .tabBarHidden(selection != nil)
        .toolbar {
            if !locked {
                ToolbarItem(placement: .primaryAction) {
                    Button(selection == nil ? "Select" : "Done") { selection = selection == nil ? [] : nil }
                        .accessibilityIdentifier("select-hidden")
                }
                .sharedBackgroundVisibility(.hidden)
            }
            if let selection {
                ToolbarItem(placement: .bottomBar) {
                    Button("Unhide") {
                        app.unhide(Array(selection))
                        self.selection = nil
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityIdentifier("unhide")
                }
                .sharedBackgroundVisibility(.hidden)
            }
        }
        .task(id: "\(app.libraryVersion) \(locked)") {
            guard !locked else { return }
            photos = app.hiddenAssets()
            loaded += 1
        }
        .task {
            if locked { await unlock() }
        }
        .onChange(of: scenePhase) { _, phase in
            if phase == .background {
                unlocked = false
                selection = nil
            }
        }
    }

    private func unlock() async {
        // UI tests have no Face ID to offer.
        if ProcessInfo.processInfo.arguments.contains("-uitest-unlocked") {
            unlocked = true
            return
        }
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            // No passcode set on this iPhone: nothing to ask for.
            unlocked = true
            return
        }
        do {
            unlocked = try await context.evaluatePolicy(
                .deviceOwnerAuthentication, localizedReason: "See your hidden photos")
            failure = nil
        } catch {
            failure = "Not unlocked. Try again."
        }
    }
}
