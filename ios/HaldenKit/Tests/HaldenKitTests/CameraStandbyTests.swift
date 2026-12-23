import Foundation
import Testing

@testable import HaldenKit

/// How long the camera stays ready after its screen was left, and which frame counts as the first.
@Suite struct CameraStandbyTests {
    @Test func staysReadyForTheChosenTimeThenStops() {
        var standby = CameraStandby()
        #expect(standby.hidden(keepFor: 10, allowed: true) == .stopAfter(seconds: 10))
        #expect(standby.isWaiting)
        #expect(standby.timeIsUp() == .stopNow)
        #expect(!standby.isWaiting)
        #expect(standby.timeIsUp() == .none)
    }

    @Test func comingBackCancelsTheStop() {
        var standby = CameraStandby()
        #expect(standby.shown() == .none)
        _ = standby.hidden(keepFor: 10, allowed: true)
        #expect(standby.shown() == .cancelStop)
        // A timer that fires all the same must not stop the camera that is on screen.
        #expect(standby.timeIsUp() == .none)
    }

    @Test func offOrNotAllowedStopsAtOnce() {
        var standby = CameraStandby()
        #expect(standby.hidden(keepFor: 0, allowed: true) == .stopNow)
        #expect(standby.hidden(keepFor: -1, allowed: true) == .stopNow)
        #expect(standby.hidden(keepFor: .infinity, allowed: true) == .stopNow)
        #expect(standby.hidden(keepFor: 10, allowed: false) == .stopNow)
        #expect(!standby.isWaiting)
    }

    @Test func leavingTheForegroundStopsAWaitingCamera() {
        var standby = CameraStandby()
        _ = standby.hidden(keepFor: 10, allowed: true)
        #expect(standby.leftForeground() == .stopNow)
        #expect(!standby.isWaiting)
        #expect(standby.timeIsUp() == .none)
    }

    @Test func aCameraOnScreenIsNotStoppedWhenTheAppResigns() {
        var standby = CameraStandby()
        _ = standby.shown()
        #expect(standby.leftForeground() == .none)
        // Left while the app is in the background: nothing to keep ready.
        #expect(standby.hidden(keepFor: 10, allowed: true) == .stopNow)
        standby.returnedToForeground()
        #expect(standby.hidden(keepFor: 10, allowed: true) == .stopAfter(seconds: 10))
    }

    @Test func signingOutStopsNowOrAsSoonAsTheScreenIsLeft() {
        var waiting = CameraStandby()
        _ = waiting.hidden(keepFor: 10, allowed: true)
        #expect(waiting.signedOut() == .stopNow)

        var onScreen = CameraStandby()
        _ = onScreen.shown()
        #expect(onScreen.signedOut() == .none)
        #expect(onScreen.hidden(keepFor: 10, allowed: true) == .stopNow)
        // Signed in again and back on the camera: it is kept ready as before.
        _ = onScreen.shown()
        #expect(onScreen.hidden(keepFor: 10, allowed: true) == .stopAfter(seconds: 10))
    }

    @Test func onlyAFrameCapturedAfterTheChangeCountsAsFirst() {
        var waiters = FirstFrameWaiters<Int>()
        waiters.add(1, since: 100)
        #expect(waiters.take(frameCapturedAt: 99.9).isEmpty)
        #expect(!waiters.isEmpty)
        waiters.add(2, since: 100.5)
        #expect(waiters.take(frameCapturedAt: 100.2) == [1])
        #expect(waiters.take(frameCapturedAt: 100.5) == [2])
        #expect(waiters.isEmpty)
        #expect(waiters.take(frameCapturedAt: 200).isEmpty)
    }

    @Test func keepReadyIsTenSecondsByDefaultAndKept() throws {
        #expect(AppSettings().keepCameraReadySeconds == 10)
        let old = try JSONDecoder().decode(AppSettings.self, from: Data("{}".utf8))
        #expect(old.keepCameraReadySeconds == 10)
        var settings = AppSettings()
        settings.keepCameraReadySeconds = 30
        let again = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings))
        #expect(again.keepCameraReadySeconds == 30)
        let broken = try JSONDecoder().decode(
            AppSettings.self, from: Data(#"{"keepCameraReadySeconds":"long"}"#.utf8))
        #expect(broken.keepCameraReadySeconds == 10)
        // The camera takes nothing from this setting, so changing it rebuilds nothing.
        #expect(CameraChangeScope.between(AppSettings(), settings) == .none)
    }

    @Test func theCameraAimsForAFifthOfASecond() {
        for kind in [CameraTimingKind.open, .modeSwitch, .flip, .shutterToThumbnail] {
            #expect(kind.targetMilliseconds == 200)
        }
        #expect(CameraTimingKind.look.targetMilliseconds == 34)
        #expect(CameraTimingKind.shutterToReady.targetMilliseconds == 150)
        // The parts of opening the camera are only shown, not judged.
        for kind in [CameraTimingKind.configure, .audioSession, .startRunning, .firstFrame] {
            #expect(kind.targetMilliseconds == nil)
        }
    }
}
