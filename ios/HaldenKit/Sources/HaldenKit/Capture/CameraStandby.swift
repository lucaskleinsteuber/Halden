import Foundation

/// When the camera stops after its screen was left. It stays running for a short while, so coming
/// back shows the picture at once instead of after a cold start, but never once the app has left
/// the foreground or the person signed out. Only the decisions are here; the camera's model holds
/// the timer and stops the camera.
public struct CameraStandby: Equatable, Sendable {
    public enum Step: Equatable, Sendable {
        /// Leave the camera and any timer as they are.
        case none
        /// The camera is wanted again: forget the pending stop.
        case cancelStop
        /// Stop now (and forget a pending stop).
        case stopNow
        /// Keep the camera running, and stop it after this long unless it is wanted again.
        case stopAfter(seconds: Double)
    }

    /// The camera screen is hidden and the camera still runs.
    public private(set) var isWaiting = false
    private var inForeground = true
    private var stopWhenHidden = false

    public init() {}

    /// The camera screen is shown.
    public mutating func shown() -> Step {
        stopWhenHidden = false
        guard isWaiting else { return .none }
        isWaiting = false
        return .cancelStop
    }

    /// The camera screen was left. `seconds` is the setting (0 is off); `allowed` is false where
    /// the camera must not outlive its screen (the Lock Screen, Dual Capture).
    public mutating func hidden(keepFor seconds: Double, allowed: Bool) -> Step {
        guard allowed, inForeground, !stopWhenHidden, seconds > 0, seconds.isFinite else {
            isWaiting = false
            return .stopNow
        }
        isWaiting = true
        return .stopAfter(seconds: seconds)
    }

    /// The app resigned or went to the background. A camera on screen is left to the system,
    /// which interrupts it itself.
    public mutating func leftForeground() -> Step {
        inForeground = false
        return stopIfWaiting()
    }

    public mutating func returnedToForeground() {
        inForeground = true
    }

    /// Signing out: a waiting camera stops now, one still on screen stops as soon as it is left.
    public mutating func signedOut() -> Step {
        stopWhenHidden = true
        return stopIfWaiting()
    }

    /// The time given by `stopAfter` is over.
    public mutating func timeIsUp() -> Step {
        stopIfWaiting()
    }

    private mutating func stopIfWaiting() -> Step {
        guard isWaiting else { return .none }
        isWaiting = false
        return .stopNow
    }
}
