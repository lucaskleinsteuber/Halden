import HaldenUI
import SwiftUI

extension View {
    /// The title of a tab's first page: large and on the left, beside the page's buttons, with a
    /// quiet detail (how many photos there are).
    func mainTitle(_ title: String, detail: String? = nil) -> some View {
        navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                // In place of the title in the middle.
                ToolbarItem(placement: .principal) { Text(verbatim: "").accessibilityHidden(true) }
                ToolbarItem(placement: .topBarLeading) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        // Fixed sizes: a navigation bar doesn't grow with the text.
                        Text(title).font(.fjordFixed(28, emphasized: true)).foregroundStyle(.fjord(.text))
                        if let detail {
                            Text(detail).font(.fjordFixed(15)).foregroundStyle(.fjord(.textMuted))
                        }
                    }
                    .lineLimit(1)
                    .fixedSize()
                    // In line with the page below it.
                    .padding(.leading, 4)
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isHeader)
                }
                .sharedBackgroundVisibility(.hidden)
            }
    }
}
