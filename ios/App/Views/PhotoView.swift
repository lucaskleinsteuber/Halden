import HaldenKit
import HaldenUI
import MapKit
import SwiftUI

/// A photo or video full screen, with info and sharing.
struct PhotoView: View {
    @Environment(AppModel.self) private var app
    let start: String
    let assets: [LocalAsset]
    @State private var current: String
    @State private var showInfo = false
    @State private var sharing: SharedFile?
    @State private var preparing = false
    @State private var problem: String?
    @State private var confirmDelete = false
    @State private var editingSlowMotion = false
    @State private var editingCinematic = false
    @State private var editingLiveEffect = false
    @State private var editingAudioMix = false
    @State private var addingToAlbum: ChosenPhotos?
    @State private var editing = false
    @State private var retouching = false
    @State private var pickingBurst = false
    @State private var linking: ChosenPhotos?
    @Environment(\.dismiss) private var dismiss

    init(start: String, assets: [LocalAsset]) {
        self.start = start
        self.assets = assets
        _current = State(initialValue: start)
    }

    private var asset: LocalAsset? { app.asset(current) }

    private var burstMembers: [LocalAsset] {
        guard let asset else { return [] }
        return app.burstMembers(for: asset)
    }

    /// Shown under the date when the place was estimated (for a screenshot or from a photo nearby).
    private var estimatedPlaceNote: String {
        switch asset?.locationSource {
        case "device": "Where your iPhone was"
        case "estimated": "From a photo nearby"
        default: ""
        }
    }

    var body: some View {
        ViewerPager(assets: assets, start: start, app: app) { current = $0 }
            .ignoresSafeArea()
            .fjordPage()
            .navigationTitle(asset.map { TakenAt.text($0.takenAt, offset: $0.timeZoneOffsetMinutes) } ?? "")
            .navigationSubtitle(estimatedPlaceNote)
            .navigationBarTitleDisplayMode(.inline)
            // Full screen: the tab bar would cover the middle of the bottom bar.
            .tabBarHidden()
            .toolbar {
                ToolbarItem(placement: .bottomBar) {
                    Menu {
                        Button("Original") { share(.original) }
                        Button("With corrected time and place") { share(.corrected) }
                        Button("In the preferred format") { share(.preferred) }
                        if asset?.edit != nil || asset?.shownVersion != nil {
                            Button("As edited") { share(.edited) }.accessibilityIdentifier("share-edited")
                        }
                        if asset?.isSlowMotion == true {
                            Button("As played, slowed down") { share(.asPlayed) }
                        }
                        Divider()
                        Button("Share a link…", systemImage: "link") { linking = ChosenPhotos(ids: [current]) }
                            .accessibilityIdentifier("share-link")
                        Button("Add to album…", systemImage: "rectangle.stack.badge.plus") {
                            addingToAlbum = ChosenPhotos(ids: [current])
                        }
                        .accessibilityIdentifier("photo-add-to-album")
                        if let asset {
                            if asset.hiddenAt == nil {
                                Button("Hide", systemImage: "eye.slash") { app.hide([current]) }
                                    .accessibilityIdentifier("photo-hide")
                            } else {
                                Button("Unhide", systemImage: "eye") { app.unhide([current]) }
                                    .accessibilityIdentifier("photo-unhide")
                            }
                        }
                    } label: {
                        if preparing { ProgressView() } else { FjordIcon("square.and.arrow.up") }
                    }
                    .accessibilityLabel("Share")
                    .accessibilityIdentifier("share")
                }
                .sharedBackgroundVisibility(.hidden)
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    let isFavorite = asset?.favoriteAt != nil
                    Button {
                        app.toggleFavorite([current])
                    } label: {
                        FjordIcon(isFavorite ? "heart.fill" : "heart")
                            .contentTransition(.symbolEffect(.replace))
                    }
                    .sensoryFeedback(.impact(weight: .light), trigger: isFavorite)
                    .accessibilityLabel(isFavorite ? "Unfavorite" : "Favorite")
                    .accessibilityValue(isFavorite ? "Favorite" : "")
                    .accessibilityIdentifier("photo-favorite")
                }
                .sharedBackgroundVisibility(.hidden)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        confirmDelete = true
                    } label: {
                        FjordIcon("trash")
                    }
                    .accessibilityLabel("Delete")
                    .accessibilityIdentifier("delete")
                }
                .sharedBackgroundVisibility(.hidden)
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        editing = true
                    } label: {
                        FjordIcon("slider.horizontal.3")
                    }
                    .accessibilityLabel("Edit")
                    .accessibilityIdentifier("edit")
                }
                .sharedBackgroundVisibility(.hidden)
                // The tools for this kind of photo up top: with the heart, the bottom bar has no
                // room left on a 6.1-inch iPhone (iOS 26 would move Info into "More").
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if asset?.isVideo == false {
                        Button {
                            retouching = true
                        } label: {
                            FjordIcon("wand.and.rays")
                        }
                        .accessibilityLabel("Retouch")
                        .accessibilityIdentifier("retouch")
                    }

                    if asset?.isLivePhoto == true {
                        Button {
                            editingLiveEffect = true
                        } label: {
                            FjordIcon(asset?.activeLiveEffect.symbol ?? "livephoto")
                        }
                        .accessibilityLabel("Live Photo effects")
                        .accessibilityIdentifier("live-effects")
                    }
                    if asset?.isSlowMotion == true {
                        Button {
                            editingSlowMotion = true
                        } label: {
                            FjordIcon("slowmo")
                        }
                        .accessibilityLabel("Slow part")
                        .accessibilityIdentifier("slow-motion")
                    }
                    if asset?.isCinematic == true {
                        Button {
                            editingCinematic = true
                        } label: {
                            FjordIcon("f.cursive.circle")
                        }
                        .accessibilityLabel("Cinematic focus")
                        .accessibilityIdentifier("cinematic-edit")
                    }
                    if asset?.isVideo == true && AudioMixSheet.isSupportedOnThisDevice {
                        Button {
                            editingAudioMix = true
                        } label: {
                            FjordIcon("waveform.and.mic")
                        }
                        .accessibilityLabel("Audio Mix")
                        .accessibilityIdentifier("audio-mix")
                    }
                    if burstMembers.count > 1 {
                        Button {
                            pickingBurst = true
                        } label: {
                            Label("Select (\(burstMembers.count))", fjordIcon: "square.stack")
                        }
                        .accessibilityLabel("Select from burst of \(burstMembers.count)")
                        .accessibilityIdentifier("burst-select")
                    }
                }
                .sharedBackgroundVisibility(.hidden)
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItem(placement: .bottomBar) {
                    Button {
                        showInfo = true
                    } label: {
                        FjordIcon("info.circle")
                    }
                    .accessibilityLabel("Info")
                    .accessibilityIdentifier("info")
                }
                .sharedBackgroundVisibility(.hidden)
            }
            .confirmationDialog("Delete this photo?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete everywhere", role: .destructive) {
                    app.moveToTrash([current])
                    dismiss()
                }
                .accessibilityIdentifier("delete-everywhere")
                if let asset, asset.backedUp, asset.localFile != nil {
                    Button("Remove from this iPhone only") {
                        if app.removeFromPhone([current]) == 0 {
                            problem = "Not yet: its preview isn't on this iPhone. Try again in a moment."
                        }
                    }
                    .accessibilityIdentifier("remove-from-phone")
                }
            } message: {
                Text(
                    "Everywhere: it goes to the trash on the server and on all devices, and can be restored for \(app.trashDays) days. From this iPhone only: the server keeps it, and it stays in your library."
                )
            }
            .sheet(isPresented: $showInfo) { InfoView(id: current) }
            .sheet(item: $addingToAlbum) { chosen in AlbumPicker(assetIds: chosen.ids) }
            .sheet(item: $linking) { chosen in NewLinkView(assetIds: chosen.ids) }
            .fullScreenCover(isPresented: $editing) {
                if let asset { EditView(asset: asset) }
            }
            .fullScreenCover(isPresented: $retouching) { RetouchView(assetId: current) }
            .sheet(isPresented: $editingSlowMotion) {
                if let asset { SlowMotionEditor(asset: asset) }
            }
            .sheet(isPresented: $editingCinematic) {
                if let asset { CinematicEditorView(asset: asset) }
            }
            .sheet(isPresented: $editingLiveEffect) {
                if let asset { LivePhotoEffectSheet(asset: asset) }
            }
            .sheet(isPresented: $editingAudioMix) {
                if let asset { AudioMixSheet(asset: asset) }
            }
            .sheet(isPresented: $pickingBurst) {
                if burstMembers.count > 1 { BurstPickerView(members: burstMembers) }
            }
            .sheet(item: $sharing) { file in ShareSheet(items: file.urls) }
            .alert("Can't share", isPresented: .constant(problem != nil)) {
                Button("OK") { problem = nil }
            } message: {
                Text(problem ?? "")
            }
    }

    private func share(_ kind: AppModel.ShareKind) {
        guard let asset else { return }
        preparing = true
        Task {
            defer { preparing = false }
            do {
                sharing = SharedFile(urls: try await app.filesToShare(asset, as: kind))
            } catch let error as APIError where error.status == 404 {
                problem = "There is no copy in the preferred format. Choose one in Settings › Formats."
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

/// One file to share, or a Live Photo's photo and video.
struct SharedFile: Identifiable {
    let urls: [URL]
    var id: [URL] { urls }
}

/// The system's share sheet.
struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

enum TakenAt {
    /// The time a photo was taken, in the time zone where it was taken.
    static func text(_ takenAt: Int64, offset: Int?, style: Date.FormatStyle.DateStyle = .abbreviated) -> String {
        var format = Date.FormatStyle(date: style, time: .shortened)
        if let offset, let zone = TimeZone(secondsFromGMT: offset * 60) { format.timeZone = zone }
        return Date(timeIntervalSince1970: Double(takenAt) / 1000).formatted(format)
    }

    static func zone(_ offset: Int?) -> String {
        guard let offset else { return "this iPhone's time zone" }
        return String(format: "UTC%@%02d:%02d", offset < 0 ? "−" : "+", abs(offset) / 60, abs(offset) % 60)
    }
}

/// Everything about one photo, in three layers: as shown (with corrections), as it was taken,
/// and as the server keeps it.
struct InfoView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var detail: AssetDetail?
    @State private var correcting = false

    var body: some View {
        NavigationStack {
            FjordForm {
                if let asset = app.asset(id) {
                    shown(asset)
                    original
                    corrections(asset)
                    server(asset)
                } else {
                    Text("This photo is gone.")
                }
            }
            .fjordPage()
            .navigationTitle("Info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
                    .sharedBackgroundVisibility(.hidden)
            }
            .task(id: app.libraryVersion) { detail = try? await app.detail(id) }
            .sheet(isPresented: $correcting) {
                if let asset = app.asset(id) { CorrectionView(asset: asset) }
            }
        }
    }

    @ViewBuilder private func shown(_ asset: LocalAsset) -> some View {
        Section {
            if let title = asset.title { LabeledContent("Title", value: title).accessibilityIdentifier("info-title") }
            if let description = asset.description { Text(description) }
            LabeledContent(
                "Taken", value: TakenAt.text(asset.takenAt, offset: asset.timeZoneOffsetMinutes, style: .long))
            LabeledContent("Time zone", value: TakenAt.zone(asset.timeZoneOffsetMinutes))
            if let latitude = asset.latitude, let longitude = asset.longitude {
                PlaceMap(
                    coordinate: CLLocationCoordinate2D(latitude: latitude, longitude: longitude),
                    accuracy: asset.locationAccuracy, heading: asset.heading
                )
                .frame(height: 200)
                .listRowInsets(EdgeInsets())
                LabeledContent("Place", value: String(format: "%.5f, %.5f", latitude, longitude))
                if let accuracy = asset.locationAccuracy {
                    LabeledContent(
                        "Accuracy",
                        value: "± \(Int(accuracy.rounded())) m"
                            + (CapturePlace.imprecise(accuracy: accuracy, settings: app.settings) ? " (imprecise)" : "")
                    )
                }
                if let heading = asset.heading { LabeledContent("Facing", value: "\(Int(heading.rounded()))°") }
                LabeledContent("Place from", value: Self.source(asset.locationSource))
                    .accessibilityIdentifier("info-place-source")
            } else {
                LabeledContent("Place", value: "none")
            }
            if let width = asset.width, let height = asset.height {
                LabeledContent("Size", value: "\(width) × \(height)")
            }
            if let duration = asset.durationMs {
                LabeledContent(
                    "Length", value: Duration.milliseconds(duration).formatted(.time(pattern: .minuteSecond)))
            }
            if let kind = asset.isLivePhoto
                ? "Live Photo"
                : asset.isSpatial
                    ? "Spatial Video"
                    : asset.isCinematic
                        ? "Cinematic"
                        : asset.isSlowMotion ? "Slow motion" : asset.isTimeLapse ? "Time-lapse" : nil
            {
                LabeledContent("Taken as", value: kind)
            }
            if asset.edit != nil {
                LabeledContent("Edited", value: "yes, the original is kept").accessibilityIdentifier("info-edited")
            }
            if asset.isLivePhoto && asset.activeLiveEffect != .live {
                LabeledContent("Live effect", value: asset.activeLiveEffect.title)
                    .accessibilityIdentifier("info-live-effect")
            }
            if let mix = asset.edit?.audioMix {
                LabeledContent("Audio Mix", value: mix.title)
                    .accessibilityIdentifier("info-audio-mix")
            }
            if let slow = asset.playback {
                LabeledContent(
                    "Slow part",
                    value:
                        "\(SlowMotionEditor.seconds(slow.slowFromMs))–\(SlowMotionEditor.seconds(slow.slowToMs)), \(Int((1 / slow.rate).rounded()))× slower"
                )
            }
            Button("Correct…") { correcting = true }.accessibilityIdentifier("correct")
        } header: {
            FjordGroupHeading("As shown")
        }
    }

    @ViewBuilder private var original: some View {
        if let detail {
            Section {
                if let original = detail.original {
                    if let takenAt = original.takenAt {
                        LabeledContent(
                            "Taken", value: TakenAt.text(takenAt, offset: original.timeZoneOffsetMinutes, style: .long))
                    }
                    LabeledContent("Time from", value: Self.source(original.takenAtSource))
                    if let place = original.location {
                        LabeledContent("Place", value: String(format: "%.5f, %.5f", place.latitude, place.longitude))
                    }
                }
                if let camera = detail.asset.camera {
                    if let model = camera.model {
                        LabeledContent("Camera", value: [camera.make, model].compactMap { $0 }.joined(separator: " "))
                    }
                    if let lens = camera.lens { LabeledContent("Lens", value: lens) }
                }
                ForEach(detail.exif.keys.sorted(), id: \.self) { key in
                    LabeledContent(key, value: detail.exif[key] ?? "")
                }
            } header: {
                FjordGroupHeading("As taken")
            }
        }
    }

    @ViewBuilder private func corrections(_ asset: LocalAsset) -> some View {
        if let edits = detail?.edits, !edits.isEmpty {
            Section {
                ForEach(Array(edits.enumerated()), id: \.offset) { _, edit in
                    LabeledContent(edit.field, value: TakenAt.text(edit.at, offset: nil))
                }
                Button("Back to the time and place as taken") {
                    app.correct(asset.id, AssetCorrection(restore: ["takenAt", "location"]))
                }
            } header: {
                FjordGroupHeading("Corrections")
            }
        }
    }

    @ViewBuilder private func server(_ asset: LocalAsset) -> some View {
        Section {
            LabeledContent("Backed up", value: asset.backedUp ? "yes" : "not yet")
            if let sha = asset.originalSha256 {
                LabeledContent("Checksum") {
                    Text(sha.prefix(16) + "…").font(.fjord(.mono))
                }
            }
            LabeledContent("On this iPhone", value: asset.localFile == nil ? "no" : "yes")
            if let files = detail?.asset.files {
                ForEach(files, id: \.role) { file in
                    LabeledContent(
                        Self.role(file.role),
                        value:
                            "\(file.mimeType) · \(ByteCountFormatter.string(fromByteCount: file.size, countStyle: .file))"
                    )
                }
            }
        } header: {
            FjordGroupHeading("On the server")
        }
    }

    static func source(_ source: String?) -> String {
        switch source {
        case "client": "this iPhone"
        case "device": "where your iPhone was (estimated)"
        case "exif": "the file"
        case "manual": "corrected"
        case "estimated": "from a photo nearby (estimated)"
        case "upload": "the time of upload"
        default: source ?? "unknown"
        }
    }

    static func role(_ role: String) -> String {
        switch role {
        case "original": "Original"
        case "raw": "RAW (DNG)"
        case "thumbnail": "Thumbnail"
        case "preview": "Preview"
        case "converted": "Preferred format"
        case "stream": "Stream"
        case "paired_video": "Live Photo video"
        case "live_effect": "Live effect"
        default: role
        }
    }
}

/// Where a photo was taken: the place, how precisely (a circle), and which way the camera faced.
struct PlaceMap: View {
    let coordinate: CLLocationCoordinate2D
    let accuracy: Double?
    let heading: Double?

    var body: some View {
        Map(
            initialPosition: .region(
                MKCoordinateRegion(center: coordinate, latitudinalMeters: 800, longitudinalMeters: 800))
        ) {
            if let accuracy {
                MapCircle(center: coordinate, radius: accuracy).foregroundStyle(.fjord(.accent).opacity(0.25))
            }
            Annotation("", coordinate: coordinate) {
                FjordIcon(heading == nil ? "circle.fill" : "location.north.fill")
                    .foregroundStyle(.fjord(.accentText))
                    .rotationEffect(.degrees(heading ?? 0))
            }
        }
    }
}

/// Correct time, time zone, title, description and place. The original values stay on the
/// server and can be brought back.
struct CorrectionView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let asset: LocalAsset
    @State private var takenAt: Date
    @State private var offset: Int
    @State private var title: String
    @State private var text: String
    @State private var place: CLLocationCoordinate2D?

    init(asset: LocalAsset) {
        self.asset = asset
        _takenAt = State(initialValue: Date(timeIntervalSince1970: Double(asset.takenAt) / 1000))
        _offset = State(initialValue: asset.timeZoneOffsetMinutes ?? TimeZone.current.secondsFromGMT() / 60)
        _title = State(initialValue: asset.title ?? "")
        _text = State(initialValue: asset.description ?? "")
        _place = State(
            initialValue: asset.latitude.flatMap { latitude in
                asset.longitude.map { CLLocationCoordinate2D(latitude: latitude, longitude: $0) }
            })
    }

    var body: some View {
        NavigationStack {
            FjordForm {
                Section {
                    DatePicker("Taken", selection: $takenAt)
                        .environment(\.timeZone, TimeZone(secondsFromGMT: offset * 60) ?? .current)
                    Picker("Time zone", selection: $offset) {
                        ForEach(Array(stride(from: -12 * 60, through: 14 * 60, by: 15)), id: \.self) { minutes in
                            Text(TakenAt.zone(minutes)).tag(minutes)
                        }
                    }
                } header: {
                    FjordGroupHeading("Time")
                }
                Section {
                    TextField("Title", text: $title).accessibilityIdentifier("title-field")
                    TextField("Description", text: $text, axis: .vertical).lineLimit(2...6)
                } header: {
                    FjordGroupHeading("Title and description")
                }
                Section {
                    PlacePicker(place: $place).frame(height: 260).listRowInsets(EdgeInsets())
                    if place != nil {
                        Button("Remove the place", role: .destructive) { place = nil }
                            .foregroundStyle(.fjord(.dangerText))
                    }
                } header: {
                    FjordGroupHeading("Place")
                } footer: {
                    FjordNote {
                        Text("Tap the map where the photo was taken.")
                    }
                }
            }
            .fjordPage()
            .navigationTitle("Correct")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    .sharedBackgroundVisibility(.hidden)
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        app.correct(asset.id, correction)
                        dismiss()
                    }
                    .accessibilityIdentifier("save-correction")
                }
                .sharedBackgroundVisibility(.hidden)
            }
        }
    }

    /// Only what changed.
    private var correction: AssetCorrection {
        var correction = AssetCorrection()
        let milliseconds = Int64((takenAt.timeIntervalSince1970 * 1000).rounded())
        if milliseconds != asset.takenAt { correction.takenAt = .set(milliseconds) }
        if offset != asset.timeZoneOffsetMinutes { correction.timeZoneOffsetMinutes = .set(offset) }
        let newTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        if newTitle != (asset.title ?? "") { correction.title = newTitle.isEmpty ? .clear : .set(newTitle) }
        let newText = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if newText != (asset.description ?? "") { correction.description = newText.isEmpty ? .clear : .set(newText) }
        if place?.latitude != asset.latitude || place?.longitude != asset.longitude {
            correction.location =
                place.map { .set(CorrectedLocation(latitude: $0.latitude, longitude: $0.longitude)) } ?? .clear
        }
        return correction
    }
}

/// A map to tap a place on.
struct PlacePicker: View {
    @Binding var place: CLLocationCoordinate2D?
    @State private var camera: MapCameraPosition = .automatic

    var body: some View {
        MapReader { proxy in
            Map(position: $camera) {
                if let place { Marker("Here", coordinate: place) }
                UserAnnotation()
            }
            .onTapGesture { point in
                if let coordinate = proxy.convert(point, from: .local) { place = coordinate }
            }
            .onAppear {
                if let place {
                    camera = .region(
                        MKCoordinateRegion(center: place, latitudinalMeters: 2000, longitudinalMeters: 2000))
                } else {
                    camera = .userLocation(fallback: .automatic)
                }
            }
        }
    }
}
