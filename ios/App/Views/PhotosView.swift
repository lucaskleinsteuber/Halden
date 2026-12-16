import HaldenKit
import SwiftUI

/// Every photo, newest first, with a check mark once it is safely on the server.
struct PhotosView: View {
    enum Route: Hashable {
        case photo(String)
        case withoutPlace
        case uploads
        case trash
        case album(String)
        case photoInAlbum(String, album: String)
        case mapGroup([String])
        case photoInGroup(String, group: [String])
        case folder(String)
        case mediaKind(MediaKind)
        case hidden
        case photoInHidden(String)
        case favorites
        case photoInFavorites(String)
        case people
        case person(String)
        case duplicates
        case similar
    }

    /// What the Photos tab shows.
    enum Section: String, CaseIterable {
        case library = "Library"
        case albums = "Albums"
        case map = "Map"
    }

    @Environment(AppModel.self) private var app
    @State private var path: [Route] = []
    /// While choosing photos: the chosen ones.
    @State private var selection: Set<String>?
    @State private var confirmDelete = false
    @State private var note: String?
    @State private var section = Section.library
    @State private var addingToAlbum: ChosenPhotos?
    @State private var linking: ChosenPhotos?

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                switch section {
                case .library: library
                case .albums: AlbumsView { route in path.append(route) }
                case .map:
                    MapLibraryView { ids in
                        path.append(ids.count == 1 ? .photoInGroup(ids[0], group: ids) : .mapGroup(ids))
                    } withoutPlace: {
                        path.append(.withoutPlace)
                    }
                }
            }
            .navigationTitle(section.rawValue)
            .navigationBarTitleDisplayMode(.inline)
            // Library, Albums, Map: floating above the tab bar, as in Apple's Photos (in the
            // title bar it had no room beside "Select" on a small iPhone).
            .safeAreaInset(edge: .bottom) {
                if selection == nil {
                    Picker("Show", selection: $section) {
                        ForEach(Section.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                    .padding(4)
                    .glassEffect(.regular, in: .capsule)
                    .padding(.bottom, 6)
                    .accessibilityIdentifier("photos-section")
                }
            }
            .sheet(item: $addingToAlbum, onDismiss: { selection = nil }) { chosen in
                AlbumPicker(assetIds: chosen.ids)
            }
            .sheet(item: $linking, onDismiss: { selection = nil }) { chosen in
                NewLinkView(assetIds: chosen.ids)
            }
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .photo(let id): PhotoView(start: id, assets: app.gridLibrary)
                case .withoutPlace: WithoutPlaceView()
                case .uploads: UploadsView()
                case .trash: TrashView()
                case .album(let id):
                    AlbumView(id: id) { photo, _ in path.append(.photoInAlbum(photo, album: id)) }
                case .photoInAlbum(let photo, let album):
                    PhotoView(start: photo, assets: app.photos(inAlbum: album))
                case .mapGroup(let ids):
                    MapGroupView(ids: ids) { photo in path.append(.photoInGroup(photo, group: ids)) }
                case .photoInGroup(let photo, let ids):
                    let wanted = Set(ids)
                    PhotoView(start: photo, assets: app.library.filter { wanted.contains($0.id) })
                case .folder(let id):
                    AlbumsView(folderId: id) { route in path.append(route) }
                        .navigationTitle(app.folders.first { $0.id == id }?.name ?? "Folder")
                case .mediaKind(let kind):
                    MediaKindView(kind: kind) { photo, ids in path.append(.photoInGroup(photo, group: ids)) }
                case .hidden:
                    HiddenView { photo in path.append(.photoInHidden(photo)) }
                case .photoInHidden(let photo):
                    PhotoView(start: photo, assets: app.hiddenAssets())
                case .favorites:
                    FavoritesView { photo in path.append(.photoInFavorites(photo)) }
                case .photoInFavorites(let photo):
                    PhotoView(start: photo, assets: app.favorites)
                case .people:
                    PeopleView { route in path.append(route) }
                case .person(let id):
                    PersonView(id: id) { photo, ids in path.append(.photoInGroup(photo, group: ids)) }
                case .duplicates: DuplicatesView()
                case .similar: SimilarView()
                }
            }
        }
    }

    private var library: some View {
        LibraryGrid(
            assets: app.gridLibrary, version: app.libraryVersion, uploads: app.uploads, pipeline: app.pipeline,
            selection: selection, burstCounts: app.burstCounts, showFavorites: app.settings.showFavoritesInGrid
        ) { id in
            if var chosen = selection {
                if chosen.contains(id) { chosen.remove(id) } else { chosen.insert(id) }
                selection = chosen
            } else {
                path.append(.photo(id))
            }
        }
        .ignoresSafeArea(edges: .bottom)
        .overlay {
            if app.library.isEmpty {
                ContentUnavailableView(
                    "No photos yet", systemImage: "photo",
                    description: Text("Photos you take with Halden show up here.")
                )
                .accessibilityIdentifier("empty-library")
            }
        }
        .refreshable { app.refresh() }
        .toolbar(selection == nil ? .automatic : .hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(selection == nil ? "Select" : "Done") {
                    selection = selection == nil ? [] : nil
                }
                .accessibilityIdentifier("select")
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("Without place", systemImage: "mappin.slash") { path.append(.withoutPlace) }
                        .accessibilityIdentifier("without-place")
                    Button("Trash", systemImage: "trash") { path.append(.trash) }
                        .accessibilityIdentifier("trash")
                    Button("Uploads", systemImage: "arrow.up.circle") { path.append(.uploads) }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityLabel("More")
                .accessibilityIdentifier("photos-menu")
            }
            if let selection {
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        let removed = app.removeFromPhone(Array(selection))
                        note =
                            removed == selection.count
                            ? "Removed from this iPhone; still on the server."
                            : "\(removed) of \(selection.count) removed. The others aren't safely on the server yet."
                        self.selection = []
                    } label: {
                        Image(systemName: "iphone.slash")
                    }
                    .disabled(app.removableFromPhone(Array(selection)) == 0)
                    .accessibilityLabel("Remove from this iPhone")
                    .accessibilityIdentifier("remove-chosen")
                }
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    // Like Apple Photos: all become favourites unless all already are.
                    let allFavorites =
                        !selection.isEmpty && selection.allSatisfy { app.asset($0)?.favoriteAt != nil }
                    Button {
                        app.toggleFavorite(Array(selection))
                        self.selection = nil
                    } label: {
                        Image(systemName: allFavorites ? "heart.slash" : "heart")
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityLabel(allFavorites ? "Unfavorite \(selection.count)" : "Favorite \(selection.count)")
                    .accessibilityIdentifier("favorite-chosen")
                }
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        addingToAlbum = ChosenPhotos(ids: Array(selection))
                    } label: {
                        Image(systemName: "rectangle.stack.badge.plus")
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityLabel("Add \(selection.count) to album")
                    .accessibilityIdentifier("add-to-album")
                }
            }
            // A second block: a toolbar builder takes at most ten items before Xcode 27.
            if let selection {
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        linking = ChosenPhotos(ids: Array(selection))
                    } label: {
                        Image(systemName: "link")
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityLabel("Share a link to \(selection.count)")
                    .accessibilityIdentifier("link-chosen")
                }
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        app.hide(Array(selection))
                        self.selection = nil
                    } label: {
                        Image(systemName: "eye.slash")
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityLabel("Hide \(selection.count)")
                    .accessibilityIdentifier("hide-chosen")
                }
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button(role: .destructive) {
                        confirmDelete = true
                    } label: {
                        Image(systemName: "trash")
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityLabel("Delete \(selection.count) everywhere")
                    .accessibilityIdentifier("delete-chosen")
                }
            }
        }
        .confirmationDialog(
            "Delete \(selection?.count ?? 0) everywhere?", isPresented: $confirmDelete, titleVisibility: .visible
        ) {
            Button("Delete everywhere", role: .destructive) {
                app.moveToTrash(Array(selection ?? []))
                selection = nil
            }
            .accessibilityIdentifier("confirm-delete")
        } message: {
            Text(
                "They go to the trash on the server and on all devices, and can be restored for \(app.trashDays) days."
            )
        }
        .alert("Done", isPresented: .constant(note != nil)) {
            Button("OK") { note = nil }
        } message: {
            Text(note ?? "")
        }
    }
}

/// Photos chosen for something that opens a sheet.
struct ChosenPhotos: Identifiable {
    let ids: [String]
    var id: String { ids.joined(separator: ",") }
}
