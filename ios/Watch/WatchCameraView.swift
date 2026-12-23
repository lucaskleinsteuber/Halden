import HaldenUI
import HaldenWatchProtocol
import SwiftUI

/// Apple Watch camera remote: live viewfinder from iPhone, Digital Crown zoom, shutter,
/// 3-second timer, camera flip, and instant post-capture photo preview.
struct WatchCameraView: View {
    @Bindable var model: WatchSessionModel

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if model.state.cameraOpen {
                liveViewfinder
            } else {
                waitingForiPhone
            }
        }
        .sheet(isPresented: $model.showingLastPhoto) {
            lastPhotoSheet
        }
    }

    private var liveViewfinder: some View {
        ZStack {
            if let image = model.previewImage {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
                    .ignoresSafeArea()
                    .accessibilityIdentifier("watch-preview")
            } else {
                Color.black.ignoresSafeArea()
                    .overlay {
                        ProgressView()
                    }
            }

            if let count = model.state.countdown {
                Text("\(count)")
                    .font(.fjordFixed(54, emphasized: true).monospacedDigit())
                    .foregroundStyle(.fjord(.accentText))
                    .accessibilityIdentifier("watch-countdown")
            }

            VStack {
                HStack {
                    Text(WatchCrownZoom.label(for: model.state.zoom))
                        .font(.fjord(.smallEmphasis).monospacedDigit())
                        .foregroundStyle(.fjord(.accentText))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .fjordFill(.window, .control)
                        .accessibilityIdentifier("watch-zoom")
                    Spacer()
                    if let thumb = model.lastPhotoImage {
                        Button {
                            model.showingLastPhoto = true
                        } label: {
                            Image(uiImage: thumb)
                                .resizable()
                                .scaledToFill()
                                .frame(width: 28, height: 28)
                                .fjordClip(.artwork)
                        }
                        .buttonStyle(.fjordPlain)
                        .accessibilityLabel("Last photo")
                        .accessibilityIdentifier("watch-last-thumb")
                    }
                }
                .padding(.horizontal, 8)
                .padding(.top, 4)

                Spacer()

                HStack(spacing: 12) {
                    Button {
                        model.send(.timer3s)
                    } label: {
                        Text("3s")
                            .font(.fjord(.smallEmphasis))
                            .foregroundStyle(.fjord(.text))
                            .frame(width: 38, height: 38)
                            .background(.fjord(.window), in: .circle)
                    }
                    .buttonStyle(.fjordPlain)
                    .accessibilityLabel("3 second timer")
                    .accessibilityIdentifier("watch-timer-3s")

                    Button {
                        model.send(.shutter)
                    } label: {
                        ZStack {
                            Circle().strokeBorder(.white, lineWidth: 3).frame(width: 52, height: 52)
                            if model.state.isRecording {
                                RoundedRectangle(cornerRadius: 5).fill(.fjord(.record)).frame(width: 22, height: 22)
                            } else {
                                Circle().fill(.white).frame(width: 42, height: 42)
                            }
                        }
                    }
                    .buttonStyle(.fjordPlain)
                    .accessibilityLabel(model.state.isRecording ? "Stop recording" : "Take photo")
                    .accessibilityIdentifier("watch-shutter")

                    Button {
                        model.send(.flipCamera)
                    } label: {
                        FjordIcon("arrow.triangle.2.circlepath")
                            .font(.fjord(.smallEmphasis))
                            .foregroundStyle(model.state.isFront ? .fjord(.accentText) : .fjord(.text))
                            .frame(width: 38, height: 38)
                            .background(.fjord(.window), in: .circle)
                    }
                    .buttonStyle(.fjordPlain)
                    .accessibilityLabel("Flip camera")
                    .accessibilityIdentifier("watch-flip")
                }
                .padding(.bottom, 6)
            }
        }
        .focusable()
        .digitalCrownRotation(
            Binding(
                get: { model.crownZoom },
                set: { newValue in
                    model.crownZoom = newValue
                    model.updateZoomFromCrown(newValue)
                }),
            from: model.state.minZoom,
            through: model.state.maxZoom,
            by: 0.1,
            sensitivity: .medium,
            isContinuous: false,
            isHapticFeedbackEnabled: true
        )
    }

    private var waitingForiPhone: some View {
        VStack(spacing: 8) {
            FjordIcon("camera.viewfinder")
                .font(.fjord(.section))
                .foregroundStyle(.fjord(.accentText))
            Text("Open Halden on your iPhone")
                .font(.fjord(.small))
                .multilineTextAlignment(.center)
                .foregroundStyle(.fjord(.textMuted))
        }
        .padding()
        .accessibilityIdentifier("watch-waiting")
    }

    private var lastPhotoSheet: some View {
        VStack(spacing: 8) {
            if let image = model.lastPhotoImage {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
                    .fjordClip(.artwork)
                    .accessibilityIdentifier("watch-last-photo")
            }
            Button("Done") {
                model.showingLastPhoto = false
            }
            .accessibilityIdentifier("watch-last-done")
        }
        .padding(8)
    }
}
