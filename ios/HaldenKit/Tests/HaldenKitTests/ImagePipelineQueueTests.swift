import CoreGraphics
import Foundation
import Synchronization
import Testing

@testable import HaldenKit

/// Decoding and asking the server, as slow as the test wants them.
private final class Slow: Sendable {
    struct State {
        var decoding: [String: [CheckedContinuation<Void, Never>]] = [:]
        /// Every decode that started, by file name, in order.
        var decoded: [String] = []
        var batches: [CheckedContinuation<Void, Never>] = []
        /// What each request to the server asked for.
        var asked: [[String]] = []
    }
    let state = Mutex(State())
    /// With `false` requests to the server go out at once.
    let holdsBatches: Bool

    init(holdsBatches: Bool = false) { self.holdsBatches = holdsBatches }

    var hooks: ImagePipeline.Hooks {
        var hooks = ImagePipeline.Hooks()
        hooks.batchPause = { [self] in
            if holdsBatches {
                await withCheckedContinuation { next in state.withLock { $0.batches.append(next) } }
            }
        }
        hooks.load = { [self] _, assets in
            state.withLock { $0.asked.append(assets.map(\.id).sorted()) }
            return Dictionary(uniqueKeysWithValues: assets.map { ($0.id, URL(filePath: "/\($0.id)")) })
        }
        hooks.decode = { [self] url, _, _ in
            let name = url.lastPathComponent
            await withCheckedContinuation { next in
                state.withLock {
                    $0.decoded.append(name)
                    $0.decoding[name, default: []].append(next)
                }
            }
            return Self.picture()
        }
        return hooks
    }

    static func picture() -> DecodedImage {
        let context = CGContext(
            data: nil, width: 2, height: 2, bitsPerComponent: 8, bytesPerRow: 8, space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        return DecodedImage(context.makeImage()!)
    }

    var decoded: [String] { state.withLock { $0.decoded } }
    var asked: [[String]] { state.withLock { $0.asked } }
    var batchesWaiting: Int { state.withLock { $0.batches.count } }

    func finish(_ name: String) {
        state.withLock { $0.decoding.removeValue(forKey: name) }?.forEach { $0.resume() }
    }

    func finishAll() {
        let waiting = state.withLock { state in
            defer { state.decoding = [:] }
            return state.decoding.values.flatMap { $0 }
        }
        waiting.forEach { $0.resume() }
    }

    func sendBatches() {
        let waiting = state.withLock { state in
            defer { state.batches = [] }
            return state.batches
        }
        waiting.forEach { $0.resume() }
    }
}

private final class Answer: Sendable {
    let value = Mutex<Bool?>(nil)
}

@Suite(.timeLimit(.minutes(1))) struct ImagePipelineQueueTests {
    private func asset(_ id: String) -> LocalAsset {
        LocalAsset(id: id, kind: "photo", takenAt: 1)
    }

    private func pipeline(_ slow: Slow, decodes: Int = 1) throws -> ImagePipeline {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let files = try FileLocations(root: root, caches: root.appendingPathComponent("caches"))
        return ImagePipeline(
            loader: ThumbnailLoader(files: files, client: nil), maximumDecodes: decodes, hooks: slow.hooks)
    }

    private func request(_ pipeline: ImagePipeline, _ asset: LocalAsset) -> Task<Bool, Never> {
        Task { await pipeline.image(for: asset, pixels: 10) != nil }
    }

    /// What a request came back with; `nil` (and a failure) when it never does.
    private func answer(_ task: Task<Bool, Never>) async -> Bool? {
        let box = Answer()
        Task {
            let value = await task.value
            box.value.withLock { $0 = value }
        }
        await eventually { box.value.withLock { $0 != nil } }
        return box.value.withLock { $0 }
    }

    @Test func twoAskingForOnePictureShareOneDecode() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow, decodes: 4)
        let a = asset("a")
        let first = request(pipeline, a)
        let second = request(pipeline, a)
        await eventually { await pipeline.waiterCount(a, pixels: 10) == 2 && slow.decoded.count == 1 }
        slow.finish("a")
        #expect(await answer(first) == true)
        #expect(await answer(second) == true)
        #expect(slow.decoded == ["a"])
        #expect(await pipeline.jobCount == 0)
    }

    @Test func onlySoManyAreDecodedAtOnceAndWaitingCellsGoFirst() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow, decodes: 2)
        pipeline.prefetch([asset("p1"), asset("p2")], pixels: 10)
        await eventually { slow.decoded.count == 2 }
        pipeline.prefetch([asset("p3"), asset("p4")], pixels: 10)
        await eventually { await pipeline.readyCount == 2 }
        let seen = request(pipeline, asset("v"))
        await eventually { await pipeline.readyCount == 3 }
        for _ in 0..<100 { await Task.yield() }
        #expect(slow.decoded.sorted() == ["p1", "p2"], "no more than two at once")
        slow.finish("p1")
        await eventually { slow.decoded.count == 3 }
        #expect(slow.decoded.last == "v", "before those fetched ahead")
        await eventually {
            slow.finishAll()
            return await pipeline.jobCount == 0
        }
        #expect(await answer(seen) == true)
    }

    @Test func aPrefetchTakenBackIsNeverDecoded() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow)
        pipeline.prefetch([asset("first")], pixels: 10)
        await eventually { slow.decoded.count == 1 }
        pipeline.prefetch([asset("late")], pixels: 10)
        await eventually { await pipeline.readyCount == 1 }
        pipeline.cancelPrefetch([asset("late")], pixels: 10)
        await pipeline.settle()
        #expect(await pipeline.readyCount == 0)
        slow.finish("first")
        await eventually { await pipeline.jobCount == 0 }
        #expect(slow.decoded == ["first"])
    }

    @Test func aCellThatJoinedAPrefetchKeepsItsPictureWhenItIsTakenBack() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow)
        pipeline.prefetch([asset("first")], pixels: 10)
        await eventually { slow.decoded.count == 1 }
        let a = asset("a")
        pipeline.prefetch([a], pixels: 10)
        await eventually { await pipeline.readyCount == 1 }
        let seen = request(pipeline, a)
        await eventually { await pipeline.waiterCount(a, pixels: 10) == 1 }
        pipeline.cancelPrefetch([a], pixels: 10)
        await pipeline.settle()
        slow.finish("first")
        await eventually { slow.decoded.count == 2 }
        slow.finish("a")
        #expect(await answer(seen) == true)
    }

    @Test func aCancelledRequestEndsAtOnceAndTheOtherOneGoesOn() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow)
        let a = asset("a")
        let gone = request(pipeline, a)
        let staying = request(pipeline, a)
        await eventually { await pipeline.waiterCount(a, pixels: 10) == 2 && slow.decoded.count == 1 }
        gone.cancel()
        // The decode is still held: the answer must not wait for it.
        #expect(await answer(gone) == false)
        #expect(await pipeline.waiterCount(a, pixels: 10) == 1)
        slow.finish("a")
        #expect(await answer(staying) == true)
    }

    @Test func aTaskCancelledBeforeAskingStartsNothing() async throws {
        let slow = Slow()
        let pipeline = try pipeline(slow)
        let asset = asset("a")
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await pipeline.image(for: asset, pixels: 10) != nil
        }
        #expect(await answer(task) == false)
        #expect(await pipeline.jobCount == 0)
        #expect(slow.decoded == [])
    }

    @Test func whatIsTakenBackBeforeTheRequestGoesOutIsNotAskedFor() async throws {
        let slow = Slow(holdsBatches: true)
        let pipeline = try pipeline(slow)
        pipeline.prefetch([asset("kept"), asset("back")], pixels: 10)
        let cell = asset("cell")
        let gone = request(pipeline, cell)
        await eventually { await pipeline.waitingForRequest == 3 && slow.batchesWaiting == 1 }
        pipeline.cancelPrefetch([asset("back")], pixels: 10)
        await pipeline.settle()
        gone.cancel()
        #expect(await answer(gone) == false)
        await eventually { await pipeline.jobCount == 1 }
        slow.sendBatches()
        await eventually { slow.decoded == ["kept"] }
        #expect(slow.asked == [["kept"]])
        slow.finish("kept")
        await eventually { await pipeline.jobCount == 0 }
    }

    @Test func askingAgainAfterTakingBackGetsThePicture() async throws {
        let slow = Slow(holdsBatches: true)
        let pipeline = try pipeline(slow)
        let a = asset("a")
        pipeline.prefetch([a], pixels: 10)
        await eventually { await pipeline.waitingForRequest == 1 }
        pipeline.cancelPrefetch([a], pixels: 10)
        await pipeline.settle()
        // Right away, while the job that was dropped has not wound down yet.
        let seen = request(pipeline, a)
        await eventually { await pipeline.waitingForRequest == 1 }
        await eventually {
            slow.sendBatches()
            return slow.decoded.count == 1
        }
        slow.finish("a")
        #expect(await answer(seen) == true)
        #expect(slow.decoded == ["a"])
        #expect(await pipeline.jobCount == 0)
    }

    @Test func oneRequestAsksForManyAndEveryoneHearsBack() async throws {
        let slow = Slow(holdsBatches: true)
        let pipeline = try pipeline(slow, decodes: 4)
        let requests = ["a", "b", "c"].map { request(pipeline, asset($0)) }
        // The same photo at another size waits for the same request.
        let large = Task { await pipeline.image(for: asset("a"), pixels: 20) != nil }
        await eventually { await pipeline.jobCount == 4 && slow.batchesWaiting == 1 }
        await eventually { await pipeline.callersForRequest == 4 }
        slow.sendBatches()
        await eventually {
            slow.finishAll()
            return await pipeline.jobCount == 0
        }
        for task in requests { #expect(await answer(task) == true) }
        #expect(await answer(large) == true)
        #expect(slow.asked == [["a", "b", "c"]])
    }
}
