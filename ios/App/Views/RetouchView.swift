import HaldenKit
import SwiftUI

/// Retouching a photo: removing the background, erasing what is painted over, and choosing
/// between the original and the versions made. Every version is kept next to the untouched
/// original and marked in its file as edited with AI.
struct RetouchView: View {
    enum Tool: String, CaseIterable, Identifiable {
        case background = "Background"
        case erase = "Erase"
        case describe = "Describe"
        case versions = "Versions"
        var id: String { rawValue }
    }

    enum BackdropChoice: String, CaseIterable, Identifiable {
        case transparent = "None"
        case white = "White"
        case black = "Black"
        case blurred = "Blurred"
        var id: String { rawValue }

        var backdrop: ModelEdit.Backdrop {
            switch self {
            case .transparent: .transparent
            case .white: .color(red: 255, green: 255, blue: 255)
            case .black: .color(red: 0, green: 0, blue: 0)
            case .blurred: .blurred
            }
        }
    }

    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let assetId: String
    @State private var tool = Tool.background
    @State private var backdrop = BackdropChoice.transparent
    @State private var picture: CGImage?
    @State private var strokes: [[CGPoint]] = []
    @State private var brush: CGFloat = 0.05
    @State private var request = ""

    private var asset: LocalAsset? { app.asset(assetId) }
    private var running: ModelTask? { app.retouching[assetId] }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                canvas
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if let running {
                    ProgressView(value: running.progress) {
                        Text(running.state == "queued" ? "Waiting on the server…" : "Working…")
                            .font(.footnote)
                    }
                    .padding(.horizontal)
                    .accessibilityIdentifier("retouch-progress")
                }
                Picker("Tool", selection: $tool) {
                    ForEach(Tool.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .padding(.horizontal)
                .accessibilityIdentifier("retouch-tool")
                controls
                    .frame(height: 180)
            }
            .background(Color.black)
            .navigationTitle("Retouch")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.accessibilityIdentifier("retouch-done")
                }
            }
            .task { await app.lookUpServerEdits() }
            .task(id: shownKey) { await load() }
        }
    }

    private var shownKey: String {
        "\(asset?.versionId ?? "original") \(asset?.versions?.count ?? 0)"
    }

    private func load() async {
        guard let asset else { return }
        if let url = await app.media.preview(of: asset),
            let decoded = await Task.detached(operation: { ImagePipeline.decode(url, pixels: 2048)?.cgImage }).value
        {
            picture = decoded
        } else {
            // No preview yet (offline): the thumbnail, so there is something to paint on.
            picture = await app.pipeline.image(for: asset, pixels: 1024)?.cgImage
        }
    }

    // MARK: Picture and brush

    @ViewBuilder private var canvas: some View {
        if let picture {
            GeometryReader { geometry in
                let size = EditView.fit(CGSize(width: picture.width, height: picture.height), in: geometry.size)
                ZStack {
                    Image(decorative: picture, scale: 1).resizable()
                    if tool == .erase || tool == .describe {
                        Canvas { context, canvasSize in
                            for stroke in strokes {
                                var path = Path()
                                path.addLines(
                                    stroke.map { CGPoint(x: $0.x * canvasSize.width, y: $0.y * canvasSize.height) })
                                context.stroke(
                                    path, with: .color(.red.opacity(0.5)),
                                    style: StrokeStyle(
                                        lineWidth: brush * max(canvasSize.width, canvasSize.height), lineCap: .round,
                                        lineJoin: .round))
                            }
                        }
                        .gesture(
                            DragGesture(minimumDistance: 0)
                                .onChanged { value in
                                    let point = CGPoint(
                                        x: min(max(value.location.x / size.width, 0), 1),
                                        y: min(max(value.location.y / size.height, 0), 1))
                                    if value.translation == .zero || strokes.isEmpty {
                                        strokes.append([point])
                                    } else {
                                        strokes[strokes.count - 1].append(point)
                                    }
                                }
                        )
                        .accessibilityIdentifier("erase-canvas")
                    }
                }
                .frame(width: size.width, height: size.height)
                .position(x: geometry.size.width / 2, y: geometry.size.height / 2)
            }
            .padding(12)
        } else {
            ProgressView().tint(.white)
        }
    }

    /// The painted strokes as a black-and-white PNG (white = erase), 1024 px on the longer side.
    private func maskPNG() -> Data? {
        guard let picture else { return nil }
        let longest = CGFloat(max(picture.width, picture.height))
        let scale = 1024 / longest
        let size = CGSize(width: CGFloat(picture.width) * scale, height: CGFloat(picture.height) * scale)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let image = UIGraphicsImageRenderer(size: size, format: format).image { context in
            UIColor.black.setFill()
            context.fill(CGRect(origin: .zero, size: size))
            UIColor.white.setStroke()
            for stroke in strokes {
                let path = UIBezierPath()
                path.lineWidth = brush * max(size.width, size.height)
                path.lineCapStyle = .round
                path.lineJoinStyle = .round
                for (index, point) in stroke.enumerated() {
                    let p = CGPoint(x: point.x * size.width, y: point.y * size.height)
                    if index == 0 { path.move(to: p) } else { path.addLine(to: p) }
                }
                if stroke.count == 1, let only = stroke.first {
                    path.addLine(to: CGPoint(x: only.x * size.width + 0.1, y: only.y * size.height))
                }
                path.stroke()
            }
        }
        return image.pngData()
    }

    // MARK: Controls

    @ViewBuilder private var controls: some View {
        switch tool {
        case .background: backgroundControls
        case .erase: eraseControls
        case .describe: describeControls
        case .versions: versionList
        }
    }

    private var onServer: Bool { app.settings.removeBackgroundsOnServer }

    private var backgroundControls: some View {
        VStack(spacing: 14) {
            Picker("Behind the subject", selection: $backdrop) {
                ForEach(BackdropChoice.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("backdrop")
            Button {
                guard let asset else { return }
                if onServer {
                    app.retouchOnServer(asset, .background(backdrop.backdrop))
                } else {
                    app.removeBackgroundHere(asset, backdrop.backdrop)
                }
            } label: {
                Label("Remove Background", systemImage: "person.and.background.dotted")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .disabled(running != nil || (onServer && app.serverEdits["background"] == nil))
            .accessibilityIdentifier("remove-background")
            Text(
                onServer
                    ? (app.serverEdits["background"].map { "On the server with \($0)." }
                        ?? "The server has no model for this. Install one in Settings › Photo Editing.")
                    : "On this iPhone. The original stays; this becomes a version."
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal)
    }

    private var eraseControls: some View {
        VStack(spacing: 12) {
            HStack {
                Image(systemName: "paintbrush.pointed")
                Slider(value: $brush, in: 0.01...0.12)
                    .accessibilityLabel("Brush size")
                Button("Clear") { strokes = [] }
                    .disabled(strokes.isEmpty)
            }
            Button {
                guard let asset, let mask = maskPNG() else { return }
                app.retouchOnServer(asset, .erase(mask: mask))
                strokes = []
            } label: {
                Label("Erase", systemImage: "eraser").frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .disabled(strokes.isEmpty || running != nil || app.serverEdits["erase"] == nil)
            .accessibilityIdentifier("erase-painted")
            Text(
                app.serverEdits["erase"].map { _ in "Paint over what should go. The server fills it in." }
                    ?? "The server has no model for erasing. Install one in Settings › Photo Editing."
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal)
    }

    private var describeControls: some View {
        VStack(spacing: 10) {
            TextField("What should change? E.g. “make her dress yellow”", text: $request, axis: .vertical)
                .lineLimit(1...3)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("describe-text")
            HStack {
                Button {
                    guard let asset else { return }
                    let mask = strokes.isEmpty ? nil : maskPNG()
                    app.retouchOnServer(
                        asset, .prompt(request.trimmingCharacters(in: .whitespacesAndNewlines), mask: mask))
                    strokes = []
                } label: {
                    Label("Change", systemImage: "text.badge.checkmark").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .disabled(
                    request.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || running != nil
                        || app.serverEdits["prompt"] == nil
                )
                .accessibilityIdentifier("describe-change")
                if !strokes.isEmpty {
                    Button("Clear") { strokes = [] }
                }
            }
            Text(
                app.serverEdits["prompt"].map {
                    strokes.isEmpty
                        ? "With \($0) on the server. Paint on the photo to change only that part."
                        : "Only the painted part changes."
                }
                    ?? "The server has no model for this. Owners can install one in Settings › Photo Editing Models (it needs a strong computer)."
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal)
    }

    private var versionList: some View {
        List {
            Button {
                app.showVersion(assetId, nil)
            } label: {
                HStack {
                    Text("Original")
                    Spacer()
                    if asset?.versionId == nil { Image(systemName: "checkmark") }
                }
            }
            .accessibilityIdentifier("version-original")
            ForEach((asset?.versions ?? []).reversed()) { version in
                Button {
                    app.showVersion(assetId, version.id)
                } label: {
                    HStack {
                        VStack(alignment: .leading) {
                            Text(version.title)
                            Text(version.model).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        if asset?.versionId == version.id { Image(systemName: "checkmark") }
                    }
                }
                .swipeActions {
                    Button("Delete", role: .destructive) { app.removeVersion(assetId, version.id) }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }
}
