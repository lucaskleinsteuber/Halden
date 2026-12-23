import Foundation

/// Who waits for the first picture after the camera started or changed, and since when. A frame
/// captured before that (still on its way while the camera was being set up) doesn't count, so
/// neither the blur nor a measurement ends before the new picture is there.
public struct FirstFrameWaiters<Waiter> {
    private var waiting: [(since: Double, waiter: Waiter)] = []

    public init() {}

    public var isEmpty: Bool { waiting.isEmpty }

    /// `since` and the frames' times are seconds on the same clock.
    public mutating func add(_ waiter: Waiter, since: Double) {
        waiting.append((since, waiter))
    }

    /// Those a frame captured at `time` satisfies, in the order they came; the others stay.
    public mutating func take(frameCapturedAt time: Double) -> [Waiter] {
        guard !waiting.isEmpty else { return [] }
        let due = waiting.filter { time >= $0.since }.map(\.waiter)
        waiting.removeAll { time >= $0.since }
        return due
    }
}

extension FirstFrameWaiters: Sendable where Waiter: Sendable {}
