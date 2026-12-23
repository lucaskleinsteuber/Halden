import HaldenUI
import SwiftUI

// What the parts of the camera screen are made of (docs/DESIGN.md › Camera).

extension Color {
    /// Behind what lies on the picture: dark enough to read white text on any picture.
    static let cameraShade = Color.fjord(.camera).opacity(0.62)
}

extension View {
    /// The panel of the open control: over the picture, above the lens buttons. One at a time.
    func cameraPanel() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity)
            .fjordPanel()
            .padding(.horizontal, 12)
    }

    /// A short message on the picture.
    func cameraBadge() -> some View {
        font(.fjord(.smallEmphasis))
            .lineLimit(2)
            .multilineTextAlignment(.center)
            .foregroundStyle(.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(Color.cameraShade, in: .capsule)
    }
}

/// A slider in a camera panel: its name and value above it.
struct CameraSlider<Value: BinaryFloatingPoint>: View where Value.Stride: BinaryFloatingPoint {
    let title: String
    let text: String
    @Binding var value: Value
    let range: ClosedRange<Value>
    var step: Value?
    var origin: Value?
    /// What VoiceOver calls it.
    let label: String
    let id: String

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(title).foregroundStyle(.fjord(.text))
                Spacer(minLength: 8)
                Text(text).monospacedDigit().foregroundStyle(.fjord(.textMuted))
            }
            .font(.fjord(.caption))
            .accessibilityHidden(true)
            FjordSlider(label, value: $value, in: range, step: step, origin: origin)
                .accessibilityIdentifier(id)
        }
    }
}

/// A scale that moves under a fixed mark, like the ring on a lens: for values with many steps.
struct CameraRuler: View {
    let count: Int
    let index: Int
    /// Every how many steps a longer line stands.
    var major = 3
    let label: String
    let value: String
    let set: (Int) -> Void
    var editing: (Bool) -> Void = { _ in }

    @State private var start: Int?
    private static let spacing: CGFloat = 11

    var body: some View {
        Canvas { context, size in
            let middle = size.width / 2
            for step in 0..<count {
                let x = middle + CGFloat(step - index) * Self.spacing
                guard x > -2, x < size.width + 2 else { continue }
                let long = step % major == 0
                var line = Path()
                line.move(to: CGPoint(x: x, y: long ? 10 : 18))
                line.addLine(to: CGPoint(x: x, y: 34))
                context.stroke(line, with: .color(.white.opacity(long ? 0.9 : 0.45)), lineWidth: long ? 1.5 : 1)
            }
        }
        .overlay {
            Capsule().fill(.fjord(.accentText)).frame(width: 3, height: 34)
        }
        .frame(height: 44)
        .contentShape(.rect)
        .gesture(
            DragGesture(minimumDistance: 2)
                .onChanged { drag in
                    if start == nil {
                        start = index
                        editing(true)
                    }
                    let moved = (start ?? index) - Int((drag.translation.width / Self.spacing).rounded())
                    let step = min(max(moved, 0), count - 1)
                    if step != index { set(step) }
                }
                .onEnded { _ in
                    start = nil
                    editing(false)
                }
        )
        .sensoryFeedback(.selection, trigger: index) { _, _ in start != nil }
        .accessibilityElement()
        .accessibilityLabel(label)
        .accessibilityValue(value)
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: set(min(index + 1, count - 1))
            case .decrement: set(max(index - 1, 0))
            @unknown default: break
            }
        }
        .accessibilityIdentifier("manual-ruler")
    }
}
