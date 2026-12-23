import HaldenKit
import HaldenUI
import SwiftUI

/// The camera's controls: opened by the top-bar chevron or by swiping up over the modes, their row
/// takes the modes' place; the details of the chosen control (a slider, the styles, the manual
/// values) lie in one panel over the picture, above the lens buttons. Only what this iPhone can do
/// is offered.
struct CameraDrawer: View {
    enum Part {
        /// The row of controls, where the modes were.
        case chips
        /// The chosen control's details, over the picture.
        case detail
    }

    enum Panel: Hashable {
        case manual, night, aperture, lighting, style, filter, exposure, aspectRatio, timer, resolution, videoFrameRate,
            proVideoFormat, cinematicAperture, scopes, timeLapseInterval
    }

    let camera: CameraModel
    let settings: AppSettings
    let update: ((inout AppSettings) -> Void) -> Void
    let ui: CameraScreenState
    var part = Part.chips

    private var expanded: Panel? { ui.drawerPanel }

    private var state: CameraState { camera.backend.state }
    private var topBar: [TopBarControl] { CameraControls.sanitizedTopBar(settings.topBarControls) }

    var body: some View {
        switch part {
        case .detail:
            if let expanded {
                detailBar(for: expanded)
            }
        case .chips:
            chips
        }
    }

    private var chips: some View {
        VStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    if camera.mode == .photo {
                        photoButtons
                    } else if camera.mode == .portrait {
                        portraitButtons
                    } else if camera.mode == .cinematic {
                        cinematicButtons
                    } else if camera.mode == .video {
                        videoButtons
                    } else if camera.mode == .spatial {
                        audioAndScopeChips
                    } else if camera.mode == .slowMotion {
                        slowMotionButtons
                    } else if camera.mode == .timeLapse {
                        timeLapseButtons
                    }
                    manualChip
                }
                .padding(.horizontal, 12)
            }
            .frame(height: 44)
            // The row fades out at the edges, so a cut-off control reads as "scroll for more".
            .mask(
                LinearGradient(
                    stops: [
                        .init(color: .clear, location: 0), .init(color: .black, location: 0.04),
                        .init(color: .black, location: 0.96), .init(color: .clear, location: 1),
                    ], startPoint: .leading, endPoint: .trailing)
            )
            .accessibilityIdentifier("camera-drawer-chips")
        }
        .animation(FjordMotion.quick, value: expanded)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera-drawer")
    }

    // MARK: Photo controls

    @ViewBuilder private var photoButtons: some View {
        // Flash: Auto / On / Off (when it isn't in the top bar already)
        if !topBar.contains(.flash) {
            flashChip
        }

        // Live Photo
        if state.canLive && !topBar.contains(.live) {
            liveChip
        }

        photoLookAndExposureChips
    }

    /// ISO, shutter, white balance and focus by hand.
    @ViewBuilder private var manualChip: some View {
        if state.manualLimits != nil {
            drawerChip(
                symbol: "slider.horizontal.3", text: "Manual", active: !camera.manual.isAutomatic, panel: .manual,
                label: "Manual values", id: "drawer-manual"
            ) {
                ui.toggle(.manual)
            }
        }
    }

    private var flashChip: some View {
        drawerChip(
            symbol: flashSymbol, text: settings.flash.rawValue.capitalized, active: settings.flash == .on,
            label: "Flash \(settings.flash.rawValue)", id: "drawer-flash"
        ) {
            let next: AppSettings.Flash =
                switch settings.flash {
                case .auto: .on
                case .on: .off
                case .off: .auto
                }
            update {
                $0.flash = next
                // Flash and Night Mode exclude each other, as in Apple's camera.
                if next == .on && $0.nightMode != .off { $0.nightMode = .off }
            }
        }
        .disabled(!state.hasFlash)
    }

    private var liveChip: some View {
        let liveActive = settings.livePhotos && !settings.captureRAW && !settings.captureProRAW
        return drawerChip(
            symbol: liveActive ? "livephoto" : "livephoto.slash", text: "Live",
            active: liveActive,
            label: liveActive ? "Live Photo on" : "Live Photo off", id: "drawer-live"
        ) {
            update {
                $0.livePhotos.toggle()
                if $0.livePhotos {
                    $0.captureRAW = false
                    $0.captureProRAW = false
                }
            }
            camera.settingsChanged()
        }
    }

    @ViewBuilder private var photoLookAndExposureChips: some View {
        // Night Mode
        let nightActive = camera.nightActiveSeconds > 0
        drawerChip(
            symbol: "moon.stars.fill",
            text: nightActive ? "Night \(camera.nightActiveSeconds) s" : "Night",
            active: nightActive,
            panel: .night,
            label: nightActive ? "Night Mode \(camera.nightActiveSeconds) seconds" : "Night Mode",
            id: "drawer-night"
        ) {
            ui.toggle(.night)
        }

        // Photographic Style
        let hasStyle = settings.photographicStyle.map { !$0.isDefault } ?? false
        drawerChip(
            symbol: "wand.and.stars",
            text: hasStyle ? (settings.photographicStyle?.preset.title ?? "Style") : "Style",
            active: hasStyle,
            panel: .style,
            label: hasStyle
                ? "Photographic style \(settings.photographicStyle?.preset.title ?? "")" : "Photographic style",
            id: "drawer-style"
        ) {
            ui.toggle(.style)
        }

        // Photo Filter
        drawerChip(
            symbol: "camera.filters",
            text: settings.photoFilter?.title ?? "Filter",
            active: settings.photoFilter != nil,
            panel: .filter,
            label: settings.photoFilter.map { "Filter \($0.title)" } ?? "Filter off",
            id: "drawer-filter"
        ) {
            ui.toggle(.filter)
        }

        // Exposure compensation (EV -2...+2)
        let bias = camera.manual.exposureBias
        drawerChip(
            symbol: "plusminus", text: bias == 0 ? "Exposure" : ManualText.bias(bias),
            active: bias != 0,
            panel: .exposure,
            label: "Exposure \(ManualText.bias(bias))", id: "drawer-exposure"
        ) {
            ui.toggle(.exposure)
        }

        // Aspect ratio (4:3 / 16:9 / 1:1)
        drawerChip(
            symbol: nil, text: settings.photoAspectRatio.label,
            active: settings.photoAspectRatio != .fourByThree,
            panel: .aspectRatio,
            label: "Aspect ratio \(settings.photoAspectRatio.label)", id: "drawer-aspect"
        ) {
            ui.toggle(.aspectRatio)
        }

        // Timer (Off / 3 / 5 / 10 s)
        drawerChip(
            symbol: "timer", text: camera.timer == 0 ? "Timer" : "\(camera.timer) s",
            active: camera.timer > 0,
            panel: .timer,
            label: camera.timer == 0 ? "Timer off" : "Timer \(camera.timer) seconds", id: "drawer-timer"
        ) {
            ui.toggle(.timer)
        }

        // Resolution (12 / 24 / 48 MP)
        if state.availableResolutions.count > 1 {
            drawerChip(
                symbol: nil, text: settings.photoResolution.label,
                active: settings.photoResolution == .mp48,
                panel: .resolution,
                label: "Resolution \(settings.photoResolution.label)", id: "drawer-resolution"
            ) {
                ui.toggle(.resolution)
            }
        }

        // Apple ProRAW (only on Pro iPhones that support it)
        if state.capabilities.canProRAW {
            drawerChip(
                symbol: nil, text: "ProRAW", active: settings.captureProRAW,
                label: settings.captureProRAW ? "Apple ProRAW on" : "Apple ProRAW off", id: "drawer-proraw"
            ) {
                update {
                    $0.captureProRAW.toggle()
                    if $0.captureProRAW {
                        $0.livePhotos = false
                        $0.captureRAW = false
                    }
                }
                camera.settingsChanged()
            }
        }

        // Bayer RAW (DNG)
        if state.canRAW && state.capabilities.canBayerRAW && !topBar.contains(.raw) {
            drawerChip(
                symbol: nil, text: settings.captureRAW ? "RAW · 12 MP · 1×" : "RAW", active: settings.captureRAW,
                label: settings.captureRAW ? "RAW on" : "RAW off", id: "drawer-raw"
            ) {
                update {
                    $0.captureRAW.toggle()
                    if $0.captureRAW {
                        $0.livePhotos = false
                        $0.captureProRAW = false
                    }
                }
                camera.settingsChanged()
            }
        }
    }

    // MARK: Portrait controls

    @ViewBuilder private var portraitButtons: some View {
        drawerChip(
            symbol: "f.cursive", text: PortraitMath.formatAperture(settings.portraitAperture),
            active: abs(settings.portraitAperture - PortraitMath.defaultAperture) > 0.05,
            panel: .aperture,
            label: "Depth \(PortraitMath.formatAperture(settings.portraitAperture))", id: "drawer-aperture"
        ) {
            ui.toggle(.aperture)
        }

        drawerChip(
            symbol: settings.portraitLighting.symbol, text: settings.portraitLighting.title,
            active: settings.portraitLighting != .natural,
            panel: .lighting,
            label: "Lighting \(settings.portraitLighting.title)", id: "drawer-lighting"
        ) {
            ui.toggle(.lighting)
        }

        let hasStyle = settings.photographicStyle.map { !$0.isDefault } ?? false
        drawerChip(
            symbol: "wand.and.stars",
            text: hasStyle ? (settings.photographicStyle?.preset.title ?? "Style") : "Style",
            active: hasStyle,
            panel: .style,
            label: hasStyle
                ? "Photographic style \(settings.photographicStyle?.preset.title ?? "")" : "Photographic style",
            id: "drawer-style"
        ) {
            ui.toggle(.style)
        }

        drawerChip(
            symbol: "camera.filters",
            text: settings.photoFilter?.title ?? "Filter",
            active: settings.photoFilter != nil,
            panel: .filter,
            label: settings.photoFilter.map { "Filter \($0.title)" } ?? "Filter off",
            id: "drawer-filter"
        ) {
            ui.toggle(.filter)
        }

        if !topBar.contains(.flash) {
            flashChip
        }

        drawerChip(
            symbol: "timer", text: camera.timer == 0 ? "Timer" : "\(camera.timer) s",
            active: camera.timer > 0,
            panel: .timer,
            label: camera.timer == 0 ? "Timer off" : "Timer \(camera.timer) seconds", id: "drawer-timer"
        ) {
            ui.toggle(.timer)
        }
    }

    // MARK: Video & Cinematic controls

    @ViewBuilder private var cinematicButtons: some View {
        drawerChip(
            symbol: "f.cursive", text: CinematicRules.formatAperture(settings.cinematicAperture),
            active: abs(settings.cinematicAperture - CinematicRules.defaultAperture) > 0.05,
            panel: .cinematicAperture,
            label: "Cinematic depth \(CinematicRules.formatAperture(settings.cinematicAperture))",
            id: "drawer-cinematic-aperture"
        ) {
            ui.toggle(.cinematicAperture)
        }
        audioAndScopeChips
    }

    @ViewBuilder private var videoButtons: some View {
        if state.capabilities.canActionMode {
            drawerChip(
                symbol: "figure.run", text: "Action", active: settings.actionMode,
                label: settings.actionMode ? "Action Mode on" : "Action Mode off", id: "drawer-action"
            ) {
                update { $0.actionMode.toggle() }
                camera.settingsChanged()
            }
        }

        drawerChip(
            symbol: nil, text: settings.videoResolution == .uhd4K ? "4K" : "HD",
            active: settings.videoResolution == .uhd4K,
            label: "Video resolution \(settings.videoResolution == .uhd4K ? "4K" : "1080p")",
            id: "drawer-video-resolution"
        ) {
            update { $0.videoResolution = $0.videoResolution == .uhd4K ? .hd1080 : .uhd4K }
            camera.settingsChanged()
        }

        drawerChip(
            symbol: nil, text: CameraControls.shortFrameRateLabel(settings.videoFrameRate),
            active: CameraControls.isPAL(frameRate: settings.videoFrameRate),
            panel: .videoFrameRate,
            label: "Frame rate \(CameraControls.frameRateLabel(settings.videoFrameRate))", id: "drawer-video-fps"
        ) {
            ui.toggle(.videoFrameRate)
        }

        drawerChip(
            symbol: nil, text: "HDR", active: settings.videoHDR,
            label: settings.videoHDR ? "HDR on" : "HDR off", id: "drawer-video-hdr"
        ) {
            update { $0.videoHDR.toggle() }
            camera.settingsChanged()
        }

        if state.capabilities.hasProVideo {
            let effective = ProDeviceRules.effectiveVideoFormat(
                wanted: settings.proVideoFormat, capabilities: state.capabilities)
            drawerChip(
                symbol: nil, text: effective.shortLabel,
                active: effective != .standard,
                panel: .proVideoFormat,
                label: "Pro video \(effective.title)", id: "drawer-prores"
            ) {
                ui.toggle(.proVideoFormat)
            }
        }

        drawerChip(
            symbol: "moon.stars", text: "Auto fps", active: settings.autoLowLightFPS,
            label: settings.autoLowLightFPS ? "Auto low-light FPS on" : "Auto low-light FPS off",
            id: "drawer-video-autofps"
        ) {
            update { $0.autoLowLightFPS.toggle() }
            camera.settingsChanged()
        }

        audioAndScopeChips
    }

    @ViewBuilder private var audioAndScopeChips: some View {
        let effectiveAudio = ProDeviceRules.effectiveAudioChannel(
            wanted: settings.audioChannelMode, capabilities: state.capabilities)
        drawerChip(
            symbol: "waveform", text: effectiveAudio.shortLabel,
            active: effectiveAudio != .stereo,
            label: "Audio \(effectiveAudio.title)", id: "drawer-audio"
        ) {
            let choices: [AudioChannelMode] =
                state.capabilities.canSpatialAudio ? [.spatial, .stereo, .mono] : [.stereo, .mono]
            let next = choices[((choices.firstIndex(of: effectiveAudio) ?? 0) + 1) % choices.count]
            update { $0.audioChannelMode = next }
            camera.settingsChanged()
        }

        if state.canWindNoiseRemoval || state.capabilities.canWindNoiseRemoval {
            drawerChip(
                symbol: "wind", text: "Wind", active: settings.windNoiseRemoval,
                label: settings.windNoiseRemoval ? "Wind noise removal on" : "Wind noise removal off",
                id: "drawer-wind"
            ) {
                update { $0.windNoiseRemoval.toggle() }
                camera.settingsChanged()
            }
        }

        let scopesOn = settings.showHistogram || settings.showWaveform
        drawerChip(
            symbol: "chart.bar.xaxis", text: "Scopes", active: scopesOn,
            panel: .scopes,
            label: scopesOn ? "Live scopes on" : "Live scopes off", id: "drawer-scopes"
        ) {
            ui.toggle(.scopes)
        }
    }

    @ViewBuilder private var slowMotionButtons: some View {
        ForEach([120, 240], id: \.self) { rate in
            drawerChip(
                symbol: nil, text: "\(rate) fps", active: settings.slowMotionRate == rate,
                label: "Slow motion \(rate) fps", id: "drawer-slowmo-\(rate)"
            ) {
                update { $0.slowMotionRate = rate }
                camera.settingsChanged()
            }
        }
    }

    @ViewBuilder private var timeLapseButtons: some View {
        drawerChip(
            symbol: "timelapse",
            text: settings.timeLapseInterval == 0 ? "Auto" : CameraMode.intervalText(settings.timeLapseInterval),
            active: settings.timeLapseInterval > 0,
            panel: .timeLapseInterval,
            label: "Time-lapse interval", id: "drawer-timelapse-interval"
        ) {
            ui.toggle(.timeLapseInterval)
        }
    }

    // MARK: The panel over the picture

    private func detailBar(for panel: Panel) -> some View {
        Group {
            switch panel {
            case .manual:
                ManualPanel(camera: camera, ui: ui)
            case .night:
                nightPanel
            case .aperture:
                CameraSlider(
                    title: "Depth", text: PortraitMath.formatAperture(settings.portraitAperture),
                    value: Binding(
                        get: { settings.portraitAperture },
                        set: { value in
                            update { $0.portraitAperture = PortraitMath.clampedAperture(value) }
                            camera.settingsChanged()
                        }),
                    range: PortraitMath.apertureRange, label: "Portrait depth f-stop", id: "drawer-aperture-slider")
            case .lighting:
                optionRow {
                    ForEach(PortraitLighting.allCases) { light in
                        option(
                            light.title, selected: settings.portraitLighting == light,
                            id: "drawer-light-\(light.rawValue)"
                        ) {
                            update { $0.portraitLighting = light }
                            camera.settingsChanged()
                        }
                    }
                }
            case .style:
                StylePadView(
                    style: Binding(
                        get: { settings.photographicStyle },
                        set: { value in
                            update { $0.photographicStyle = value }
                            camera.settingsChanged()
                        }))
            case .filter:
                filterPanel
            case .exposure:
                exposurePanel
            case .aspectRatio:
                optionRow {
                    ForEach(PhotoAspectRatio.allCases) { ratio in
                        option(
                            ratio.label, selected: settings.photoAspectRatio == ratio,
                            id: "drawer-aspect-\(ratio.rawValue)"
                        ) {
                            update { $0.photoAspectRatio = ratio }
                            ui.drawerPanel = nil
                        }
                    }
                }
            case .timer:
                optionRow {
                    ForEach(CameraControls.timerSteps, id: \.self) { seconds in
                        option(
                            seconds == 0 ? "Off" : "\(seconds) s", selected: camera.timer == seconds,
                            id: "drawer-timer-\(seconds)"
                        ) {
                            camera.timer = seconds
                            ui.drawerPanel = nil
                        }
                    }
                }
            case .resolution:
                optionRow {
                    ForEach(state.availableResolutions) { res in
                        option(
                            res.label, selected: settings.photoResolution == res, id: "drawer-res-\(res.rawValue)"
                        ) {
                            update { $0.photoResolution = res }
                            camera.settingsChanged()
                            ui.drawerPanel = nil
                        }
                    }
                }
            case .videoFrameRate:
                optionRow {
                    ForEach(CameraControls.videoFrameRates, id: \.self) { fps in
                        option(
                            CameraControls.shortFrameRateLabel(fps), selected: settings.videoFrameRate == fps,
                            id: "drawer-fps-\(fps)"
                        ) {
                            update { $0.videoFrameRate = fps }
                            camera.settingsChanged()
                            ui.drawerPanel = nil
                        }
                    }
                }
            case .proVideoFormat:
                optionRow {
                    ForEach(ProVideoFormat.available(for: state.capabilities)) { format in
                        option(
                            format.title, selected: settings.proVideoFormat == format,
                            id: "drawer-provideo-\(format.rawValue)"
                        ) {
                            update { $0.proVideoFormat = format }
                            camera.settingsChanged()
                            ui.drawerPanel = nil
                        }
                    }
                }
            case .cinematicAperture:
                CameraSlider(
                    title: "Depth", text: CinematicRules.formatAperture(settings.cinematicAperture),
                    value: Binding(
                        get: { settings.cinematicAperture },
                        set: { value in
                            update { $0.cinematicAperture = CinematicRules.clampedAperture(value) }
                            camera.settingsChanged()
                        }),
                    range: CinematicRules.apertureRange, label: "Cinematic depth f-stop",
                    id: "drawer-cinematic-aperture-slider")
            case .scopes:
                optionRow {
                    option("Histogram", selected: settings.showHistogram, id: "drawer-scope-histogram") {
                        update { $0.showHistogram.toggle() }
                        camera.settingsChanged()
                    }
                    option("Waveform", selected: settings.showWaveform, id: "drawer-scope-waveform") {
                        update { $0.showWaveform.toggle() }
                        camera.settingsChanged()
                    }
                    option("AirPods mic", selected: settings.allowAirPodsMic, id: "drawer-airpods-mic") {
                        update { $0.allowAirPodsMic.toggle() }
                        camera.settingsChanged()
                    }
                }
            case .timeLapseInterval:
                optionRow {
                    ForEach([0.0, 0.5, 1, 2, 5, 10], id: \.self) { seconds in
                        option(
                            seconds == 0 ? "Auto" : CameraMode.intervalText(seconds),
                            selected: settings.timeLapseInterval == seconds, id: "drawer-tl-\(Int(seconds * 10))"
                        ) {
                            update { $0.timeLapseInterval = seconds }
                            camera.settingsChanged()
                            ui.drawerPanel = nil
                        }
                    }
                }
            }
        }
        .cameraPanel()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("camera-panel")
    }

    private var nightPanel: some View {
        VStack(spacing: 6) {
            CameraSlider(
                title: "Night Mode", text: camera.nightActiveSeconds == 0 ? "Off" : "\(camera.nightActiveSeconds) s",
                value: Binding(
                    get: { Double(camera.nightActiveSeconds) },
                    set: { value in
                        let rounded = Int(value.rounded())
                        update {
                            $0.nightMode = rounded <= 0 ? .off : .seconds(rounded)
                            // Night Mode turns the flash off (it would end at 0 s otherwise).
                            if rounded > 0 && $0.flash == .on { $0.flash = .auto }
                        }
                    }),
                range: 0...Double(NightMath.maxSeconds(onTripod: camera.isOnTripod)), step: 1,
                label: "Night Mode duration", id: "drawer-night-slider")
            HStack(spacing: 8) {
                option("Off", selected: settings.nightMode.isOff, id: "drawer-night-off") {
                    update { $0.nightMode = .off }
                }
                option("Auto", selected: settings.nightMode == .auto, id: "drawer-night-auto") {
                    update { $0.nightMode = .auto }
                }
                Spacer(minLength: 0)
            }
        }
    }

    private var filterPanel: some View {
        VStack(spacing: 8) {
            FilterStripView(
                filter: Binding(
                    get: { settings.photoFilter },
                    set: { value in
                        update {
                            $0.photoFilter = value
                            // A new filter starts at full strength.
                            if value != nil { $0.filterIntensity = 1 }
                        }
                        camera.settingsChanged()
                    }),
                sample: camera.backend.lookSample,
                style: settings.photographicStyle,
                pictures: true
            )
            // The pictures may run to the panel's edge.
            .padding(.horizontal, -14)
            if settings.photoFilter != nil {
                CameraSlider(
                    title: "Strength", text: "\(Int((settings.filterIntensity * 100).rounded())) %",
                    value: Binding(
                        get: { settings.filterIntensity },
                        set: { value in
                            update { $0.filterIntensity = PhotoFilter.clampedIntensity(value) }
                            camera.settingsChanged()
                        }),
                    range: 0...1, label: "Filter strength", id: "filter-intensity-slider")
            }
        }
    }

    private var exposurePanel: some View {
        HStack(alignment: .bottom, spacing: 12) {
            CameraSlider(
                title: "Exposure", text: ManualText.bias(camera.manual.exposureBias),
                value: Binding(
                    get: { camera.manual.exposureBias },
                    set: { value in
                        camera.setManual { $0.exposureBias = CameraControls.clampedExposureBias(value) }
                    }),
                range: CameraControls.exposureBiasRange, origin: 0, label: "Exposure compensation",
                id: "drawer-ev-slider")
            option("Reset", selected: false, id: "drawer-ev-reset") {
                camera.setManual { $0.exposureBias = 0 }
            }
            .disabled(camera.manual.exposureBias == 0)
        }
    }

    private func optionRow<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) { content() }.padding(.horizontal, 14)
        }
        .padding(.horizontal, -14)
    }

    private func option(_ text: String, selected: Bool, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(text)
                .font(.fjord(.caption))
                .monospacedDigit()
                .lineLimit(1)
                .fixedSize()
                .padding(.horizontal, 14)
                .frame(minWidth: 48, minHeight: 44)
                .fjordChoice(selected)
        }
        .buttonStyle(.fjordPlain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    /// Filled while its panel is open; blue while it is set to something of its own.
    private func drawerChip(
        symbol: String?, text: String, active: Bool, panel: Panel? = nil, label: String, id: String,
        action: @escaping () -> Void
    ) -> some View {
        let open = panel != nil && panel == expanded
        return Button(action: action) {
            HStack(spacing: 6) {
                if let symbol { FjordIcon(symbol, size: 20) }
                Text(text).font(.fjord(.caption)).monospacedDigit().lineLimit(1).fixedSize()
            }
            .foregroundStyle(open ? .fjord(.onAccent) : active ? .fjord(.accentText) : .fjord(.text))
            .padding(.horizontal, 10)
            .frame(minHeight: 34)
            .background { if open { Color.clear.fjordFill(.accent, .control) } }
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.fjordPlain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(open ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    private var flashSymbol: String {
        switch settings.flash {
        case .auto: "bolt.badge.automatic"
        case .on: "bolt.fill"
        case .off: "bolt.slash"
        }
    }
}
