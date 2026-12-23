import SwiftUI

/// Things of different widths side by side, on as many lines as they need.
public struct FjordFlow: Layout {
    let spacing: CGFloat

    public init(spacing: CGFloat = 8) { self.spacing = spacing }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let frames = Self.frames(of: subviews.map { size(of: $0, within: width) }, within: width, spacing: spacing)
        return CGSize(width: frames.map(\.maxX).max() ?? 0, height: frames.map(\.maxY).max() ?? 0)
    }

    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let sizes = subviews.map { size(of: $0, within: bounds.width) }
        for (subview, frame) in zip(subviews, Self.frames(of: sizes, within: bounds.width, spacing: spacing)) {
            subview.place(
                at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                proposal: ProposedViewSize(frame.size))
        }
    }

    /// As wide as it wants to be, but never wider than a line.
    private func size(of subview: LayoutSubview, within width: CGFloat) -> CGSize {
        let ideal = subview.sizeThatFits(.unspecified)
        return ideal.width <= width ? ideal : subview.sizeThatFits(ProposedViewSize(width: width, height: nil))
    }

    static func frames(of sizes: [CGSize], within width: CGFloat, spacing: CGFloat) -> [CGRect] {
        var frames: [CGRect] = []
        var (x, y, line): (CGFloat, CGFloat, CGFloat) = (0, 0, 0)
        for size in sizes {
            if x > 0, x + size.width > width {
                (x, y, line) = (0, y + line + spacing, 0)
            }
            frames.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
            x += size.width + spacing
            line = max(line, size.height)
        }
        return frames
    }
}
