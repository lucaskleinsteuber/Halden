import HaldenKit
import HaldenUI
import SwiftUI

/// Retouching a photo: removing the background on this iPhone and choosing between the original
/// and the versions made. Every version is kept next to the untouched original and marked in its
/// file as edited with AI.
struct RetouchView: View {
    enum Tool: String, CaseIterable, Identifiable {
        case background = "Background"
        case versions = "Versions"
        var id: String { rawValue }
    }

    enum BackdropChoice: String, CaseIterable, Identifiable {
        case transparent = "None"
        case white = "White"
        case black = "Black"
        case blurred = "Blurred"
        var id: String { rawValue }

        var backdrop: Backdrop {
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
    private var asset: LocalAsset? { app.asset(assetId) }
    private var running: Bool { app.retouching.contains(assetId) }

    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                canvas
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if running {
                    ProgressView {
                        Text("Working…").font(.fjord(.small))
                    }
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
            .background(.fjord(.window))
            .fjordPage()
            .navigationTitle("Retouch")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.accessibilityIdentifier("retouch-done")
                }
                .sharedBackgroundVisibility(.hidden)
            }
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
            // No preview yet (offline): the thumbnail.
            picture = await app.pipeline.image(for: asset, pixels: 1024)?.cgImage
        }
    }

    // MARK: Picture

    @ViewBuilder private var canvas: some View {
        if let picture {
            Image(decorative: picture, scale: 1)
                .resizable()
                .scaledToFit()
                .padding(12)
        } else {
            ProgressView()
        }
    }

    // MARK: Controls

    @ViewBuilder private var controls: some View {
        switch tool {
        case .background: backgroundControls
        case .versions: versionList
        }
    }

    private var backgroundControls: some View {
        VStack(spacing: 14) {
            Picker("Behind the subject", selection: $backdrop) {
                ForEach(BackdropChoice.allCases) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("backdrop")
            Button {
                guard let asset else { return }
                app.removeBackgroundHere(asset, backdrop.backdrop)
            } label: {
                Label("Remove Background", fjordIcon: "person.and.background.dotted")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.fjord(.primary))
            .disabled(running)
            .accessibilityIdentifier("remove-background")
            Text("On this iPhone. The original stays; this becomes a version.")
                .font(.fjord(.small))
                .foregroundStyle(.fjord(.textMuted))
        }
        .padding(.horizontal)
    }

    private var versionList: some View {
        FjordForm {
            Button {
                app.showVersion(assetId, nil)
            } label: {
                HStack {
                    Text("Original")
                    Spacer()
                    if asset?.versionId == nil { FjordIcon("checkmark") }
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
                            Text(version.model).font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
                        }
                        Spacer()
                        if asset?.versionId == version.id { FjordIcon("checkmark") }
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
