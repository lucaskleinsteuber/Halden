import HaldenKit
import SwiftUI

/// A photo of a group, small or large, from the image pipeline.
private struct GroupPicture: View {
    @Environment(AppModel.self) private var app
    let asset: LocalAsset?
    let pixels: Int
    var fill = true
    @State private var picture: CGImage?

    var body: some View {
        ZStack {
            Color.secondary.opacity(0.15)
            if let picture {
                if fill {
                    Image(decorative: picture, scale: 1).resizable().scaledToFill()
                } else {
                    Image(decorative: picture, scale: 1).resizable().scaledToFit()
                }
            }
        }
        .task(id: asset?.id) {
            guard let asset else { return }
            picture = await app.pipeline.image(for: asset, pixels: pixels)?.cgImage
        }
    }
}

/// Where a list of groups is.
private enum Loading: Equatable {
    case loading
    case failed(String)
    case done
}

// MARK: Duplicates

/// Albums › Duplicates: the same picture in several files. Each group keeps its best file (or the
/// one chosen) and gives it what the copies knew; "Merge All" does every group.
struct DuplicatesView: View {
    @Environment(AppModel.self) private var app
    @State private var groups: [DuplicateGroup] = []
    @State private var loading = Loading.loading
    /// The photo chosen to keep, by group (otherwise the server's suggestion).
    @State private var choices: [String: String] = [:]
    @State private var confirmingAll = false
    @State private var comparing: Comparing?
    @State private var busy = false
    @State private var failure: String?

    struct Comparing: Identifiable {
        let group: DuplicateGroup
        let start: String
        var id: String { group.id }
    }

    var body: some View {
        content
            .navigationTitle("Duplicates")
            .toolbar {
                if mergeable.count > 1 {
                    ToolbarItem(placement: .primaryAction) {
                        Button("Merge All") { confirmingAll = true }
                            .disabled(busy)
                            .accessibilityIdentifier("duplicates-merge-all")
                    }
                }
            }
            .confirmationDialog(
                "Merge \(mergeable.count) groups?", isPresented: $confirmingAll, titleVisibility: .visible
            ) {
                Button("Merge \(mergeable.count) Groups") {
                    merge(mergeable)
                }
                .accessibilityIdentifier("duplicates-merge-all-confirm")
            } message: {
                Text(
                    "Each group keeps one photo, which takes the dates, places, albums and favourites of its copies. \(mergeableCopies) copies go to Recently Deleted.\(croppedNote)"
                )
            }
            .fullScreenCover(item: $comparing) { compare in
                DuplicateCompareView(
                    group: compare.group, start: compare.start,
                    kept: choices[compare.group.id] ?? compare.group.suggested
                ) { chosen in
                    choices[compare.group.id] = chosen
                }
            }
            .alert(
                failure ?? "", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
            ) {
                Button("OK", role: .cancel) {}
            }
            .task { await load() }
            .refreshable { await load() }
    }

    private var copyCount: Int { groups.map { $0.photos.count - 1 }.reduce(0, +) }
    private var mergeable: [DuplicateGroup] { Duplicates.mergeableAtOnce(groups) }
    private var mergeableCopies: Int { mergeable.map { $0.photos.count - 1 }.reduce(0, +) }
    private var croppedNote: String {
        mergeable.count < groups.count ? " Groups with a cropped photo stay: merge those one by one." : ""
    }

    @ViewBuilder private var content: some View {
        switch loading {
        case .loading where groups.isEmpty:
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let message) where groups.isEmpty:
            ContentUnavailableView(
                "Duplicates need your server", systemImage: "wifi.slash", description: Text(message)
            )
            .accessibilityIdentifier("duplicates-failed")
        default:
            if groups.isEmpty {
                ContentUnavailableView(
                    "No Duplicates", systemImage: "checkmark.circle",
                    description: Text("Photos that show the same picture in several files appear here.")
                )
                .accessibilityIdentifier("duplicates-empty")
            } else {
                ScrollView {
                    LazyVStack(spacing: 16) {
                        Text(
                            "\(groups.count) groups, \(copyCount) copies. Merging keeps the best file and moves the copies to Recently Deleted."
                        )
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        ForEach(groups) { group in
                            DuplicateCard(
                                group: group, kept: choices[group.id] ?? group.suggested, busy: busy,
                                open: { comparing = Comparing(group: group, start: $0) },
                                merge: { merge([group]) },
                                dismiss: { dismiss(group) })
                        }
                    }
                    .padding()
                }
                .accessibilityIdentifier("duplicates-list")
            }
        }
    }

    private func load() async {
        do {
            groups = try await app.duplicateGroups(.duplicate)
            loading = .done
        } catch {
            loading = .failed(error.localizedDescription)
        }
    }

    private func merge(_ chosen: [DuplicateGroup]) {
        busy = true
        let requests = Duplicates.mergeAll(chosen, choices: choices)
        Task {
            defer { busy = false }
            do {
                let outcome = try await app.mergeDuplicates(requests)
                // A group merged is one photo now; a group left alone changed meanwhile: fresh.
                groups = Duplicates.remaining(groups, without: Set(outcome.trashed))
                if !outcome.skipped.isEmpty { await load() }
            } catch {
                failure = "The duplicates could not be merged: \(error.localizedDescription)"
            }
        }
    }

    private func dismiss(_ group: DuplicateGroup) {
        busy = true
        Task {
            defer { busy = false }
            do {
                try await app.dismissDuplicates(group.photos.map(\.id), kind: .duplicate)
                groups.removeAll { $0.id == group.id }
            } catch {
                failure = "The photos could not be set apart: \(error.localizedDescription)"
            }
        }
    }
}

/// One group: its photos side by side (the one kept marked), what it takes, Merge and Not
/// Duplicates.
private struct DuplicateCard: View {
    @Environment(AppModel.self) private var app
    let group: DuplicateGroup
    let kept: String
    let busy: Bool
    let open: (String) -> Void
    let merge: () -> Void
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(group.photos) { photo in
                        Button {
                            open(photo.id)
                        } label: {
                            tile(photo)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(label(photo))
                        .accessibilityIdentifier("duplicate-\(photo.id)")
                    }
                }
            }
            if let takes = Duplicates.takesLine(group.photo(kept)?.takes ?? [], copies: group.photos.count - 1) {
                Label(takes, systemImage: "arrow.triangle.merge")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            if group.isCropped {
                Label("Cropped: one photo is a part of another", systemImage: "crop")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("cropped-\(group.id)")
            }
            HStack {
                Button("Not Duplicates", action: dismiss)
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("not-duplicates-\(group.id)")
                Spacer()
                Button("Merge", action: merge)
                    .buttonStyle(.borderedProminent)
                    .accessibilityIdentifier("merge-\(group.id)")
            }
            .disabled(busy)
        }
        .padding(12)
        .background(.background.secondary, in: .rect(cornerRadius: 14))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("duplicate-group-\(group.id)")
    }

    private func tile(_ photo: DuplicatePhoto) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            GroupPicture(asset: app.asset(photo.id), pixels: 360)
                .frame(width: 120, height: 120)
                .clipShape(.rect(cornerRadius: 10))
                .overlay(alignment: .topLeading) {
                    if photo.id == kept {
                        Text("Keep")
                            .font(.caption2.weight(.bold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 3)
                            .background(.tint, in: .capsule)
                            .foregroundStyle(.white)
                            .padding(6)
                    }
                }
                .overlay {
                    RoundedRectangle(cornerRadius: 10)
                        .strokeBorder(photo.id == kept ? Color.accentColor : .clear, lineWidth: 2.5)
                }
            Text(size(photo)).font(.caption2).foregroundStyle(.secondary)
            Text(Duplicates.origin(photo.origin)).font(.caption2).foregroundStyle(.secondary)
        }
        .frame(width: 120)
    }

    private func size(_ photo: DuplicatePhoto) -> String {
        guard let width = photo.width, let height = photo.height else { return photo.format.uppercased() }
        return "\(width) × \(height)"
    }

    private func label(_ photo: DuplicatePhoto) -> String {
        (photo.id == kept ? "Kept: " : "") + Duplicates.details(photo)
    }
}

/// Full screen, one photo after the other, with resolution, size and origin; "Keep This One"
/// chooses the photo the group keeps.
struct DuplicateCompareView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let group: DuplicateGroup
    @State private var current: String
    @State private var kept: String
    let choose: (String) -> Void

    init(group: DuplicateGroup, start: String, kept: String, choose: @escaping (String) -> Void) {
        self.group = group
        self.choose = choose
        _current = State(initialValue: start)
        _kept = State(initialValue: kept)
    }

    var body: some View {
        NavigationStack {
            TabView(selection: $current) {
                ForEach(group.photos) { photo in
                    VStack(spacing: 12) {
                        GroupPicture(asset: app.asset(photo.id), pixels: 2048, fill: false)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .accessibilityElement()
                            .accessibilityLabel(Duplicates.origin(photo.origin))
                            .accessibilityIdentifier("compare-\(photo.id)")
                        Text(Duplicates.details(photo))
                            .font(.footnote.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("compare-details")
                        if let takes = Duplicates.takesLine(photo.takes, copies: group.photos.count - 1) {
                            Text(takes).font(.footnote).foregroundStyle(.secondary)
                        }
                        keepButton(photo)
                    }
                    .padding(.bottom, 44)
                    .tag(photo.id)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .always))
            .indexViewStyle(.page(backgroundDisplayMode: .always))
            .navigationTitle(
                "\((group.photos.firstIndex { $0.id == current } ?? 0) + 1) of \(group.photos.count)"
            )
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .accessibilityIdentifier("compare-done")
                }
            }
        }
    }

    private func keepButton(_ photo: DuplicatePhoto) -> some View {
        let isKept = photo.id == kept
        return Button {
            kept = photo.id
            choose(photo.id)
        } label: {
            Label(isKept ? "Kept" : "Keep This One", systemImage: isKept ? "checkmark.circle.fill" : "circle")
                .font(.subheadline.weight(.semibold))
                .padding(.horizontal, 16)
                .frame(minHeight: 44)
                .background(isKept ? Color.accentColor : Color.secondary.opacity(0.18), in: .capsule)
                .foregroundStyle(isKept ? .white : .primary)
        }
        .disabled(isKept)
        .accessibilityIdentifier("compare-keep")
    }
}

// MARK: Similar photos

/// Albums › Similar Photos: series of near-identical shots. Each opens a picker with the best
/// photo chosen; the rest go to Recently Deleted.
struct SimilarView: View {
    @Environment(AppModel.self) private var app
    @State private var groups: [DuplicateGroup] = []
    @State private var loading = Loading.loading
    @State private var picking: DuplicateGroup?

    var body: some View {
        content
            .navigationTitle("Similar Photos")
            .sheet(item: $picking) { group in
                SimilarPickerView(group: group) {
                    groups.removeAll { $0.id == group.id }
                }
            }
            .task { await load() }
            .refreshable { await load() }
    }

    @ViewBuilder private var content: some View {
        switch loading {
        case .loading where groups.isEmpty:
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let message) where groups.isEmpty:
            ContentUnavailableView(
                "Similar photos need your server", systemImage: "wifi.slash", description: Text(message)
            )
            .accessibilityIdentifier("similar-failed")
        default:
            if groups.isEmpty {
                ContentUnavailableView(
                    "No Similar Photos", systemImage: "checkmark.circle",
                    description: Text("Series of near-identical shots appear here, with the best one chosen.")
                )
                .accessibilityIdentifier("similar-empty")
            } else {
                ScrollView {
                    LazyVStack(spacing: 16) {
                        ForEach(groups) { group in
                            Button {
                                picking = group
                            } label: {
                                SimilarCard(group: group)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("similar-group-\(group.id)")
                        }
                    }
                    .padding()
                }
                .accessibilityIdentifier("similar-list")
            }
        }
    }

    private func load() async {
        do {
            groups = try await app.duplicateGroups(.similar)
            loading = .done
        } catch {
            loading = .failed(error.localizedDescription)
        }
    }
}

/// A series: its photos in a row, the suggested one marked.
private struct SimilarCard: View {
    @Environment(AppModel.self) private var app
    let group: DuplicateGroup

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("\(group.photos.count) photos").font(.headline)
                Spacer()
                Image(systemName: "chevron.right").font(.caption).foregroundStyle(.tertiary)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(group.photos) { photo in
                        GroupPicture(asset: app.asset(photo.id), pixels: 240)
                            .frame(width: 76, height: 76)
                            .clipShape(.rect(cornerRadius: 8))
                            .overlay(alignment: .bottomTrailing) {
                                if group.keep.contains(photo.id) {
                                    Image(systemName: "checkmark.circle.fill")
                                        .foregroundStyle(.white, Color.accentColor)
                                        .padding(4)
                                }
                            }
                    }
                }
            }
            .allowsHitTesting(false)
            Text("Best: the sharpest photo, chosen for you").font(.footnote).foregroundStyle(.secondary)
        }
        .padding(12)
        .background(.background.secondary, in: .rect(cornerRadius: 14))
        .contentShape(.rect)
    }
}

/// Like the burst picker: every shot large, the best kept, more can be kept; "Keep 1, Delete 7".
/// Keeping all of them sets the series apart, so it isn't offered again.
struct SimilarPickerView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let group: DuplicateGroup
    let done: () -> Void

    @State private var focused: String
    @State private var keeping: Set<String>
    @State private var busy = false
    @State private var failure: String?

    init(group: DuplicateGroup, done: @escaping () -> Void) {
        self.group = group
        self.done = done
        _focused = State(initialValue: group.suggested)
        _keeping = State(initialValue: Set(group.keep.isEmpty ? [group.suggested] : group.keep))
    }

    private var deleting: [String] { Duplicates.toDelete(group, keeping: keeping) }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                GroupPicture(asset: app.asset(focused), pixels: 1024, fill: false)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .clipShape(.rect(cornerRadius: 12))
                    .padding(.horizontal, 16)
                    .accessibilityIdentifier("similar-preview")
                keepToggle
                filmstrip
            }
            .padding(.vertical, 12)
            .navigationBarTitleDisplayMode(.inline)
            .alert(
                failure ?? "", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })
            ) {
                Button("OK", role: .cancel) {}
            }
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Text("\(keeping.count) of \(group.photos.count) kept").font(.headline)
                }
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .accessibilityIdentifier("similar-cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(Duplicates.resolveTitle(keep: keeping.count, delete: deleting.count)) { finish() }
                        .disabled(keeping.isEmpty || busy)
                        .accessibilityIdentifier("similar-resolve")
                }
            }
        }
    }

    private var keepToggle: some View {
        let kept = keeping.contains(focused)
        return Button {
            if kept { keeping.remove(focused) } else { keeping.insert(focused) }
        } label: {
            Label(kept ? "Selected to Keep" : "Keep This Photo", systemImage: kept ? "checkmark.circle.fill" : "circle")
                .font(.subheadline.weight(.semibold))
                .padding(.horizontal, 16)
                .frame(minWidth: 44, minHeight: 44)
                .background(kept ? Color.accentColor : Color.secondary.opacity(0.18), in: .capsule)
                .foregroundStyle(kept ? .white : .primary)
        }
        .accessibilityIdentifier("similar-toggle-keep")
    }

    private var filmstrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Array(group.photos.enumerated()), id: \.element.id) { index, photo in
                    let kept = keeping.contains(photo.id)
                    Button {
                        focused = photo.id
                    } label: {
                        GroupPicture(asset: app.asset(photo.id), pixels: 180)
                            .frame(width: 64, height: 64)
                            .clipShape(.rect(cornerRadius: 8))
                            .overlay {
                                RoundedRectangle(cornerRadius: 8)
                                    .strokeBorder(photo.id == focused ? Color.accentColor : .clear, lineWidth: 2.5)
                            }
                            .overlay(alignment: .bottomTrailing) {
                                if kept {
                                    Image(systemName: "checkmark.circle.fill")
                                        .foregroundStyle(.white, Color.accentColor)
                                        .padding(4)
                                }
                            }
                    }
                    .accessibilityLabel("Photo \(index + 1)\(kept ? ", kept" : "")")
                    .accessibilityIdentifier("similar-item-\(index)")
                }
            }
            .padding(.horizontal, 16)
        }
        .frame(height: 72)
    }

    private func finish() {
        busy = true
        let keep = group.photos.map(\.id).filter { keeping.contains($0) }
        let trash = deleting
        Task {
            defer { busy = false }
            do {
                if trash.isEmpty {
                    try await app.dismissDuplicates(keep, kind: .similar)
                } else {
                    try await app.resolveSimilar(keep: keep, trash: trash)
                }
                done()
                dismiss()
            } catch {
                failure = "The series could not be tidied up: \(error.localizedDescription)"
            }
        }
    }
}
