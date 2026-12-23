import SwiftUI

// MARK: - Buttons

/// Buttons in Halden's look (docs/DESIGN.md › Buttons). At most one primary button per view.
public struct FjordButtonStyle: ButtonStyle {
    public enum Kind: Sendable { case primary, secondary, destructive, circle }
    let kind: Kind
    let fullWidth: Bool
    @Environment(\.isEnabled) private var enabled
    @Environment(\.fjordCorners) private var corners

    public init(_ kind: Kind = .secondary, fullWidth: Bool = false) {
        self.kind = kind
        self.fullWidth = fullWidth
    }

    #if os(macOS)
        private let height: CGFloat = 32
        private let inset: CGFloat = 14
    #else
        private let height: CGFloat = 46
        private let inset: CGFloat = 18
    #endif

    public func makeBody(configuration: Configuration) -> some View {
        let shape = kind == .circle ? AnyShape(Circle()) : AnyShape(.rect(cornerRadius: corners.control))
        configuration.label
            .font(.fjord(.bodyEmphasis))
            .multilineTextAlignment(.center)
            .padding(.horizontal, kind == .circle ? 0 : inset)
            .padding(.vertical, kind == .circle ? 0 : 6)
            .frame(maxWidth: fullWidth ? .infinity : nil)
            .frame(width: kind == .circle ? 48 : nil)
            .frame(minHeight: kind == .circle ? 48 : height)
            .foregroundStyle(foreground)
            .background(background, in: shape)
            .overlay {
                if kind == .secondary {
                    RoundedRectangle(cornerRadius: corners.control).strokeBorder(.fjord(.line), lineWidth: 1)
                }
            }
            .contentShape(shape)
            .opacity(!enabled ? 0.45 : configuration.isPressed ? 0.85 : 1)
            .animation(FjordMotion.press, value: configuration.isPressed)
    }

    private var foreground: FjordStyle {
        switch kind {
        case .primary: .fjord(.onAccent)
        case .secondary, .circle: .fjord(.text)
        case .destructive: .fjord(.onAccent)
        }
    }

    private var background: FjordStyle {
        switch kind {
        case .primary: .fjord(.accent)
        case .secondary, .circle: .fjord(.field)
        case .destructive: .fjord(.danger)
        }
    }
}

/// Only dims while pressed: for rows, pictures and icon buttons.
public struct FjordPressStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(.rect)
            .opacity(!enabled ? 0.45 : configuration.isPressed ? 0.6 : 1)
            .animation(FjordMotion.press, value: configuration.isPressed)
    }
}

extension ButtonStyle where Self == FjordButtonStyle {
    public static func fjord(_ kind: FjordButtonStyle.Kind = .secondary, fullWidth: Bool = false) -> FjordButtonStyle {
        FjordButtonStyle(kind, fullWidth: fullWidth)
    }
}

extension ButtonStyle where Self == FjordPressStyle {
    public static var fjordPlain: FjordPressStyle { FjordPressStyle() }
}

// MARK: - Switch

/// The on/off switch: a flat pill with a white knob. VoiceOver still finds an ordinary switch.
public struct FjordToggleStyle: ToggleStyle {
    @Environment(\.isEnabled) private var enabled
    public init() {}

    #if os(macOS)
        private let size = CGSize(width: 40, height: 24)
    #else
        private let size = CGSize(width: 48, height: 28)
    #endif

    public func makeBody(configuration: Configuration) -> some View {
        Button {
            configuration.isOn.toggle()
        } label: {
            HStack(spacing: 16) {
                configuration.label.frame(maxWidth: .infinity, alignment: .leading)
                Capsule()
                    .fill(configuration.isOn ? .fjord(.accent) : .fjord(.controlOff))
                    .frame(width: size.width, height: size.height)
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Circle().fill(.white).padding(3)
                    }
                    .animation(FjordMotion.quick, value: configuration.isOn)
            }
            .contentShape(.rect)
        }
        .buttonStyle(FjordRowPress())
        .opacity(enabled ? 1 : 0.45)
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }
        }
    }
}

/// A row that switches something must not dim its own text while pressed.
private struct FjordRowPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { configuration.label }
}

extension ToggleStyle where Self == FjordToggleStyle {
    public static var fjord: FjordToggleStyle { FjordToggleStyle() }
}

// MARK: - Segmented choice

/// A choice between a few words: a `field` track, the chosen word filled with the accent. When the
/// words don't fit next to each other (large text), they stack.
public struct FjordSegmented<Value: Hashable>: View {
    let options: [Value]
    @Binding var selection: Value
    let title: (Value) -> String
    let fullWidth: Bool
    @Environment(\.fjordCorners) private var corners

    /// `fullWidth`: as wide as there is room, in equal parts.
    public init(
        _ options: [Value], selection: Binding<Value>, fullWidth: Bool = false, title: @escaping (Value) -> String
    ) {
        self.options = options
        self.fullWidth = fullWidth
        _selection = selection
        self.title = title
    }

    public var body: some View {
        let track = RoundedRectangle(cornerRadius: corners.control == 0 ? 0 : corners.control + 2)
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 0) { segments(expand: fullWidth) }
            VStack(spacing: 0) { segments(expand: true) }
        }
        .padding(2)
        .background(.fjord(.field), in: track)
        .overlay { track.strokeBorder(.fjord(.line), lineWidth: 1).allowsHitTesting(false) }
        .animation(FjordMotion.quick, value: selection)
    }

    private func segments(expand: Bool) -> some View {
        ForEach(options, id: \.self) { option in
            let chosen = option == selection
            Button {
                selection = option
            } label: {
                Text(title(option))
                    .font(.fjord(chosen ? .captionEmphasis : .caption))
                    .lineLimit(1)
                    .foregroundStyle(chosen ? .fjord(.onAccent) : .fjord(.textMuted))
                    .padding(.horizontal, 14)
                    .frame(maxWidth: expand ? .infinity : nil, minHeight: segmentHeight)
                    .background {
                        if chosen { RoundedRectangle(cornerRadius: corners.control).fill(.fjord(.accent)) }
                    }
                    .contentShape(.rect)
            }
            .buttonStyle(.fjordPlain)
            .accessibilityAddTraits(chosen ? .isSelected : [])
        }
    }

    #if os(macOS)
        private var segmentHeight: CGFloat { 26 }
    #else
        private var segmentHeight: CGFloat { 40 }
    #endif
}

// MARK: - Slider

/// A thin slider. `origin` is where the filled part starts: the middle for values that go both ways.
public struct FjordSlider<Value: BinaryFloatingPoint>: View where Value.Stride: BinaryFloatingPoint {
    @Binding var value: Value
    let range: ClosedRange<Value>
    let step: Value?
    let origin: Value
    let label: String
    let onEditing: (Bool) -> Void
    @State private var editing = false
    @Environment(\.isEnabled) private var enabled

    /// `label`: what VoiceOver calls it. Without one the slider would not exist for VoiceOver.
    public init(
        _ label: String, value: Binding<Value>, in range: ClosedRange<Value>, step: Value? = nil,
        origin: Value? = nil, onEditingChanged onEditing: @escaping (Bool) -> Void = { _ in }
    ) {
        self.label = label
        _value = value
        self.range = range
        self.step = step
        self.origin = origin ?? range.lowerBound
        self.onEditing = onEditing
    }

    #if os(macOS)
        private static var knob: CGFloat { 18 }
        private static var height: CGFloat { 24 }
    #else
        private static var knob: CGFloat { 24 }
        private static var height: CGFloat { 44 }
    #endif

    public var body: some View {
        GeometryReader { geometry in
            let travel = max(1, geometry.size.width - Self.knob)
            let here = Self.fraction(of: value, in: range) * travel + Self.knob / 2
            let start =
                origin == range.lowerBound ? 0 : Self.fraction(of: origin, in: range) * travel + Self.knob / 2
            ZStack(alignment: .leading) {
                Capsule().fill(.fjord(.controlOff)).opacity(0.45).frame(height: 4)
                Capsule().fill(.fjord(.accentText))
                    .frame(width: abs(here - start), height: 4)
                    .offset(x: min(here, start))
                Circle().fill(.white)
                    .overlay { Circle().strokeBorder(.fjord(.line), lineWidth: 1) }
                    .frame(width: Self.knob, height: Self.knob)
                    .offset(x: here - Self.knob / 2)
            }
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { drag in
                        if !editing {
                            editing = true
                            onEditing(true)
                        }
                        let moved = Self.value(at: (drag.location.x - Self.knob / 2) / travel, in: range, step: step)
                        if moved != value { value = moved }
                    }
                    .onEnded { _ in
                        editing = false
                        onEditing(false)
                    })
        }
        .frame(height: Self.height)
        .opacity(enabled ? 1 : 0.45)
        .accessibilityRepresentation {
            Slider(value: $value, in: range, onEditingChanged: onEditing) { Text(label) }
        }
    }

    nonisolated static func fraction(of value: Value, in range: ClosedRange<Value>) -> CGFloat {
        let width = range.upperBound - range.lowerBound
        guard width > 0 else { return 0 }
        return min(1, max(0, CGFloat((value - range.lowerBound) / width)))
    }

    nonisolated static func value(at fraction: CGFloat, in range: ClosedRange<Value>, step: Value?) -> Value {
        var moved = range.lowerBound + Value(min(1, max(0, fraction))) * (range.upperBound - range.lowerBound)
        if let step, step > 0 {
            moved = range.lowerBound + ((moved - range.lowerBound) / step).rounded() * step
        }
        return min(range.upperBound, max(range.lowerBound, moved))
    }
}

// MARK: - Rows

/// A row that leads somewhere or tells a value: icon, name, a quiet line below, a value at the end.
public struct FjordRow: View {
    let icon: String?
    let title: String
    let detail: String?
    let value: String?
    let leadsOn: Bool

    public init(
        _ title: String, icon: String? = nil, detail: String? = nil, value: String? = nil, leadsOn: Bool = false
    ) {
        (self.icon, self.title, self.detail, self.value, self.leadsOn) = (icon, title, detail, value, leadsOn)
    }

    public var body: some View {
        HStack(spacing: 14) {
            if let icon { FjordIcon(icon, size: 22).foregroundStyle(.fjord(.textMuted)) }
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.fjord(.body)).foregroundStyle(.fjord(.text))
                if let detail { Text(detail).font(.fjord(.caption)).foregroundStyle(.fjord(.textMuted)) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let value { Text(value).font(.fjord(.caption)).foregroundStyle(.fjord(.textMuted)) }
            if leadsOn { FjordIcon("chevronRight", size: 16).foregroundStyle(.fjord(.textMuted)) }
        }
        .frame(minHeight: 44)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

/// The name of a setting with the sentence that explains it, as a label for a toggle or above a
/// control. Every setting has such a sentence.
public struct FjordSettingLabel: View {
    let title: String
    let explanation: String

    public init(_ title: String, _ explanation: String) {
        self.title = title
        self.explanation = explanation
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.fjord(.body)).foregroundStyle(.fjord(.text))
            Text(explanation).font(.fjord(.caption)).foregroundStyle(.fjord(.textMuted))
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// A heading above a group of rows: ordinary words, never capitals.
public struct FjordHeading: View {
    let title: String
    public init(_ title: String) { self.title = title }
    public var body: some View {
        Text(title)
            .font(.fjord(.section))
            .foregroundStyle(.fjord(.text))
            .textCase(nil)
            .accessibilityAddTraits(.isHeader)
    }
}

extension View {
    /// A list or form as flat rows on the window with 1 px lines between them, no boxes.
    public func fjordList() -> some View {
        listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(.fjord(.window))
            .toggleStyle(.fjord)
    }

    /// For the rows inside such a list.
    public func fjordListRows() -> some View {
        listRowBackground(Color.clear)
            #if !os(watchOS)
                .listRowSeparatorTint(Color.fjord(.line))
            #endif
    }

    /// A floating panel: window colour, a line around it, the panel's corners. No shadow.
    public func fjordPanel() -> some View { modifier(FjordPanel()) }
}

private struct FjordPanel: ViewModifier {
    @Environment(\.fjordCorners) private var corners
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: corners.panel)
        content
            .background(.fjord(.window), in: shape)
            .overlay { shape.strokeBorder(.fjord(.line), lineWidth: 1).allowsHitTesting(false) }
    }
}

// MARK: - Pages

/// A page of settings or details: flat rows on the window, 1 px lines, no boxes.
public struct FjordForm<Content: View>: View {
    let content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }

    public var body: some View {
        List {
            Group { content }.fjordListRows()
        }
        #if os(iOS)
            .listStyle(.grouped)
        #else
            .listStyle(.plain)
        #endif
        .scrollContentBackground(.hidden)
        .background(.fjord(.window))
        .toggleStyle(.fjord)
    }
}

/// The name of a group of settings, quieter than the settings themselves.
public struct FjordGroupHeading: View {
    let title: String
    public init(_ title: String) { self.title = title }
    public var body: some View {
        Text(title)
            .font(.fjord(.captionEmphasis))
            .foregroundStyle(.fjord(.textMuted))
            .textCase(nil)
    }
}

/// The explanation below a group of settings.
public struct FjordNote<Content: View>: View {
    let content: Content
    public init(@ViewBuilder content: () -> Content) { self.content = content() }
    public var body: some View {
        VStack(alignment: .leading, spacing: 4) { content }
            .font(.fjord(.caption))
            .foregroundStyle(.fjord(.textMuted))
    }
}

/// A page with nothing on it: what is missing, what to do, and at most one button.
public struct FjordEmpty<Actions: View>: View {
    let title: String
    let icon: String
    let explanation: String?
    let actions: Actions

    public init(_ title: String, icon: String, explanation: String? = nil, @ViewBuilder actions: () -> Actions) {
        (self.title, self.icon, self.explanation) = (title, icon, explanation)
        self.actions = actions()
    }

    public var body: some View {
        VStack(spacing: 8) {
            FjordIcon(icon, size: 36).foregroundStyle(.fjord(.textMuted)).padding(.bottom, 4)
            Text(title).font(.fjord(.section)).foregroundStyle(.fjord(.text))
            if let explanation {
                Text(explanation).font(.fjord(.caption)).foregroundStyle(.fjord(.textMuted))
            }
            actions.padding(.top, 8)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: 320)
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
    }
}

extension FjordEmpty where Actions == EmptyView {
    public init(_ title: String, icon: String, explanation: String? = nil) {
        self.init(title, icon: icon, explanation: explanation) { EmptyView() }
    }
}

extension Button where Label == SwiftUI.Label<Text, FjordIcon> {
    /// A button with a Halden icon. In menus use `systemImage:`, the system draws those.
    public init(_ title: String, fjordIcon: String, role: ButtonRole? = nil, action: @escaping @MainActor () -> Void) {
        self.init(role: role, action: action) { SwiftUI.Label(title, fjordIcon: fjordIcon) }
    }
}

/// The mark on a photo that can be chosen: a ring, or a check on the accent when it is chosen.
public struct FjordCheck: View {
    let chosen: Bool
    public init(_ chosen: Bool) { self.chosen = chosen }
    public var body: some View {
        ZStack {
            if chosen {
                Circle().fill(.fjord(.accent))
                FjordIcon("check", size: 14).foregroundStyle(.fjord(.onAccent))
            } else {
                Circle().fill(.fjord(.scrim)).opacity(0.35)
            }
            Circle().strokeBorder(.white, lineWidth: 1.5)
        }
        .frame(width: 24, height: 24)
        .accessibilityHidden(true)
    }
}

// MARK: - Shapes that follow the Corners setting

public enum FjordShapeRole: Sendable { case panel, artwork, control }

extension FjordCorners {
    public func radius(_ role: FjordShapeRole) -> CGFloat {
        switch role {
        case .panel: panel
        case .artwork: artwork
        case .control: control
        }
    }
}

private struct FjordClip: ViewModifier {
    let role: FjordShapeRole
    @Environment(\.fjordCorners) private var corners
    func body(content: Content) -> some View { content.clipShape(.rect(cornerRadius: corners.radius(role))) }
}

private struct FjordFill: ViewModifier {
    let token: FjordToken
    let role: FjordShapeRole
    @Environment(\.fjordCorners) private var corners
    func body(content: Content) -> some View {
        content.background(.fjord(token), in: .rect(cornerRadius: corners.radius(role)))
    }
}

private struct FjordRing: ViewModifier {
    let shown: Bool
    let role: FjordShapeRole
    @Environment(\.fjordCorners) private var corners
    func body(content: Content) -> some View {
        content.overlay {
            if shown {
                RoundedRectangle(cornerRadius: corners.radius(role))
                    .strokeBorder(.fjord(.accentText), lineWidth: 2.5)
                    .allowsHitTesting(false)
            }
        }
    }
}

private struct FjordChoice: ViewModifier {
    let chosen: Bool
    @Environment(\.fjordCorners) private var corners
    func body(content: Content) -> some View {
        content
            .foregroundStyle(chosen ? .fjord(.onAccent) : .fjord(.text))
            .background(chosen ? .fjord(.accent) : .fjord(.field), in: .rect(cornerRadius: corners.control))
            .contentShape(.rect)
    }
}

extension View {
    /// Cuts a view to the corners its kind has.
    public func fjordClip(_ role: FjordShapeRole) -> some View { modifier(FjordClip(role: role)) }

    /// A surface behind a view, with the corners its kind has.
    public func fjordFill(_ token: FjordToken, _ role: FjordShapeRole) -> some View {
        modifier(FjordFill(token: token, role: role))
    }

    /// The outline around the picture that is looked at or chosen.
    public func fjordRing(_ shown: Bool, _ role: FjordShapeRole = .artwork) -> some View {
        modifier(FjordRing(shown: shown, role: role))
    }

    /// One of several things to choose from: filled with the accent when it is the chosen one.
    public func fjordChoice(_ chosen: Bool) -> some View { modifier(FjordChoice(chosen: chosen)) }
}

extension View {
    /// A screen of the app: the window's colour behind it and behind its bars, also in a sheet.
    public func fjordPage() -> some View {
        #if os(iOS)
            containerBackground(.fjord(.window), for: .navigation)
                .presentationBackground(.fjord(.window))
                .toolbarBackground(.fjord(.window), for: .navigationBar, .bottomBar)
                .toolbarBackgroundVisibility(.visible, for: .navigationBar)
                .modifier(FjordBackButton())
        #else
            background(.fjord(.window))
        #endif
    }
}
