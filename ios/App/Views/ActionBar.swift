import HaldenUI
import SwiftUI

extension View {
    /// What can be done with the chosen photos: a flat bar at the bottom, in the window's colour,
    /// its buttons side by side in equal parts.
    func actionBar(_ shown: Bool = true, @ViewBuilder actions: () -> some View) -> some View {
        let actions = actions()
        return safeAreaInset(edge: .bottom, spacing: 0) {
            if shown {
                HStack(spacing: 0) { actions }
                    .buttonStyle(ActionBarButtonStyle())
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(alignment: .top) {
                        Rectangle().fill(.fjord(.line)).frame(height: 1)
                    }
                    .background(.fjord(.window), ignoresSafeAreaEdges: .bottom)
            }
        }
    }
}

private struct ActionBarButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.fjord(.body))
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .foregroundStyle(color(configuration.role))
            .opacity(configuration.isPressed ? 0.6 : 1)
            .frame(maxWidth: .infinity, minHeight: 48)
            .contentShape(.rect)
            .animation(FjordMotion.press, value: configuration.isPressed)
    }

    private func color(_ role: ButtonRole?) -> FjordStyle {
        if !isEnabled { return .fjord(.textMuted) }
        return role == .destructive ? .fjord(.dangerText) : .fjord(.accentText)
    }
}
