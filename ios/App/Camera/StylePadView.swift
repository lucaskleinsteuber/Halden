import HaldenKit
import HaldenUI
import SwiftUI

/// The photographic styles with a pad for tone and colour and a slider for how strong they are.
/// Shared between the camera's panel and the photo editor (`EditView`).
struct StylePadView: View {
    @Binding var style: PhotographicStyle?
    var compact: Bool = true

    private var current: PhotographicStyle {
        style ?? PhotographicStyle()
    }

    var body: some View {
        VStack(spacing: 8) {
            // Preset picker strip
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(PhotographicStylePreset.allCases) { preset in
                        let selected = current.preset == preset
                        Button {
                            var next = current
                            next.preset = preset
                            if preset == .standard && abs(next.tone) < 0.005 && abs(next.color) < 0.005 {
                                style = nil
                            } else {
                                style = next
                            }
                        } label: {
                            Text(preset.title)
                                .font(.fjord(.caption))
                                .lineLimit(1)
                                .padding(.horizontal, 14)
                                .frame(minWidth: 44, minHeight: 44)
                                .fjordChoice(selected)
                        }
                        .buttonStyle(.fjordPlain)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                        .accessibilityIdentifier("style-preset-\(preset.rawValue)")
                    }
                }
                .padding(.horizontal, compact ? 14 : 0)
            }
            .frame(minHeight: 44)
            // The names may run to the panel's edge.
            .padding(.horizontal, compact ? -14 : 0)

            // 2D Tone / Color pad + Palette slider
            HStack(spacing: 12) {
                toneColorPad
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Tone \(signed(current.tone))")
                        Spacer()
                        // Black and white has no colour to turn up or down.
                        if !current.preset.isMonochrome {
                            Text("Colour \(signed(current.color))")
                        }
                    }
                    .font(.fjord(.small))
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .foregroundStyle(.fjord(.textMuted))
                    // Standard has no character of its own for the palette to scale.
                    if current.preset != .standard {
                        HStack(spacing: 6) {
                            Text("Strength")
                                .font(.fjord(.small))
                                .foregroundStyle(.fjord(.textMuted))
                            FjordSlider(
                                "Style palette",
                                value: Binding(
                                    get: { current.palette },
                                    set: { value in
                                        var next = current
                                        next.palette = value
                                        style = next.isDefault ? nil : next
                                    }),
                                in: 0...1
                            )
                            .accessibilityIdentifier("style-palette-slider")
                        }
                    }
                    Button {
                        style = nil
                    } label: {
                        Text("Reset style")
                            .font(.fjord(.caption))
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .fjordChoice(false)
                    }
                    .buttonStyle(.fjordPlain)
                    .disabled(current.isDefault)
                    .accessibilityIdentifier("style-reset")
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("style-pad")
    }

    private var toneColorPad: some View {
        let size: CGFloat = compact ? 92 : 112
        return GeometryReader { geo in
            let w = geo.size.width
            let h = geo.size.height
            let x = CGFloat((current.color + 1) / 2) * w
            let y = CGFloat((1 - current.tone) / 2) * h
            ZStack {
                Color.clear.fjordFill(.field, .artwork)
                // Subtle 3×3 grid inside pad
                Path { path in
                    for frac in [0.25, 0.5, 0.75] {
                        path.move(to: CGPoint(x: w * frac, y: 0))
                        path.addLine(to: CGPoint(x: w * frac, y: h))
                        path.move(to: CGPoint(x: 0, y: h * frac))
                        path.addLine(to: CGPoint(x: w, y: h * frac))
                    }
                }
                .stroke(.fjord(.line), lineWidth: 1)
                Circle()
                    .fill(.fjord(.accentText))
                    .overlay { Circle().strokeBorder(.white, lineWidth: 2) }
                    .frame(width: 20, height: 20)
                    .position(x: min(max(x, 10), w - 10), y: min(max(y, 10), h - 10))
            }
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        let color = min(max((value.location.x / w) * 2 - 1, -1), 1)
                        let tone = min(max(1 - (value.location.y / h) * 2, -1), 1)
                        var next = current
                        next.color = current.preset.isMonochrome ? 0 : (color * 20).rounded() / 20
                        next.tone = (tone * 20).rounded() / 20
                        style = next.isDefault ? nil : next
                    }
            )
        }
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel("Tone and colour pad")
        .accessibilityValue("Tone \(signed(current.tone)), colour \(signed(current.color))")
        .accessibilityIdentifier("style-tone-color-pad")
    }

    private func signed(_ value: Double) -> String {
        let pct = Int((value * 100).rounded())
        return pct > 0 ? "+\(pct)" : "\(pct)"
    }
}

/// The filters as small pictures, each showing the live picture (or the photo being edited) with
/// that filter, Original first; shared by the camera and the editor. Without a picture, plain
/// buttons with the names.
struct FilterStripView: View {
    @Binding var filter: PhotoFilter?
    /// A small picture to show each filter on (the camera's live picture, a few times a second).
    var sample: CGImage? = nil
    /// The style applied underneath, so the tiles look like the result.
    var style: PhotographicStyle? = nil
    /// Small pictures (with a placeholder until the first sample arrives) instead of names; the
    /// strip keeps one height either way, so nothing moves when the pictures come.
    var pictures = false
    @State private var tiles = FilterTiles()

    var body: some View {
        VStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    tile(nil, title: "Original", id: "filter-original")
                    ForEach(PhotoFilter.allCases) { item in
                        tile(item, title: item.title, id: "filter-\(item.rawValue)")
                    }
                }
                .padding(.horizontal, 14)
            }
        }
        .frame(height: pictures ? 90 : 44)
        .task(id: TileKey(sample: sample.map(ObjectIdentifier.init), style: style)) {
            await tiles.render(sample: sample, style: style)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("filter-strip")
    }

    private struct TileKey: Equatable {
        var sample: ObjectIdentifier?
        var style: PhotographicStyle?
    }

    @ViewBuilder private func tile(_ item: PhotoFilter?, title: String, id: String) -> some View {
        let selected = filter == item
        Button {
            filter = item
        } label: {
            if pictures {
                VStack(spacing: 5) {
                    ZStack {
                        Rectangle().fill(.fjord(.field))
                        if let image = tiles.images[item?.rawValue ?? "original"] {
                            Image(decorative: image, scale: 1).resizable().aspectRatio(contentMode: .fill)
                                .frame(width: 64, height: 64)
                                .allowsHitTesting(false)
                        }
                    }
                    .frame(width: 64, height: 64)
                    .fjordClip(.artwork)
                    .fjordRing(selected)
                    Text(title)
                        .font(.fjordFixed(13, emphasized: selected))
                        .lineLimit(1)
                        .fixedSize()
                        .foregroundStyle(selected ? .fjord(.accentText) : .fjord(.text))
                }
                .frame(minWidth: 64)
                .contentShape(.rect)
                .accessibilityElement(children: .ignore)
            } else {
                Text(title)
                    .font(.fjord(.caption))
                    .lineLimit(1)
                    .fixedSize()
                    .padding(.horizontal, 14)
                    .frame(minWidth: 44, minHeight: 44)
                    .fjordChoice(selected)
            }
        }
        .buttonStyle(.fjordPlain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}

/// Renders the filter tiles off the main thread whenever the sample changes.
@MainActor
@Observable
final class FilterTiles {
    private(set) var images: [String: CGImage] = [:]

    func render(sample: CGImage?, style: PhotographicStyle?) async {
        guard let sample else {
            images = [:]
            return
        }
        let rendered = await Task.detached(priority: .userInitiated) { () -> [String: CGImage] in
            let base = CIImage(cgImage: sample)
            let side = min(base.extent.width, base.extent.height)
            let square = base.cropped(
                to: CGRect(
                    x: base.extent.midX - side / 2, y: base.extent.midY - side / 2, width: side, height: side))
            var result: [String: CGImage] = [:]
            for item in [nil] + PhotoFilter.allCases.map(Optional.some) {
                let looked = LookRenderer.apply(style: style, filter: item, to: square).cropped(to: square.extent)
                if let image = ImagePipeline.editContext.createCGImage(looked, from: square.extent) {
                    result[item?.rawValue ?? "original"] = image
                }
            }
            return result
        }.value
        if !Task.isCancelled { images = rendered }
    }
}
