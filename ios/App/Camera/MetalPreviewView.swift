import AVFoundation
import CoreImage
import HaldenKit
import Metal
import QuartzCore
import UIKit

/// The camera's own viewfinder, drawn with Core Image into a Metal layer: only while a
/// Photographic Style, a filter, Portrait or the scopes need it; otherwise hidden, and the
/// system's `AVCaptureVideoPreviewLayer` shows the picture with the least delay and heat.
///
/// It draws on the frames' own queue, never on the main thread, so a busy screen (a slider being
/// dragged, a sheet sliding in) never makes the picture stutter.
final class MetalPreviewView: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }

    private let commandQueue: MTLCommandQueue?
    private let ciContext: CIContext?
    private let colorSpace = CGColorSpaceCreateDeviceRGB()
    private let lock = NSLock()
    nonisolated(unsafe) private var activeStyle: PhotographicStyle?
    nonisolated(unsafe) private var activeFilter: PhotoFilter?
    nonisolated(unsafe) private var activeFilterIntensity = 1.0
    nonisolated(unsafe) private var portraitAperture: Double?
    nonisolated(unsafe) private var portraitLighting: PortraitLighting?
    nonisolated(unsafe) private var extraTransform: (@Sendable (CIImage) -> CIImage)?
    nonisolated(unsafe) private var frameObserver: (@Sendable (CIImage) -> Void)?
    /// Drawing wanted (set on the main thread, read on the frames' queue).
    nonisolated(unsafe) private var rendering = false
    /// Shown only once the first frame is drawn, so it never appears black or stale.
    nonisolated(unsafe) private var revealPending = false
    nonisolated(unsafe) private var targetSize = CGSize.zero
    nonisolated(unsafe) private var onRevealed: (@MainActor () -> Void)?
    nonisolated(unsafe) private var metal: CAMetalLayer?

    override init(frame: CGRect = .zero) {
        let device = MTLCreateSystemDefaultDevice()
        commandQueue = device?.makeCommandQueue()
        ciContext = device.map {
            CIContext(mtlDevice: $0, options: [.cacheIntermediates: false, .priorityRequestLow: false])
        }
        super.init(frame: frame)
        if let metalLayer = layer as? CAMetalLayer {
            metalLayer.device = device
            metalLayer.pixelFormat = .bgra8Unorm
            metalLayer.framebufferOnly = false
            metalLayer.isOpaque = true
            metal = metalLayer
        }
        backgroundColor = .black
        isUserInteractionEnabled = false
        isHidden = true
    }

    required init(coder: NSCoder) { fatalError("not used") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = window?.screen.scale ?? traitCollection.displayScale
        let size = CGSize(width: bounds.width * scale, height: bounds.height * scale)
        guard size.width > 0, size.height > 0 else { return }
        metal?.contentsScale = scale
        metal?.drawableSize = size
        lock.withLock { targetSize = size }
    }

    /// Updates the live Core Image look & portrait parameters (thread-safe).
    nonisolated func configure(
        style: PhotographicStyle?, filter: PhotoFilter?, filterIntensity: Double = 1,
        portraitAperture: Double? = nil, portraitLighting: PortraitLighting? = nil,
        extraTransform: (@Sendable (CIImage) -> CIImage)? = nil,
        frameObserver: (@Sendable (CIImage) -> Void)? = nil
    ) {
        lock.withLock {
            activeStyle = style
            activeFilter = filter
            activeFilterIntensity = filterIntensity
            self.portraitAperture = portraitAperture
            self.portraitLighting = portraitLighting
            self.extraTransform = extraTransform
            self.frameObserver = frameObserver
        }
    }

    /// Starts drawing; `revealed` runs once the first frame is on screen.
    func startRendering(revealed: @escaping @MainActor () -> Void) {
        let alreadyVisible = !isHidden
        lock.withLock {
            rendering = true
            revealPending = !alreadyVisible
            onRevealed = revealed
        }
        if alreadyVisible { revealed() }
    }

    /// Stops drawing and hides (the system layer is showing the picture again by then).
    func stopRendering() {
        lock.withLock {
            rendering = false
            revealPending = false
            onRevealed = nil
        }
        isHidden = true
    }

    /// A new camera frame (plus live depth data in Portrait mode), on the frames' queue. `shown`
    /// runs once the frame is on screen: when this view draws it, after it is presented; else at
    /// once (the system layer shows it by itself).
    nonisolated func enqueue(
        pixelBuffer: CVPixelBuffer, depthData: AVDepthData? = nil,
        orientation: CGImagePropertyOrientation = .up, shown: (@Sendable () -> Void)? = nil
    ) {
        let (style, filter, intensity, aperture, lighting, extra, observer, draw) = lock.withLock {
            (
                activeStyle, activeFilter, activeFilterIntensity, portraitAperture, portraitLighting, extraTransform,
                frameObserver, rendering
            )
        }
        // A frame nobody needs ends here, before any picture is made of it.
        guard draw || observer != nil else {
            shown?()
            return
        }
        var image = CIImage(cvPixelBuffer: pixelBuffer)
        if orientation != .up { image = image.oriented(orientation) }
        if aperture != nil || (lighting != nil && lighting != .natural) {
            let depthCI = depthData.map { CIImage(cvPixelBuffer: $0.depthDataMap) }
            image = PortraitRenderer.apply(to: image, depthMap: depthCI, aperture: aperture, lighting: lighting)
        }
        if let extra { image = extra(image) }
        image = LookRenderer.apply(style: style, filter: filter, filterIntensity: intensity, to: image)
        observer?(image)
        if draw {
            render(image, shown: shown)
        } else {
            shown?()
        }
    }

    nonisolated private func render(_ source: CIImage, shown: (@Sendable () -> Void)?) {
        let target = CGRect(origin: .zero, size: lock.withLock { targetSize })
        guard let ciContext, let commandQueue, let metal, target.width > 0, target.height > 0,
            source.extent.width > 0, source.extent.height > 0,
            let drawable = metal.nextDrawable(), let commandBuffer = commandQueue.makeCommandBuffer()
        else {
            // Nothing to draw into yet: the system layer is still the one showing the picture.
            shown?()
            return
        }
        // Aspect-fill, matching `AVCaptureVideoPreviewLayer.resizeAspectFill`.
        let scale = max(target.width / source.extent.width, target.height / source.extent.height)
        let scaled = source.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        let dx = target.midX - scaled.extent.midX
        let dy = target.midY - scaled.extent.midY
        let centered = scaled.transformed(by: CGAffineTransform(translationX: dx, y: dy)).cropped(to: target)
        ciContext.render(
            centered, to: drawable.texture, commandBuffer: commandBuffer, bounds: target, colorSpace: colorSpace)
        if let shown {
            #if targetEnvironment(simulator)
                // The simulator's drawables don't say when they are shown.
                commandBuffer.addCompletedHandler { _ in shown() }
            #else
                drawable.addPresentedHandler { _ in shown() }
            #endif
        }
        commandBuffer.present(drawable)
        commandBuffer.commit()
        let reveal: (@MainActor () -> Void)? = lock.withLock {
            guard revealPending, rendering else { return nil }
            revealPending = false
            return onRevealed
        }
        if let reveal {
            DispatchQueue.main.async { [weak self] in
                guard let self, self.lock.withLock({ self.rendering }) else { return }
                self.isHidden = false
                reveal()
            }
        }
    }
}

/// Hosts the system `AVCaptureVideoPreviewLayer` and the `MetalPreviewView` above it. While the
/// Metal view shows the picture, the system layer stops drawing (no work done twice); switching
/// between them never shows a black or stale frame.
final class PreviewContainerView: UIView {
    let previewLayer = AVCaptureVideoPreviewLayer()
    let metalView = MetalPreviewView()
    private var metalWanted = false
    private var stopTask: Task<Void, Never>?

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .black
        previewLayer.videoGravity = .resizeAspectFill
        layer.addSublayer(previewLayer)
        metalView.frame = bounds
        metalView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(metalView)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layoutSubviews() {
        super.layoutSubviews()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        previewLayer.frame = bounds
        CATransaction.commit()
        metalView.frame = bounds
    }

    func setMetalActive(_ active: Bool) {
        guard active != metalWanted else { return }
        metalWanted = active
        stopTask?.cancel()
        if active {
            metalView.startRendering { [weak self] in
                guard let self, self.metalWanted else { return }
                self.previewLayer.connection?.isEnabled = false
            }
        } else {
            // The system layer first, the Metal view a moment later once the layer draws again.
            previewLayer.connection?.isEnabled = true
            stopTask = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(120))
                guard let self, !Task.isCancelled, !self.metalWanted else { return }
                self.metalView.stopRendering()
            }
        }
    }
}

/// Who waits for the first new picture, told by whichever output delivers the frames.
final class FrameGate: @unchecked Sendable {
    private let lock = NSLock()
    private var waiters = FirstFrameWaiters<@Sendable () -> Void>()
    private var sessionClock: CMClock?

    /// The clock the frames' times are on (the session's).
    var clock: CMClock? {
        get { lock.withLock { sessionClock } }
        set { lock.withLock { sessionClock = newValue } }
    }

    /// `done` is handed out with the first frame captured from now on.
    func wait(_ done: @escaping @Sendable () -> Void) {
        let now = CMClockGetTime(CMClockGetHostTimeClock()).seconds
        lock.withLock { waiters.add(done, since: now) }
    }

    /// Those this frame is the first for; almost free while nobody waits.
    func arrived(_ sampleBuffer: CMSampleBuffer) -> [@Sendable () -> Void] {
        lock.withLock {
            guard !waiters.isEmpty else { return [] }
            var time = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
            if let sessionClock {
                time = CMSyncConvertTime(time, from: sessionClock, to: CMClockGetHostTimeClock())
            }
            return waiters.take(frameCapturedAt: time.seconds)
        }
    }
}

/// Receives the preview frames (and synchronized depth in Portrait) on its own queue: draws the
/// custom viewfinder, hands a frame now and then to Live Text and to the filter buttons, and tells
/// whoever waits that a new picture arrived (the end of a mode switch).
final class PreviewFrameRelay: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate,
    AVCaptureDataOutputSynchronizerDelegate, @unchecked Sendable
{
    let queue = DispatchQueue(label: "halden.preview.frames", qos: .userInteractive)
    private let metalView: MetalPreviewView
    private let lock = NSLock()
    private let frames: FrameGate
    private var idle = false
    private var sampling = false
    private var lastSample: Double = 0
    private var detectText = false
    private let sampleContext = CIContext(options: [.cacheIntermediates: false])
    /// Live Text in the viewfinder (Photo mode).
    var textDetector: ViewfinderTextDetector?
    /// The small picture for the filter buttons.
    var lookSampled: (@Sendable (CGImage) -> Void)?

    init(metalView: MetalPreviewView, frames: FrameGate) {
        self.metalView = metalView
        self.frames = frames
    }

    /// The camera only stays ready: frames are dropped, except to tell who waits for one.
    func setIdle(_ on: Bool) {
        lock.withLock { idle = on }
    }

    func setSampling(_ on: Bool) {
        lock.withLock { sampling = on }
    }

    func setTextDetection(_ on: Bool) {
        lock.withLock { detectText = on }
    }

    func captureOutput(
        _ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection
    ) {
        guard let buffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        handle(buffer, depth: nil, due: frames.arrived(sampleBuffer))
    }

    func dataOutputSynchronizer(
        _ synchronizer: AVCaptureDataOutputSynchronizer,
        didOutput synchronizedDataCollection: AVCaptureSynchronizedDataCollection
    ) {
        var pixelBuffer: CVPixelBuffer?
        var depthData: AVDepthData?
        var due: [@Sendable () -> Void] = []
        for output in synchronizer.dataOutputs {
            if let video = synchronizedDataCollection.synchronizedData(for: output)
                as? AVCaptureSynchronizedSampleBufferData,
                !video.sampleBufferWasDropped,
                let buffer = CMSampleBufferGetImageBuffer(video.sampleBuffer)
            {
                pixelBuffer = buffer
                due = frames.arrived(video.sampleBuffer)
            } else if let depth = synchronizedDataCollection.synchronizedData(for: output)
                as? AVCaptureSynchronizedDepthData,
                !depth.depthDataWasDropped
            {
                depthData = depth.depthData
            }
        }
        guard let pixelBuffer else { return }
        handle(pixelBuffer, depth: depthData, due: due)
    }

    private func handle(_ buffer: CVPixelBuffer, depth: AVDepthData?, due: [@Sendable () -> Void]) {
        let (idle, sample, text) = lock.withLock { () -> (Bool, Bool, Bool) in
            var sample = false
            if sampling, !self.idle {
                let now = ProcessInfo.processInfo.systemUptime
                sample = now - lastSample >= 0.2
                if sample { lastSample = now }
            }
            return (self.idle, sample, detectText)
        }
        if idle {
            for waiter in due { waiter() }
            return
        }
        if due.isEmpty {
            metalView.enqueue(pixelBuffer: buffer, depthData: depth)
        } else {
            metalView.enqueue(pixelBuffer: buffer, depthData: depth) { for waiter in due { waiter() } }
        }
        if text { textDetector?.offer(buffer) }
        if sample, let lookSampled { makeSample(buffer).map(lookSampled) }
    }

    /// About 120 points wide, upright, without any look.
    private func makeSample(_ buffer: CVPixelBuffer) -> CGImage? {
        let image = CIImage(cvPixelBuffer: buffer)
        let scale = 160 / max(image.extent.width, image.extent.height)
        let small = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        return sampleContext.createCGImage(small, from: small.extent.integral)
    }
}

/// Watches people, faces, dogs, cats (automatic depth) and QR codes in photo/portrait mode.
final class SubjectMetadataRelay: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
    let queue = DispatchQueue(label: "halden.metadata.subjects", qos: .utility)
    var onDetect: (@Sendable (Bool) -> Void)?
    var onQRCode: (@Sendable (ScannedQRCode?) -> Void)?
    private var lastDetected = false
    private var qrHold = ScannerHoldState()
    private var lastQR: ScannedQRCode?

    func metadataOutput(
        _ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        let hasSubject = metadataObjects.contains { object in
            object.type == .face || object.type == .humanBody || object.type == .dogBody || object.type == .catBody
        }
        if hasSubject != lastDetected {
            lastDetected = hasSubject
            onDetect?(hasSubject)
        }
        let rawQR =
            metadataObjects
            .compactMap { $0 as? AVMetadataMachineReadableCodeObject }
            .first(where: { $0.type == .qr })?
            .stringValue
        let stableQR = qrHold.update(raw: rawQR, now: ProcessInfo.processInfo.systemUptime)
        if stableQR != lastQR {
            lastQR = stableQR
            onQRCode?(stableQR)
        }
    }

    func resetQR() {
        queue.async {
            self.qrHold.clear()
            if self.lastQR != nil {
                self.lastQR = nil
                self.onQRCode?(nil)
            }
        }
    }
}
