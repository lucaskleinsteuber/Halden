import HaldenKit
import SwiftUI

/// The albums: folders and the own albums with their cover and size, then the kinds of photos
/// (videos, selfies, …), Hidden and Recently Deleted, and the trips Halden found to keep as
/// albums. Inside a folder only its folders and albums show.
struct AlbumsView: View {
    @Environment(AppModel.self) private var app
    /// The folder shown; `nil` for the top.
    var folderId: String? = nil
    let go: (PhotosView.Route) -> Void
    @State private var naming: Naming?
    @State private var newName = ""
    @State private var moving: Moving?
    @State private var deletingFolder: LocalFolder?

    private let columns = [GridItem(.adaptive(minimum: 150), spacing: 14)]

    enum Naming: Identifiable {
        case album, folder
        case renameFolder(LocalFolder)
        var id: String {
            switch self {
            case .album: "album"
            case .folder: "folder"
            case .renameFolder(let folder): "rename-\(folder.id)"
            }
        }
        var title: String {
            switch self {
            case .album: "New album"
            case .folder: "New folder"
            case .renameFolder: "Rename folder"
            }
        }
    }

    /// An album or folder on its way into another folder.
    struct Moving: Identifiable {
        enum Item {
            case album(String)
            case folder(String)
        }
        let item: Item
        let name: String
        var id: String {
            switch item {
            case .album(let id), .folder(let id): id
            }
        }
    }

    private var contents: (folders: [LocalFolder], albums: [AlbumSummary]) { app.contents(ofFolder: folderId) }
    private var isTop: Bool { folderId == nil }

    var body: some View {
        ScrollView {
            LazyVGrid(columns: columns, alignment: .leading, spacing: 18) {
                if isTop {
                    // First, as in Apple Photos.
                    Button {
                        go(.favorites)
                    } label: {
                        AlbumCard(
                            title: "Favourites", count: app.favorites.count, cover: app.favorites.first,
                            placeholder: "heart")
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("favorites-album")
                }
                ForEach(contents.folders) { folder in
                    Button {
                        go(.folder(folder.id))
                    } label: {
                        FolderCard(folder: folder)
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button("Rename", systemImage: "pencil") {
                            newName = folder.name
                            naming = .renameFolder(folder)
                        }
                        Button("Move to folder…", systemImage: "folder") {
                            moving = Moving(item: .folder(folder.id), name: folder.name)
                        }
                        Button("Delete folder", systemImage: "trash", role: .destructive) { deletingFolder = folder }
                    }
                    .accessibilityIdentifier("folder-\(folder.name)")
                }
                ForEach(contents.albums) { summary in
                    Button {
                        go(.album(summary.id))
                    } label: {
                        AlbumCard(title: summary.album.name, count: summary.count, cover: summary.cover)
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button("Move to folder…", systemImage: "folder") {
                            moving = Moving(item: .album(summary.id), name: summary.album.name)
                        }
                    }
                    .accessibilityIdentifier("album-\(summary.album.name)")
                }
            }
            .padding(.horizontal)
            if contents.folders.isEmpty && contents.albums.isEmpty {
                Text(
                    isTop
                        ? "No albums yet. Make one with +, or choose photos and add them to one."
                        : "Nothing in this folder yet. Move albums here, or make one with +."
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
                .padding()
                .accessibilityIdentifier("no-albums")
            }
            if isTop {
                PeopleSection(go: go)
                MediaKindsSection(go: go)
                UtilitiesSection(go: go)
                if !app.trips.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Trips").font(.title3.bold())
                        Text("Found in your photos: days far from home. Keep one to make it an album.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                        ForEach(app.trips) { trip in
                            TripRow(trip: trip)
                        }
                    }
                    .padding()
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("New album", systemImage: "rectangle.stack.badge.plus") {
                        newName = ""
                        naming = .album
                    }
                    .accessibilityIdentifier("new-album")
                    Button("New folder", systemImage: "folder.badge.plus") {
                        newName = ""
                        naming = .folder
                    }
                    .accessibilityIdentifier("new-folder")
                } label: {
                    Image(systemName: "plus")
                }
                .accessibilityLabel("New")
                .accessibilityIdentifier("new-menu")
            }
        }
        .task(id: app.libraryVersion) { if isTop { app.findTrips() } }
        .task { if isTop { await app.loadPeople() } }
        .task { if isTop { await app.loadDuplicateSummary() } }
        .alert(naming?.title ?? "", isPresented: .constant(naming != nil), presenting: naming) { what in
            TextField("Name", text: $newName).accessibilityIdentifier("album-name")
            Button(confirmTitle(what)) {
                let name = newName.trimmingCharacters(in: .whitespaces)
                naming = nil
                guard !name.isEmpty else { return }
                switch what {
                case .album:
                    if let id = app.createAlbum(named: name), let folderId { app.moveAlbum(id, toFolder: folderId) }
                case .folder: app.createFolder(named: name, in: folderId)
                case .renameFolder(let folder): app.renameFolder(folder.id, to: name)
                }
            }
            .accessibilityIdentifier("make-album")
            Button("Cancel", role: .cancel) { naming = nil }
        }
        .confirmationDialog(
            "Delete \(deletingFolder?.name ?? "folder")?", isPresented: .constant(deletingFolder != nil),
            titleVisibility: .visible, presenting: deletingFolder
        ) { folder in
            Button("Delete folder", role: .destructive) {
                app.deleteFolder(folder.id)
                deletingFolder = nil
            }
            Button("Cancel", role: .cancel) { deletingFolder = nil }
        } message: { _ in
            Text("The albums and folders in it move up one level.")
        }
        .sheet(item: $moving) { moving in FolderPicker(moving: moving) }
    }

    private func confirmTitle(_ what: Naming) -> String {
        if case .renameFolder = what { return "Rename" }
        return "Make"
    }
}

/// A folder: an icon, its name and what is in it.
struct FolderCard: View {
    @Environment(AppModel.self) private var app
    let folder: LocalFolder

    var body: some View {
        let inside = app.contents(ofFolder: folder.id)
        VStack(alignment: .leading, spacing: 4) {
            Color.secondary.opacity(0.15)
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    Image(systemName: "folder.fill")
                        .font(.system(size: 44))
                        .foregroundStyle(.tint)
                }
                .clipShape(.rect(cornerRadius: 10))
            Text(folder.name).font(.subheadline.weight(.medium)).lineLimit(1)
            Text(Self.describe(folders: inside.folders.count, albums: inside.albums.count))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }

    static func describe(folders: Int, albums: Int) -> String {
        var parts: [String] = []
        if folders > 0 { parts.append(folders == 1 ? "1 folder" : "\(folders) folders") }
        if albums > 0 || folders == 0 { parts.append(albums == 1 ? "1 album" : "\(albums) albums") }
        return parts.joined(separator: ", ")
    }
}

/// "Media Types": every kind of photo that has at least one.
struct MediaKindsSection: View {
    @Environment(AppModel.self) private var app
    let go: (PhotosView.Route) -> Void
    @State private var counts: [(MediaKind, Int)] = []

    var body: some View {
        if !counts.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                Text("Media Types").font(.title3.bold()).padding(.bottom, 8)
                ForEach(counts, id: \.0) { kind, count in
                    Button {
                        go(.mediaKind(kind))
                    } label: {
                        UtilityRow(title: kind.title, symbol: kind.symbol, count: count)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("kind-\(kind.rawValue)")
                }
            }
            .padding()
            .task(id: app.libraryVersion) { await count() }
        } else {
            Color.clear.frame(height: 0).task(id: app.libraryVersion) { await count() }
        }
    }

    /// Every kind looks at every photo: not on the main thread.
    private func count() async {
        let library = app.library
        let found = await Task.detached(priority: .userInitiated) {
            MediaKind.groups(in: library).map { ($0.kind, $0.assets.count) }
        }.value
        if !Task.isCancelled { counts = found }
    }
}

/// Hidden and Recently Deleted.
struct UtilitiesSection: View {
    @Environment(AppModel.self) private var app
    let go: (PhotosView.Route) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Utilities").font(.title3.bold()).padding(.bottom, 8)
            Button {
                go(.hidden)
            } label: {
                UtilityRow(
                    title: "Hidden", symbol: "eye.slash", count: nil,
                    trailing: app.settings.lockHidden ? "lock.fill" : nil)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("hidden-album")
            // Only when the server found some.
            if let summary = app.duplicateSummary, summary.enabled {
                if summary.duplicateGroups > 0 {
                    Button {
                        go(.duplicates)
                    } label: {
                        UtilityRow(
                            title: "Duplicates", symbol: "square.on.square", count: summary.duplicatePhotos)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("duplicates-album")
                }
                if summary.similarGroups > 0 {
                    Button {
                        go(.similar)
                    } label: {
                        UtilityRow(
                            title: "Similar Photos", symbol: "square.stack.3d.down.right",
                            count: summary.similarPhotos)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("similar-album")
                }
            }
            Button {
                go(.trash)
            } label: {
                UtilityRow(title: "Recently Deleted", symbol: "trash", count: nil)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("recently-deleted")
        }
        .padding()
    }
}

/// One row of "Media Types" or "Utilities".
struct UtilityRow: View {
    let title: String
    let symbol: String
    let count: Int?
    var trailing: String? = nil

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .frame(width: 28)
                .foregroundStyle(.tint)
            Text(title)
            Spacer()
            if let count {
                Text("\(count)").foregroundStyle(.secondary)
            }
            if let trailing {
                Image(systemName: trailing).font(.caption).foregroundStyle(.secondary)
            }
            Image(systemName: "chevron.right").font(.caption).foregroundStyle(.tertiary)
        }
        .padding(.vertical, 10)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

/// Chooses the folder an album or folder goes into.
struct FolderPicker: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let moving: AlbumsView.Moving

    /// Folders it may go into: not itself and not one inside it.
    private var targets: [LocalFolder] {
        guard case .folder(let id) = moving.item else { return app.folders }
        return app.folders.filter { !HaldenDatabase.isInside($0.id, id, in: app.folders) }
    }

    var body: some View {
        NavigationStack {
            List {
                Button("Top level", systemImage: "rectangle.stack") { move(to: nil) }
                    .accessibilityIdentifier("move-top")
                ForEach(targets) { folder in
                    Button {
                        move(to: folder.id)
                    } label: {
                        Label(
                            HaldenDatabase.path(of: folder, in: app.folders).map(\.name).joined(separator: " › "),
                            systemImage: "folder")
                    }
                    .accessibilityIdentifier("move-to-\(folder.name)")
                }
            }
            .navigationTitle("Move \(moving.name)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
    }

    private func move(to folder: String?) {
        switch moving.item {
        case .album(let id): app.moveAlbum(id, toFolder: folder)
        case .folder(let id): app.moveFolder(id, into: folder)
        }
        dismiss()
    }
}

/// Every photo of one kind (videos, selfies, …).
struct MediaKindView: View {
    @Environment(AppModel.self) private var app
    let kind: MediaKind
    let openPhoto: (String, [String]) -> Void
    @State private var photos: [LocalAsset] = []
    @State private var loaded = 0

    var body: some View {
        LibraryGrid(assets: photos, version: loaded, uploads: app.uploads, pipeline: app.pipeline) { id in
            openPhoto(id, photos.map(\.id))
        }
        .ignoresSafeArea(edges: .bottom)
        .overlay {
            if photos.isEmpty {
                ContentUnavailableView(kind.title, systemImage: kind.symbol, description: Text("Nothing here yet."))
            }
        }
        .navigationTitle(kind.title)
        .task(id: app.libraryVersion) {
            let (library, kind) = (app.library, kind)
            // At once the first time, so the screen never opens empty; later changes are
            // looked through away from the main thread.
            let found =
                loaded == 0
                ? library.filter(kind.matches)
                : await Task.detached(priority: .userInitiated) { library.filter(kind.matches) }.value
            guard !Task.isCancelled else { return }
            photos = found
            loaded += 1
        }
    }
}

/// An album's cover, name and size.
struct AlbumCard: View {
    @Environment(AppModel.self) private var app
    let title: String
    let count: Int
    let cover: LocalAsset?
    /// Shown while there is no cover.
    var placeholder = "photo.on.rectangle"
    @State private var picture: CGImage?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Color.secondary.opacity(0.15)
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    if let picture {
                        Image(decorative: picture, scale: 1).resizable().scaledToFill()
                    } else {
                        Image(systemName: placeholder).foregroundStyle(.secondary)
                    }
                }
                .clipShape(.rect(cornerRadius: 10))
            Text(title).font(.subheadline.weight(.medium)).lineLimit(1)
            Text("\(count)").font(.caption).foregroundStyle(.secondary)
        }
        .task(id: cover.map { "\($0.id) \($0.thumbnailSha256 ?? "")" }) {
            guard let cover else {
                picture = nil
                return
            }
            picture = await app.pipeline.image(for: cover, pixels: 400)?.cgImage
        }
        .accessibilityElement(children: .combine)
    }
}

/// A trip found in the photos, to keep as an album.
struct TripRow: View {
    @Environment(AppModel.self) private var app
    let trip: TripSuggestion

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(trip.title).font(.subheadline.weight(.medium))
                Text("\(trip.trip.assetIds.count) photos · \(trip.trip.days) days")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Keep") { app.keep(trip) }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("keep-trip")
        }
        .accessibilityElement(children: .contain)
    }
}

/// One album: its photos like the library, renaming, deleting, and choosing photos to take out
/// or to put on the cover.
struct AlbumView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let id: String
    let openPhoto: (String, [LocalAsset]) -> Void
    @State private var photos: [LocalAsset] = []
    /// Goes up whenever `photos` is loaded: the grid redraws only then.
    @State private var loaded = 0
    @State private var selection: Set<String>?
    @State private var renaming = false
    @State private var newName = ""
    @State private var confirmDelete = false
    @State private var linking = false

    private var album: LocalAlbum? { app.albums.first { $0.id == id }?.album }

    var body: some View {
        LibraryGrid(
            assets: photos, version: loaded, uploads: app.uploads, pipeline: app.pipeline,
            selection: selection
        ) { asset in
            if var chosen = selection {
                if chosen.contains(asset) { chosen.remove(asset) } else { chosen.insert(asset) }
                selection = chosen
            } else {
                openPhoto(asset, photos)
            }
        }
        .ignoresSafeArea(edges: .bottom)
        .overlay {
            if photos.isEmpty {
                ContentUnavailableView(
                    "No photos in it", systemImage: "photo",
                    description: Text("Choose photos in the library and add them to this album."))
            }
        }
        .navigationTitle(album?.name ?? "Album")
        .toolbar(selection == nil ? .automatic : .hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(selection == nil ? "Select" : "Done") { selection = selection == nil ? [] : nil }
                    .accessibilityIdentifier("select-in-album")
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("Rename", systemImage: "pencil") {
                        newName = album?.name ?? ""
                        renaming = true
                    }
                    .accessibilityIdentifier("rename-album")
                    Button("Share a link…", systemImage: "link") { linking = true }
                        .accessibilityIdentifier("share-album")
                    Button("Delete album", systemImage: "trash", role: .destructive) { confirmDelete = true }
                        .accessibilityIdentifier("delete-album")
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityLabel("Album")
                .accessibilityIdentifier("album-menu")
            }
            if let selection {
                ToolbarItem(placement: .bottomBar) {
                    Button("Make cover") {
                        if let first = selection.first { app.setCover(of: id, to: first) }
                        self.selection = nil
                    }
                    .disabled(selection.count != 1)
                }
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button("Take out", role: .destructive) {
                        app.removeFromAlbum(id, Array(selection))
                        self.selection = nil
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityIdentifier("take-out")
                }
            }
        }
        .alert("Rename album", isPresented: $renaming) {
            TextField("Name", text: $newName)
            Button("Rename") {
                let name = newName.trimmingCharacters(in: .whitespaces)
                if !name.isEmpty { app.renameAlbum(id, to: name) }
            }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog("Delete this album?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete album", role: .destructive) {
                app.deleteAlbum(id)
                dismiss()
            }
            .accessibilityIdentifier("confirm-delete-album")
        } message: {
            Text("The photos stay in your library.")
        }
        .sheet(isPresented: $linking) { NewLinkView(assetIds: [], albumId: id, title: album?.name) }
        .task(id: "\(app.libraryVersion) \(app.albums.first { $0.id == id }.map { "\($0.count)" } ?? "")") {
            photos = app.photos(inAlbum: id)
            loaded += 1
        }
    }
}

/// Chooses the album chosen photos go into, or makes a new one for them.
struct AlbumPicker: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let assetIds: [String]
    @State private var newName = ""

    var body: some View {
        NavigationStack {
            List {
                // A new album right here (no extra question on top of this sheet).
                Section {
                    HStack {
                        TextField("New album", text: $newName)
                            .submitLabel(.done)
                            .onSubmit(makeAlbum)
                            .accessibilityIdentifier("new-album-name")
                        Button("Make", action: makeAlbum)
                            .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
                            .accessibilityIdentifier("make-album")
                    }
                }
                ForEach(app.albums) { summary in
                    Button {
                        app.addToAlbum(summary.id, assetIds)
                        dismiss()
                    } label: {
                        LabeledContent(summary.album.name, value: "\(summary.count)")
                    }
                    .accessibilityIdentifier("pick-\(summary.album.name)")
                }
            }
            .navigationTitle("Add \(assetIds.count) to album")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
    }

    private func makeAlbum() {
        let name = newName.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        app.createAlbum(named: name, with: assetIds)
        dismiss()
    }
}
