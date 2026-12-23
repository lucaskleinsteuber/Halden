import ActivityKit
import AppIntents
import HaldenUI
import SwiftUI
import WidgetKit

@main
struct HaldenWidgets: WidgetBundle {
    init() { FjordFonts.register() }

    var body: some Widget {
        UploadLiveActivity()
        HaldenCameraControl()
    }
}

/// "12 of 40 uploaded" on the Lock Screen and in the Dynamic Island.
struct UploadLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: UploadActivityAttributes.self) { context in
            UploadProgressView(state: context.state, server: context.attributes.serverName)
                .padding()
                .activityBackgroundTint(Color.fjord(.window))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    FjordIcon("arrow.up.circle.fill").font(.fjord(.section))
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text("\(context.state.done) of \(context.state.total)").font(.fjord(.caption).monospacedDigit())
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading) {
                        ProgressView(value: Double(context.state.done), total: Double(max(context.state.total, 1)))
                            .tint(Color.fjord(.accentText))
                        if let waiting = context.state.waiting {
                            Text(waiting).font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
                        }
                    }
                }
            } compactLeading: {
                FjordIcon("arrow.up.circle.fill")
            } compactTrailing: {
                Text("\(context.state.done)/\(context.state.total)").font(.fjord(.small).monospacedDigit())
            } minimal: {
                FjordIcon("arrow.up.circle.fill")
            }
        }
    }
}

struct UploadProgressView: View {
    let state: UploadActivityAttributes.ContentState
    let server: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                FjordIcon(state.done == state.total ? "checkmark.circle.fill" : "arrow.up.circle.fill")
                Text(state.done == state.total ? "All uploaded to \(server)" : "Uploading to \(server)")
                    .font(.fjord(.bodyEmphasis))
                Spacer()
                Text("\(state.done) of \(state.total)").font(.fjord(.caption).monospacedDigit())
            }
            ProgressView(value: Double(state.done), total: Double(max(state.total, 1)))
                .tint(Color.fjord(.accentText))
            if let waiting = state.waiting {
                Text(waiting).font(.fjord(.small)).foregroundStyle(.fjord(.textMuted))
            }
        }
    }
}

/// A control for Control Center, the Lock Screen and the Action button that opens Halden's
/// camera, without unlocking.
struct HaldenCameraControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "com.lucas.halden.ios.camera") {
            ControlWidgetButton(action: HaldenCameraIntent()) {
                Label("Halden", systemImage: "camera.aperture")
            }
        }
        .displayName("Halden Camera")
        .description("Opens Halden's camera, also on a locked iPhone.")
    }
}
