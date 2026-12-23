import CoreGraphics
import CoreImage
import Foundation
import ImageIO

/// A decoded picture, ready to show without more work on the main thread.
public final class DecodedImage: @unchecked Sendable {
    public let cgImage: CGImage

    init(_ cgImage: CGImage) {
        self.cgImage = cgImage
    }
}

/// Pictures for the grid, fast enough for tens of thousands of photos: decoded pictures stay in
/// memory, the small JPEGs on disk by their SHA-256, and what is missing is fetched from the server
/// in bulk (many cells asking at once become one request). Decoding happens off the main thread and
/// scales to the size the cell shows, so scrolling never waits for it. Only a few pictures are
/// decoded at once, those a cell waits for before those fetched ahead; two asking for the same one
/// share it, and what nobody wants anymore is not made.
public actor ImagePipeline {
    /// Decoded pictures by SHA-256 (or asset id) and size. Thread-safe on its own, so a cell can
    /// look into it synchronously and show a picture in the same frame.
    private nonisolated(unsafe) let memory = NSCache<NSString, DecodedImage>()
    private var loader: ThumbnailLoader
    /// Waiting for the next request to the server, by asset id and then by picture.
    private var waiting: [String: (asset: LocalAsset, callers: [String: CheckedContinuation<URL?, Never>])] = [:]
    private var flushing = false
    /// Where versions made with a model come from (they are shown instead of the thumbnail).
    private var versions: MediaFiles?

    /// One picture being made.
    private struct Job {
        /// Tells it from an earlier job for the same picture, which may still be on its way out.
        let number: Int
        let asset: LocalAsset
        let pixels: Int
        /// Those who wait for it (cells that are there to be seen).
        var waiters: [Int: CheckedContinuation<DecodedImage?, Never>] = [:]
        /// Asked for ahead of time, and not taken back.
        var prefetched = false
        /// Its file, once it waits for a decoder.
        var file: URL?

        var wanted: Bool { prefetched || !waiters.isEmpty }
    }
    private var jobs: [String: Job] = [:]
    /// Jobs with their file, waiting for a decoder, in the order they got it.
    private var ready: [String] = []
    private var decoding = 0
    private var lastNumber = 0
    private let maximumDecodes: Int
    private let hooks: Hooks

    /// What the tests take the place of.
    struct Hooks: Sendable {
        /// Lets requests to the server collect before they go out together.
        var batchPause: @Sendable () async -> Void = { try? await Task.sleep(for: ImagePipeline.batchDelay) }
        var load: @Sendable (ThumbnailLoader, [LocalAsset]) async -> [String: URL] = { await $0.load($1) }
        var decode: @Sendable (URL, Int, EditRecipe?) async -> DecodedImage? = {
            ImagePipeline.decode($0, pixels: $1, edit: $2)
        }
    }

    private enum Command: Sendable {
        case prefetch([LocalAsset], pixels: Int)
        case cancelPrefetch([LocalAsset], pixels: Int)
        case settled(CheckedContinuation<Void, Never>)
    }
    /// Prefetches and their cancelling, handled in the order they were asked for.
    private nonisolated let commands: AsyncStream<Command>.Continuation

    public func use(versions: MediaFiles) {
        self.versions = versions
    }

    /// How long requests are collected before they go out together.
    static let batchDelay = Duration.milliseconds(15)

    /// Decodes at once: enough to keep up with scrolling, with cores left for the screen.
    public static var standardDecodes: Int { max(2, min(ProcessInfo.processInfo.activeProcessorCount - 2, 4)) }

    public init(loader: ThumbnailLoader, memoryLimitBytes: Int = 96 << 20) {
        self.init(loader: loader, memoryLimitBytes: memoryLimitBytes, maximumDecodes: Self.standardDecodes)
    }

    init(
        loader: ThumbnailLoader, memoryLimitBytes: Int = 96 << 20, maximumDecodes: Int, hooks: Hooks = Hooks()
    ) {
        self.loader = loader
        self.maximumDecodes = maximumDecodes
        self.hooks = hooks
        memory.totalCostLimit = memoryLimitBytes
        let (stream, commands) = AsyncStream.makeStream(of: Command.self)
        self.commands = commands
        Task { [weak self] in
            for await command in stream { await self?.handle(command) }
        }
    }

    deinit {
        commands.finish()
    }

    /// Another server connection (after signing in, or a different address).
    public func use(_ loader: ThumbnailLoader) {
        self.loader = loader
    }

    public nonisolated static func key(_ asset: LocalAsset, pixels: Int) -> NSString {
        // An edited photo is another picture.
        let edit = asset.edit.map { "-e\($0.hashValue)" } ?? ""
        let version = asset.shownVersion.map { "-v\($0.sha256)" } ?? ""
        return "\(asset.thumbnailSha256 ?? asset.id)-\(pixels)\(edit)\(version)" as NSString
    }

    /// The picture if it is decoded already; never waits.
    public nonisolated func cached(_ asset: LocalAsset, pixels: Int) -> DecodedImage? {
        memory.object(forKey: Self.key(asset, pixels: pixels))
    }

    /// The asset's thumbnail scaled so its longer side is at most `pixels`; `nil` when there is
    /// none, or the task asking was cancelled.
    public func image(for asset: LocalAsset, pixels: Int) async -> DecodedImage? {
        let key = Self.key(asset, pixels: pixels)
        if let found = memory.object(forKey: key) { return found }
        let name = key as String
        lastNumber += 1
        let waiter = lastNumber
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                if Task.isCancelled {
                    continuation.resume(returning: nil)
                } else {
                    want(asset, pixels: pixels, key: name) { $0.waiters[waiter] = continuation }
                }
            }
        } onCancel: {
            Task { await self.leave(name, waiter: waiter) }
        }
    }

    /// Gets pictures ready that will be needed soon (cells about to scroll in).
    public nonisolated func prefetch(_ assets: [LocalAsset], pixels: Int) {
        commands.yield(.prefetch(assets, pixels: pixels))
    }

    /// They won't be needed after all. A picture a cell waits for is still made.
    public nonisolated func cancelPrefetch(_ assets: [LocalAsset], pixels: Int) {
        commands.yield(.cancelPrefetch(assets, pixels: pixels))
    }

    public nonisolated func forgetDecoded() {
        memory.removeAllObjects()
    }

    private func handle(_ command: Command) {
        switch command {
        case .prefetch(let assets, let pixels):
            for asset in assets where cached(asset, pixels: pixels) == nil {
                want(asset, pixels: pixels, key: Self.key(asset, pixels: pixels) as String) { $0.prefetched = true }
            }
        case .cancelPrefetch(let assets, let pixels):
            for asset in assets {
                let key = Self.key(asset, pixels: pixels) as String
                jobs[key]?.prefetched = false
                drop(key)
            }
        case .settled(let continuation):
            continuation.resume()
        }
    }

    /// Joins the job for this picture, starting it if there is none.
    private func want(_ asset: LocalAsset, pixels: Int, key: String, _ join: (inout Job) -> Void) {
        if jobs[key] != nil {
            join(&jobs[key]!)
            return
        }
        lastNumber += 1
        var job = Job(number: lastNumber, asset: asset, pixels: pixels)
        join(&job)
        jobs[key] = job
        let number = job.number
        Task(priority: job.waiters.isEmpty ? .utility : .userInitiated) { await locate(key, number: number) }
    }

    private func leave(_ key: String, waiter: Int) {
        guard let continuation = jobs[key]?.waiters.removeValue(forKey: waiter) else { return }
        continuation.resume(returning: nil)
        drop(key)
    }

    /// A job nobody wants anymore goes if it has not cost much yet: waiting for a decoder, or
    /// for the next request to the server (which then doesn't ask for it). What is being fetched
    /// or decoded already is finished, and can be joined again.
    private func drop(_ key: String) {
        guard let job = jobs[key], !job.wanted else { return }
        if let index = ready.firstIndex(of: key) {
            ready.remove(at: index)
        } else if let continuation = waiting[job.asset.id]?.callers.removeValue(forKey: key) {
            if waiting[job.asset.id]?.callers.isEmpty == true { waiting[job.asset.id] = nil }
            continuation.resume(returning: nil)
        } else {
            return
        }
        jobs[key] = nil
    }

    /// Gets the file the picture is decoded from, then lines the job up for a decoder.
    private func locate(_ key: String, number: Int) async {
        guard let job = jobs[key], job.number == number else { return }
        let asset = job.asset
        var url: URL?
        if job.wanted {
            if let version = asset.shownVersion, let versions {
                // A version made with a model is the picture now.
                url = versions.cachedVersion(version)
                if url == nil { url = try? await versions.version(version) }
            }
            if url == nil { url = loader.cached(asset) }
            // Taken back while the version was on its way: the server is not asked.
            if url == nil, jobs[key]?.number == number, jobs[key]?.wanted == true {
                url = await fetch(asset, key: key)
            }
        }
        guard let job = jobs[key], job.number == number else { return }
        guard job.wanted else {
            jobs[key] = nil
            return
        }
        guard let url else {
            finish(key, with: nil)
            return
        }
        jobs[key]?.file = url
        ready.append(key)
        decodeNext()
    }

    /// Fills the free decoders: a cell that waits comes before a picture fetched ahead.
    private func decodeNext() {
        while decoding < maximumDecodes, !ready.isEmpty {
            let index = ready.firstIndex { jobs[$0]?.waiters.isEmpty == false } ?? ready.startIndex
            let key = ready.remove(at: index)
            guard let job = jobs[key], let url = job.file else { continue }
            decoding += 1
            let (pixels, edit, decode) = (job.pixels, job.asset.edit, hooks.decode)
            // Also those fetched ahead: a cell may join one while it is decoded.
            Task.detached(priority: .userInitiated) {
                let decoded = await decode(url, pixels, edit)
                await self.decoded(key, decoded)
            }
        }
    }

    private func decoded(_ key: String, _ image: DecodedImage?) {
        decoding -= 1
        if let image {
            memory.setObject(image, forKey: key as NSString, cost: image.cgImage.bytesPerRow * image.cgImage.height)
        }
        finish(key, with: image)
        decodeNext()
    }

    private func finish(_ key: String, with image: DecodedImage?) {
        guard let job = jobs.removeValue(forKey: key) else { return }
        for waiter in job.waiters.values { waiter.resume(returning: image) }
    }

    private func fetch(_ asset: LocalAsset, key: String) async -> URL? {
        await withCheckedContinuation { continuation in
            waiting[asset.id, default: (asset, [:])].callers[key] = continuation
            if !flushing {
                flushing = true
                Task {
                    await hooks.batchPause()
                    await flush()
                }
            }
        }
    }

    private func flush() async {
        let batch = waiting
        waiting = [:]
        flushing = false
        guard !batch.isEmpty else { return }
        let found = await hooks.load(loader, batch.values.map(\.asset))
        for (id, entry) in batch {
            for caller in entry.callers.values {
                caller.resume(returning: found[id])
            }
        }
    }

    // MARK: For the tests

    /// Returns once every prefetch and cancelling asked for so far has been handled.
    nonisolated func settle() async {
        await withCheckedContinuation { continuation in _ = commands.yield(.settled(continuation)) }
    }

    /// Pictures being made, those waiting for a decoder, and how many wait for one picture.
    var jobCount: Int { jobs.count }
    var readyCount: Int { ready.count }
    var waitingForRequest: Int { waiting.count }
    var callersForRequest: Int { waiting.values.reduce(0) { $0 + $1.callers.count } }
    func waiterCount(_ asset: LocalAsset, pixels: Int) -> Int {
        jobs[Self.key(asset, pixels: pixels) as String]?.waiters.count ?? 0
    }

    /// Shared by everything that applies edits: Core Image keeps its caches in it.
    public nonisolated static var editContext: CIContext { SharedContext.shared.context }

    /// Decodes a picture and applies an edit to it (light, colour, crop and turn), at no more
    /// than `pixels` on its longer side.
    public nonisolated static func decode(_ url: URL, pixels: Int, edit: EditRecipe?) -> DecodedImage? {
        guard let edit, !edit.isEmpty else { return decode(url, pixels: pixels) }
        // Read a little larger: a crop keeps only part of it.
        guard let plain = decode(url, pixels: pixels * 2) else { return nil }
        let aux: (depth: CIImage?, matte: CIImage?) =
            edit.hasPortraitEdit ? PortraitRenderer.extractAuxiliary(from: url) : (nil, nil)
        var edited = EditRenderer.apply(
            edit, to: CIImage(cgImage: plain.cgImage), depthMap: aux.depth, matte: aux.matte)
        let longest = max(edited.extent.width, edited.extent.height)
        if longest > CGFloat(pixels) {
            let scale = CGFloat(pixels) / longest
            edited = edited.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        }
        guard let image = editContext.createCGImage(edited, from: edited.extent.integral) else { return plain }
        return DecodedImage(image)
    }

    /// Decodes a JPEG (or any picture ImageIO reads) at no more than `pixels` on its longer side.
    public nonisolated static func decode(_ url: URL, pixels: Int) -> DecodedImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary)
        else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: pixels,
            // Decoded now, here, instead of later on the main thread while drawing.
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return DecodedImage(image)
    }
}

/// A Core Image context is safe to use from any thread (Apple says so; older SDKs don't mark it).
final class SharedContext: @unchecked Sendable {
    static let shared = SharedContext()
    let context = CIContext(options: [.cacheIntermediates: false])
}
