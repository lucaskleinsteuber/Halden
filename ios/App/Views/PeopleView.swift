import HaldenKit
import HaldenUI
import SwiftUI

/// "People" in the album list: the faces the server found, grouped by who they are.
struct PeopleSection: View {
    @Environment(AppModel.self) private var app
    let go: (PhotosView.Route) -> Void

    var body: some View {
        if !app.people.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    FjordHeading("People")
                    Spacer()
                    Button("See all") { go(.people) }
                        .font(.fjord(.caption))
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
                            .buttonStyle(.fjordPlain)
                            .accessibilityIdentifier("person-\(person.title)")
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 24)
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
                .fill(.fjord(.field))
                .frame(width: size, height: size)
                .overlay {
                    if let face {
                        Image(decorative: face, scale: 1).resizable().scaledToFill()
                            .frame(width: size, height: size).clipShape(.circle)
                    } else {
                        FjordIcon("person.fill").foregroundStyle(.fjord(.textMuted))
                    }
                }
            Text(person.title)
                .font(.fjord(.small))
                .foregroundStyle(person.name == nil ? .fjord(.textMuted) : .fjord(.text))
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
                            Text("\(person.photoCount)").font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
                        }
                    }
                    .buttonStyle(.fjordPlain)
                }
            }
            .padding()
        }
        .overlay {
            if app.people.isEmpty {
                FjordEmpty(
                    "No people yet", icon: "person.2",
                    explanation: "The server finds faces in your photos and groups them by person.")
            }
        }
        .fjordPage()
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
        .fjordPage()
        .navigationTitle(person?.title ?? "Person")
        .tabBarHidden(selection != nil)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(selection == nil ? "Select" : "Done") { selection = selection == nil ? [] : nil }
                    .accessibilityIdentifier("select-in-person")
            }
            .sharedBackgroundVisibility(.hidden)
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
                    FjordIcon("ellipsis.circle")
                }
                .accessibilityIdentifier("person-menu")
            }
            .sharedBackgroundVisibility(.hidden)
        }
        .actionBar(selection != nil) {
            if let selection {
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
        .alert("Name", isPresented: $naming) {
            TextField("Name", text: $newName)
            Button("Save") { app.changePerson(id, name: .some(newName.trimmingCharacters(in: .whitespaces))) }
            Button("Cancel", role: .cancel) {}
        }
        .sheet(isPresented: $merging) {
            NavigationStack {
                FjordForm {
                    ForEach(app.people.filter { $0.id != id }) { other in
                        Button {
                            app.mergePeople(into: id, from: [other.id])
                            merging = false
                        } label: {
                            HStack {
                                PersonBadge(person: other, size: 40)
                                Text("\(other.photoCount) photos").foregroundStyle(.fjord(.textMuted))
                            }
                        }
                    }
                }
                .fjordPage()
                .navigationTitle("Same person as…")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { merging = false } }
                        .sharedBackgroundVisibility(.hidden)
                }
            }
        }
        .task(id: person?.photoCount) {
            let ids = await app.photos(ofPerson: id)
            let library = app.snapshot.all
            photos = ids.compactMap { library.asset($0) }
            loaded += 1
        }
    }
}
