import HaldenKit
import HaldenUI
import SwiftUI

/// The app's camera tab. Instead of the system tab bar (which took 83 points of the screen) it
/// has its own slim one, icons only, that fades away while recording. The last photo left of
/// the shutter opens full screen with "All Photos" to the library.
struct CameraView: View {
    @Environment(AppModel.self) private var app
    @State private var watchBridge = WatchCameraBridge()
    /// Points the tab bar needs beyond the bottom safe area.
    private static let tabBarRoom: CGFloat = 18

    var body: some View {
        CameraScreen(camera: app.camera, settings: app.settings) { change in
            app.update(change)
        } gallery: {
            LastPhotoButton(camera: app.camera)
        }
        // Room for the slim tab bar beyond the home indicator's own space.
        .safeAreaInset(edge: .bottom, spacing: 0) { Color.clear.frame(height: Self.tabBarRoom) }
        .overlay(alignment: .bottom) {
            TabBarOverCamera(camera: app.camera)
        }
        .tabBarHidden()
        .background { WatchLink(camera: app.camera, bridge: watchBridge) }
    }
}

/// The tab bar over the camera. A view of its own, like the watch's link below: what they read
/// (recording, bursts, zoom range, the last photo) then doesn't redraw the whole camera screen.
private struct TabBarOverCamera: View {
    @Environment(AppModel.self) private var app
    let camera: CameraModel

    /// While something is being recorded, the tab bar steps aside.
    private var capturing: Bool {
        camera.recording || camera.countdown != nil || camera.isPanoramaCapturing || camera.burstCount > 0
            || camera.isNightCapturing
    }

    var body: some View {
        ZStack {
            // Gone while recording (not only invisible), so nothing can tap or read it.
            if !capturing {
                HaldenTabBar(selected: .camera, compact: true) { screen in
                    switch screen {
                    case .camera: break
                    case .photos: app.showPhotos()
                    case .settings: app.showSettings()
                    case .search: app.showSearch()
                    }
                }
                .transition(.opacity)
            }
        }
        .frame(height: HaldenTabBar.compactHeight)
        .padding(.bottom, 6)
        .animation(FjordMotion.standard, value: capturing)
        .ignoresSafeArea(edges: .bottom)
        .environment(\.colorScheme, .dark)
    }
}

/// Keeps the Apple Watch up to date while the camera shows; draws nothing.
private struct WatchLink: View {
    let camera: CameraModel
    let bridge: WatchCameraBridge

    var body: some View {
        Color.clear
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .onAppear { bridge.attach(to: camera) }
            .onDisappear { bridge.detach() }
            .onChange(of: camera.lastShot) { _, image in
                if let image { bridge.sendLastPhoto(image) }
            }
            .onChange(of: camera.mode) { _, _ in bridge.sendState() }
            .onChange(of: camera.recording) { _, _ in bridge.sendState() }
            .onChange(of: camera.countdown) { _, _ in bridge.sendState() }
            .onChange(of: camera.dualSwapped) { _, _ in bridge.sendState() }
            .onChange(of: camera.backend.state.side) { _, _ in bridge.sendState() }
            .onChange(of: camera.backend.state.zoomRange) { _, _ in bridge.sendState() }
    }
}

/// Left of the shutter: the newest photo or video. A tap shows it full screen, from where "All
/// Photos" leads to the library; with no photos yet it leads there at once.
private struct LastPhotoButton: View {
    @Environment(AppModel.self) private var app
    @Environment(FjordAppearanceStore.self) private var look
    let camera: CameraModel
    @State private var picture: CGImage?
    @State private var shown: Shown?

    private struct Shown: Identifiable {
        let id: String
    }

    /// How often a missing picture is looked for again (the thumbnail may still be on its way).
    private static let attempts = 6

    var body: some View {
        let newest = app.library.first
        Button {
            if let newest {
                shown = Shown(id: newest.id)
            } else {
                app.showPhotos()
            }
        } label: {
            ZStack {
                Rectangle().fill(.fjord(.field))
                if let image = camera.lastShot ?? picture {
                    Image(decorative: image, scale: 1).resizable().scaledToFill()
                        .transition(.opacity)
                } else if newest == nil {
                    FjordIcon("photo", size: 24).foregroundStyle(.fjord(.textMuted))
                }
            }
            .frame(width: 52, height: 52)
            .fjordClip(.artwork)
        }
        .accessibilityLabel(newest == nil ? "Photos" : "Last photo")
        .accessibilityValue(camera.lastShot ?? picture == nil ? "" : "shown")
        .accessibilityIdentifier("last-photo")
        .task(id: newest.map { "\($0.id) \($0.thumbnailSha256 ?? "") \(app.libraryVersion)" }) {
            guard let newest else {
                picture = nil
                return
            }
            // Its thumbnail, else its own file on this iPhone; tried again for a while, since a
            // new photo's thumbnail may still be in the making.
            for attempt in 0..<Self.attempts {
                if attempt > 0 { try? await Task.sleep(for: .seconds(2)) }
                if Task.isCancelled { return }
                if let image = await picture(of: newest) {
                    // The same photo as the one shown already: swapped without a second animation.
                    picture = image
                    camera.forgetLastShot()
                    return
                }
            }
        }
        .fullScreenCover(item: $shown) { shown in
            NavigationStack {
                PhotoView(start: shown.id, assets: app.library)
                    .toolbar {
                        ToolbarItem(placement: .topBarLeading) {
                            Button("Done") { self.shown = nil }
                                .accessibilityIdentifier("close-photo")
                        }
                        .sharedBackgroundVisibility(.hidden)
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("All Photos") {
                                self.shown = nil
                                app.showPhotos()
                            }
                            .accessibilityIdentifier("all-photos")
                        }
                        .sharedBackgroundVisibility(.hidden)
                    }
            }
            // The camera is always dark; the photo looks like the rest of the app.
            .fjordRoot(look.appearance)
            .foregroundStyle(.fjord(.text))
        }
    }

    private func picture(of asset: LocalAsset) async -> CGImage? {
        if let image = await app.pipeline.image(for: asset, pixels: 160) { return image.cgImage }
        guard let local = app.media.localOriginal(of: asset), !asset.isVideo else { return nil }
        let edit = asset.edit
        return await Task.detached(priority: .userInitiated) {
            ImagePipeline.decode(local, pixels: 160, edit: edit)?.cgImage
        }.value
    }
}
