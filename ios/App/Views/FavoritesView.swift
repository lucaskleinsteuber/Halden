import HaldenKit
import SwiftUI

/// The favourites, newest first. Choosing some takes the heart off.
struct FavoritesView: View {
    @Environment(AppModel.self) private var app
    let openPhoto: (String) -> Void
    @State private var selection: Set<String>?

    var body: some View {
        LibraryGrid(
            assets: app.favorites, content: app.snapshot.favorites, version: app.libraryVersion, uploads: app.uploads,
            pipeline: app.pipeline,
            selection: selection, showFavorites: false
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
            if app.favorites.isEmpty {
                ContentUnavailableView(
                    "No favourites yet", systemImage: "heart",
                    description: Text("Tap the heart on a photo to find it here."))
            }
        }
        .navigationTitle("Favourites")
        .toolbar(selection == nil ? .automatic : .hidden, for: .tabBar)
        .toolbar {
            if !app.favorites.isEmpty || selection != nil {
                ToolbarItem(placement: .primaryAction) {
                    Button(selection == nil ? "Select" : "Done") { selection = selection == nil ? [] : nil }
                        .accessibilityIdentifier("select-favorites")
                }
            }
            if let selection {
                ToolbarItem(placement: .bottomBar) {
                    Button("Remove from Favourites") {
                        app.toggleFavorite(Array(selection))
                        self.selection = nil
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityIdentifier("unfavorite-chosen")
                }
            }
        }
    }
}
