import HaldenKit
import HaldenUI
import SwiftUI

/// Settings › Faces and Search (owners): what the server suggests for its hardware, what is
/// installed, downloads with their progress, removing models, and how far search is.
struct ModelsView: View {
    @Environment(AppModel.self) private var app
    @State private var overview: ModelOverview?
    @State private var search: SearchStatus?
    @State private var problem: String?

    var body: some View {
        FjordForm {
            if let overview {
                if let hardware = overview.hardware {
                    Section {
                        LabeledContent("Memory", value: Self.size(hardware.memoryBytes))
                        LabeledContent(
                            "Graphics card",
                            value: hardware.gpu.map { "\($0.name), \(Self.size($0.memoryBytes))" } ?? "None")
                        if let used = overview.usedBytes {
                            LabeledContent("Models use", value: Self.size(used))
                        }
                    } header: {
                        FjordGroupHeading("This server")
                    }
                }
                ForEach(["faces", "search", "text"], id: \.self) { task in
                    Section {
                        ForEach((overview.suggested ?? []).filter { $0.task == task }) { model in
                            row(model)
                        }
                    } header: {
                        FjordGroupHeading(Self.title(task))
                    } footer: {
                        FjordNote {
                            VStack(alignment: .leading, spacing: 2) {
                                if let using = overview.tasks.first(where: { $0.task == task })?.modelName {
                                    Text("In use: \(using)")
                                }
                                // How far the server is with making this account's photos searchable.
                                if task == "search", let line = search?.progressLine {
                                    Text(line).accessibilityIdentifier("models-search-progress")
                                }
                            }
                        }
                    }
                }
            } else if problem == nil {
                ProgressView()
            }
        }
        .fjordPage()
        .navigationTitle("Faces and Search")
        .overlay {
            if let problem {
                FjordEmpty(
                    "Not available", icon: "exclamationmark.triangle", explanation: problem)
            }
        }
        .task {
            // Downloads are followed while the page is open.
            while !Task.isCancelled {
                await load()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    @ViewBuilder private func row(_ model: ModelOverview.Suggested) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(model.name).font(.fjord(.bodyEmphasis))
                Spacer()
                Text(Self.size(model.bytes)).font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
            }
            Text(model.about).font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
            HStack(spacing: 8) {
                Text(model.license + (model.commercialUse ? "" : " · not for commercial use"))
                    .font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
                Spacer()
                if model.installed {
                    Label("Installed", fjordIcon: "checkmark.circle.fill").font(.fjord(.small)).foregroundStyle(
                        .fjord(.accentText))
                    if !model.builtin {
                        Button("Remove", role: .destructive) { act { try await $0.removeModel(model.id) } }
                            .foregroundStyle(.fjord(.dangerText))
                            .font(.fjord(.small))
                    }
                } else if let progress = model.progress, progress.error == nil {
                    ProgressView(value: Double(progress.doneBytes), total: Double(max(progress.totalBytes, 1)))
                        .frame(width: 90)
                } else {
                    Text(Self.fit(model.fit)).font(.fjord(.small)).foregroundStyle(
                        model.fit == "tooBig" ? .fjord(.dangerText) : .fjord(.textMuted))
                    Button("Install") { act { try await $0.installModel(model.id) } }
                        .font(.fjord(.small))
                        .disabled(model.fit == "tooBig")
                        .accessibilityIdentifier("install-\(model.id)")
                }
            }
            if let error = model.progress?.error {
                Text(error).font(.fjord(.small)).foregroundStyle(.fjord(.dangerText))
            }
        }
        .padding(.vertical, 2)
    }

    private func load() async {
        guard let client = app.apiClient else {
            problem = "Not connected to the server."
            return
        }
        do {
            overview = try await client.modelOverview()
            search = try? await client.searchStatus()
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }

    private func act(_ change: @escaping (APIClient) async throws -> Void) {
        guard let client = app.apiClient else { return }
        Task {
            do { try await change(client) } catch { problem = error.localizedDescription }
            await load()
        }
    }

    static func title(_ task: String) -> String {
        switch task {
        case "search": "Searching in plain words"
        case "text": "Reading text in photos"
        default: "Faces and people"
        }
    }

    static func fit(_ fit: String) -> String {
        switch fit {
        case "good": "Fits"
        default: "Too big here"
        }
    }

    static func size(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }
}
