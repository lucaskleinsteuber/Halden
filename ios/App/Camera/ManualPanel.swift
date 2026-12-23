import HaldenKit
import HaldenUI
import SwiftUI

/// What the camera is doing right now, also when it decides itself: shown on the manual panel.
struct CameraReadings: Equatable, Sendable {
    var shutter: Double?
    var iso: Double?
    var kelvin: Double?
    var tint: Double?
    var focus: Double?
}

/// The camera by hand, value by value: exposure compensation, ISO, shutter speed, white balance and
/// focus. Every value shows what the camera does now (blue once it is set by hand); the chosen one
/// is turned on the scale below, "Auto" gives it back to the camera.
struct ManualPanel: View {
    enum Value: String, CaseIterable, Identifiable {
        case exposureBias, iso, shutter, whiteBalance, focus
        var id: String { rawValue }

        var title: String {
            switch self {
            case .exposureBias: "Exposure"
            case .iso: "ISO"
            case .shutter: "Shutter"
            case .whiteBalance: "White"
            case .focus: "Focus"
            }
        }
    }

    let camera: CameraModel
    let ui: CameraScreenState

    private var state: CameraState { camera.backend.state }
    private var manual: ManualSettings { camera.manual }

    var body: some View {
        if let limits = state.manualLimits {
            let values = Value.allCases.filter { available($0, limits) }
            let chosen = values.contains(ui.manualValue) ? ui.manualValue : .iso
            VStack(spacing: 6) {
                HStack(spacing: 4) {
                    ForEach(values) { cell($0, chosen: $0 == chosen) }
                }
                .padding(.horizontal, -6)
                HStack(spacing: 10) {
                    scale(for: chosen, limits: limits)
                    Button {
                        change(chosen, to: nil)
                    } label: {
                        Text("Auto")
                            .font(.fjord(.caption))
                            .lineLimit(1)
                            .fixedSize()
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .fjordChoice(!isSet(chosen))
                    }
                    .buttonStyle(.fjordPlain)
                    .accessibilityLabel(isSet(chosen) ? "Back to automatic" : "Automatic")
                    .accessibilityIdentifier("manual-auto")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("manual-panel")
        }
    }

    private func available(_ value: Value, _ limits: ManualLimits) -> Bool {
        switch value {
        case .focus: limits.canFocus
        case .whiteBalance: limits.canSetWhiteBalance
        default: true
        }
    }

    private func isSet(_ value: Value) -> Bool {
        switch value {
        case .exposureBias: manual.exposureBias != 0
        case .iso: manual.iso != nil
        case .shutter: manual.shutter != nil
        case .whiteBalance: manual.whiteBalance != nil
        case .focus: manual.focus != nil
        }
    }

    /// The value alone, as it stands under its name.
    private func number(_ value: Value) -> String {
        let readings = camera.backend.readings
        switch value {
        case .exposureBias: return ManualText.bias(manual.exposureBias)
        case .iso: return (manual.iso ?? readings.iso).map { "\(Int($0.rounded()))" } ?? "–"
        case .shutter: return (manual.shutter ?? readings.shutter).map(ManualText.shutter) ?? "–"
        case .whiteBalance: return (manual.whiteBalance?.kelvin ?? readings.kelvin).map(ManualText.kelvin) ?? "–"
        case .focus: return (manual.focus ?? readings.focus).map { "\(Int(($0 * 100).rounded())) %" } ?? "–"
        }
    }

    /// EV only works while the camera chooses the exposure itself.
    private var biasDisabled: Bool { manual.exposureIsManual }

    private func cell(_ value: Value, chosen: Bool) -> some View {
        let set = isSet(value)
        return Button {
            ui.manualValue = value
        } label: {
            VStack(spacing: 1) {
                Text(value.title)
                    .font(.fjord(.small))
                    .foregroundStyle(chosen ? .fjord(.onAccent) : .fjord(.textMuted))
                Text(number(value))
                    .font(.fjord(.caption))
                    .monospacedDigit()
                    .foregroundStyle(chosen ? .fjord(.onAccent) : set ? .fjord(.accentText) : .fjord(.text))
            }
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .padding(.horizontal, 3)
            // All as wide as each other whatever the value, so the row never jumps.
            .frame(maxWidth: .infinity, minHeight: 50)
            .background { if chosen { Color.clear.fjordFill(.accent, .control) } }
            .opacity(value == .exposureBias && biasDisabled ? 0.45 : 1)
            .contentShape(.rect)
        }
        .buttonStyle(.fjordPlain)
        .accessibilityLabel("\(value.title) \(number(value))")
        .accessibilityValue(set ? "set" : "automatic")
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier("manual-\(value.rawValue)")
    }

    @ViewBuilder private func scale(for value: Value, limits: ManualLimits) -> some View {
        let readings = camera.backend.readings
        switch value {
        case .exposureBias where biasDisabled:
            Text("Works while ISO and shutter are automatic")
                .font(.fjord(.small))
                .foregroundStyle(.fjord(.textMuted))
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .accessibilityIdentifier("manual-ev-hint")
        case .exposureBias:
            // Thirds of a stop.
            let low = Int((max(limits.exposureBias.lowerBound, -3) * 3).rounded())
            let high = Int((min(limits.exposureBias.upperBound, 3) * 3).rounded())
            ruler(.exposureBias, count: high - low + 1, index: Int((manual.exposureBias * 3).rounded()) - low) {
                change(.exposureBias, to: Double($0 + low) / 3)
            }
        case .iso:
            stepped(.iso, limits.isoSteps, current: manual.iso ?? readings.iso)
        case .shutter:
            stepped(.shutter, limits.shutterSteps, current: manual.shutter ?? readings.shutter)
        case .whiteBalance:
            VStack(spacing: 0) {
                let low = limits.kelvin.lowerBound
                let kelvin = manual.whiteBalance?.kelvin ?? readings.kelvin ?? 5000
                ruler(
                    .whiteBalance, count: Int((limits.kelvin.upperBound - low) / 100) + 1,
                    index: Int(((kelvin - low) / 100).rounded()), major: 5
                ) { step in
                    change(.whiteBalance, to: low + Double(step) * 100)
                }
                FjordSlider(
                    "Tint, green to magenta",
                    value: Binding(
                        get: { manual.whiteBalance?.tint ?? 0 },
                        set: { tint in
                            camera.setManual { settings in
                                settings.whiteBalance = .init(
                                    kelvin: settings.whiteBalance?.kelvin ?? camera.backend.readings.kelvin ?? 5000,
                                    tint: tint)
                            }
                        }),
                    in: ManualLimits.whiteBalanceTint, origin: 0)
            }
        case .focus:
            ruler(
                .focus, count: 101, index: Int(((manual.focus ?? readings.focus ?? 0.5) * 100).rounded()), major: 10,
                editing: { ui.focusing = $0 }
            ) { step in
                change(.focus, to: Double(step) / 100)
            }
        }
    }

    private func ruler(
        _ value: Value, count: Int, index: Int, major: Int = 3, editing: @escaping (Bool) -> Void = { _ in },
        set: @escaping (Int) -> Void
    ) -> some View {
        CameraRuler(
            count: count, index: min(max(index, 0), count - 1), major: major, label: value.title,
            value: number(value), set: set, editing: editing
        )
        // Another value starts its own drag.
        .id(value)
    }

    /// A scale over fixed steps (ISO in thirds, the usual shutter speeds).
    private func stepped(_ value: Value, _ steps: [Double], current: Double?) -> some View {
        let index =
            current.flatMap { now in
                steps.indices.min { abs(log2(steps[$0] / now)) < abs(log2(steps[$1] / now)) }
            } ?? steps.count / 2
        return ruler(value, count: max(steps.count, 1), index: index) { step in
            if steps.indices.contains(step) { change(value, to: steps[step]) }
        }
    }

    private func change(_ value: Value, to number: Double?) {
        camera.setManual { settings in
            switch value {
            case .exposureBias: settings.exposureBias = number ?? 0
            case .iso: settings.iso = number
            case .shutter: settings.shutter = number
            case .focus: settings.focus = number
            case .whiteBalance:
                settings.whiteBalance = number.map { .init(kelvin: $0, tint: settings.whiteBalance?.tint ?? 0) }
            }
        }
    }
}
