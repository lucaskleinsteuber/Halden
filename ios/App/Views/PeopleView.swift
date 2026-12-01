import HaldenKit
import SwiftUI

/// "People" in the album list: the faces the server found, grouped by who they are.
struct PeopleSection: View {
    @Environment(AppModel.self) private var app
    let go: (PhotosView.Route) -> Void

    var body: some View {
        if !app.people.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("People").font(.title3.bold())
                    Spacer()
                    Button("See all") { go(.people) }
                        .font(.subheadline)
                        .accessibilityIdentifier("all-people")
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 14) {
                        ForEach(app.people.prefix(12)) { person in
                            Button {
                                go(.person(person.id))
                            } label: {
                                PersonBadge(person: person, size: 76)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("person-\(person.title)")
                        }
                    }
                }
            }
            .padding()
        }
    }
}

/// A person's face in a circle, with the name below.
struct PersonBadge: View {
    @Environment(AppModel.self) private var app
    let person: Person
    let size: CGFloat
    @State private var face: CGImage?

    var body: some View {
        VStack(spacing: 4) {
            Circle()
                .fill(Color.secondary.opacity(0.15))
                .frame(width: size, height: size)
                .overlay {
                    if let face {
                        Image(decorative: face, scale: 1).resizable().scaledToFill()
                            .frame(width: size, height: size).clipShape(.circle)
                    } else {
                        Image(systemName: "person.fill").foregroundStyle(.secondary)
                    }
                }
            Text(person.title)
                .font(.caption)
                .foregroundStyle(person.name == nil ? .secondary : .primary)
                .lineLimit(1)
                .frame(width: size + 10)
        }
        .task(id: person.cover?.id) { face = await app.faceImage(person.cover) }
        .accessibilityElement(children: .combine)
    }
}

/// Everyone, in a grid.
struct PeopleView: View {
    @Environment(AppModel.self) private var app
    let go: (PhotosView.Route) -> Void
    private let columns = [GridItem(.adaptive(minimum: 96), spacing: 16)]

    var body: some View {
        ScrollView {
            LazyVGrid(columns: columns, spacing: 18) {
                ForEach(app.people) { person in
                    Button {
                        go(.person(person.id))
                    } label: {
                        VStack(spacing: 2) {
                            PersonBadge(person: person, size: 88)
                            Text("\(person.photoCount)").font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding()
        }
        .overlay {
            if app.people.isEmpty {
                ContentUnavailableView(
                    "No people yet", systemImage: "person.2",
                    description: Text("The server finds faces in your photos and groups them by person."))
            }
        }
        .navigationTitle("People")
        .refreshable { await app.loadPeople() }
        .task { await app.loadPeople() }
    }
}

/// One person: their photos; naming, merging with someone else, hiding, "this is not them".
struct PersonView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let id: String
    let openPhoto: (String, [String]) -> Void
    @State private var photos: [LocalAsset] = []
    @State private var loaded = 0
    @State private var selection: Set<String>?
    @State private var naming = false
    @State private var newName = ""
    @State private var merging = false

    private var person: Person? { app.people.first { $0.id == id } }

    var body: some View {
        LibraryGrid(
            assets: photos, version: loaded, uploads: app.uploads, pipeline: app.pipeline, selection: selection
        ) { asset in
            if var chosen = selection {
                if chosen.contains(asset) { chosen.remove(asset) } else { chosen.insert(asset) }
                selection = chosen
            } else {
                openPhoto(asset, photos.map(\.id))
            }
        }
        .ignoresSafeArea(edges: .bottom)
        .navigationTitle(person?.title ?? "Person")
        .toolbar(selection == nil ? .automatic : .hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(selection == nil ? "Select" : "Done") { selection = selection == nil ? [] : nil }
                    .accessibilityIdentifier("select-in-person")
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button(person?.name == nil ? "Add name" : "Rename", systemImage: "pencil") {
                        newName = person?.name ?? ""
                        naming = true
                    }
                    .accessibilityIdentifier("name-person")
                    Button("Same person as…", systemImage: "person.2") { merging = true }
                    Button("Hide from People", systemImage: "eye.slash") {
                        app.changePerson(id, hidden: true)
                        dismiss()
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityIdentifier("person-menu")
            }
            if let selection {
                ToolbarItem(placement: .bottomBar) {
                    Button("Not \(person?.name ?? "this person")") {
                        app.notThisPerson(id, Array(selection))
                        photos.removeAll { selection.contains($0.id) }
                        loaded += 1
                        self.selection = nil
                    }
                    .disabled(selection.isEmpty)
                    .accessibilityIdentifier("not-this-person")
                }
            }
        }
        .alert("Name", isPresented: $naming) {
            TextField("Name", text: $newName)
            Button("Save") { app.changePerson(id, name: .some(newName.trimmingCharacters(in: .whitespaces))) }
            Button("Cancel", role: .cancel) {}
        }
        .sheet(isPresented: $merging) {
            NavigationStack {
                List(app.people.filter { $0.id != id }) { other in
                    Button {
                        app.mergePeople(into: id, from: [other.id])
                        merging = false
                    } label: {
                        HStack {
                            PersonBadge(person: other, size: 40)
                            Text("\(other.photoCount) photos").foregroundStyle(.secondary)
                        }
                    }
                }
                .navigationTitle("Same person as…")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { merging = false } } }
            }
        }
        .task(id: person?.photoCount) {
            let ids = await app.photos(ofPerson: id)
            let byId = Dictionary(app.library.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
            photos = ids.compactMap { byId[$0] }
            loaded += 1
        }
    }
}
