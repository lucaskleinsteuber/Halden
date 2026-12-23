import GRDB
import HaldenKit
import HaldenUI
import SwiftUI

/// Everything that hasn't reached the server yet: how far each upload is, what went wrong, and a
/// way to try again.
struct UploadsView: View {
    @Environment(AppModel.self) private var app
    @State private var items: [UploadItem] = []
    @State private var observation: AnyDatabaseCancellable?

    var body: some View {
        FjordForm {
            Section {
                let summary = app.uploadSummary
                LabeledContent("This round", value: "\(summary.done) of \(summary.total) uploaded")
                    .accessibilityIdentifier("upload-round")
                if summary.bytesTotal > 0 {
                    ProgressView(value: Double(summary.bytesSent), total: Double(summary.bytesTotal))
                }
                if let reason = app.uploadsWaitBecause {
                    Label(reason, fjordIcon: "pause.circle").foregroundStyle(.fjord(.warningText))
                        .accessibilityIdentifier("uploads-wait")
                } else if !app.reachable && !items.isEmpty {
                    Label("The server can't be reached right now.", fjordIcon: "wifi.exclamationmark")
                        .foregroundStyle(.fjord(.warningText))
                }
            }
            if let backup = app.backup, backup.onlyOneCopy {
                Section {
                    Label(
                        "Only one copy on the server: if its disk breaks, photos only there are gone.",
                        fjordIcon: "exclamationmark.triangle.fill"
                    )
                    .foregroundStyle(.fjord(.warningText))
                }
            }
            Section {
                ForEach(items, id: \.key) { item in
                    UploadRow(item: item) {
                        try? Uploader.retry(item.assetId, database: app.database)
                        app.refresh()
                    }
                }
            } header: {
                FjordGroupHeading(items.isEmpty ? "Everything is on the server" : "Waiting")
            }
        }
        .fjordPage()
        .navigationTitle("Uploads")
        .refreshable { app.refresh() }
        .onAppear(perform: watch)
        .onDisappear { observation = nil }
    }

    private func watch() {
        observation =
            ValueObservation
            .tracking { db in try UploadItem.filter(sql: "state <> 'done'").order(sql: "createdAt").fetchAll(db) }
            .start(in: app.database.writer, scheduling: .async(onQueue: .main)) { _ in
            } onChange: { found in
                MainActor.assumeIsolated { items = found }
            }
    }
}

private struct UploadRow: View {
    let item: UploadItem
    let retry: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                FjordIcon(item.mimeType.hasPrefix("video/") ? "video" : "photo")
                Text(
                    item.metadata?.takenAt.map { Date(timeIntervalSince1970: Double($0) / 1000) } ?? .now, style: .date)
                Spacer()
                Text(ByteCountFormatter.string(fromByteCount: item.size, countStyle: .file))
                    .foregroundStyle(.fjord(.textMuted))
            }
            ProgressView(value: Double(item.sent), total: Double(max(item.size, 1)))
            Text(stateText).font(.fjord(.small)).foregroundStyle(
                item.state == "failed" ? .fjord(.dangerText) : .fjord(.textMuted))
            if let error = item.lastError {
                Text(error).font(.fjord(.small)).foregroundStyle(.fjord(.dangerText)).lineLimit(3)
            }
            if item.state == "failed" || item.attempts > 0 {
                Button("Try again", action: retry)
                    .font(.fjord(.small))
                    .buttonStyle(.fjord(.secondary))
                    .accessibilityIdentifier("retry-\(item.assetId)")
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var stateText: String {
        switch item.state {
        case "waiting": item.attempts > 0 ? "Waiting to try again (\(item.attempts) tries so far)" : "Waiting"
        case "sending": "Uploading"
        case "thumbnails": "On the server; sending its thumbnail"
        case "failed": "The server didn't take it"
        default: item.state
        }
    }
}
