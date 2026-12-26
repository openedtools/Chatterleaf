// The Lock Screen card (plan AB), on iOS's own Lock Screen and Dynamic Island, with a pretend
// microphone. Whether iOS gives the real microphone back on a locked phone needs a real iPhone.

import XCTest

final class RecordingCardUITests: XCTestCase {
    private var springboard: XCUIApplication { XCUIApplication(bundleIdentifier: "com.apple.springboard") }

    @MainActor private func record() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        app.buttons["Record"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Start recording"].waitForExistence(timeout: 5))
        app.buttons["Start recording"].tap()
        let gotIt = app.buttons["Got it"]
        if gotIt.waitForExistence(timeout: 5) { gotIt.tap() }
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 5))
        return app
    }

    /// PAD10: the paper recording screen says what it is doing
    @MainActor func testTheRecordingScreenSaysRecordingThenPaused() {
        let app = record()
        XCTAssertTrue(app.staticTexts["Recording"].waitForExistence(timeout: 5), "a serif Recording heading")
        XCTAssertTrue(app.staticTexts["New Recording"].exists, "the meeting's name under it")
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.staticTexts["Paused"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Resume"].exists)
        keep("recording-paused")
        app.buttons["Resume"].tap()
        XCTAssertTrue(app.staticTexts["Recording"].waitForExistence(timeout: 5))
        sleep(4)
        keep("recording")
        app.buttons["Stop"].firstMatch.tap()
    }

    @MainActor private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The side button, which XCTest has no public name for
    @MainActor private func pressSideButton() {
        XCUIDevice.shared.perform(NSSelectorFromString("pressLockButton"))
        sleep(2)
    }

    @MainActor private func lockAndLook() {
        pressSideButton()
        pressSideButton()
    }

    @MainActor func testTheLockScreenShowsTheRecordingAndPausesIt() {
        let app = record()
        sleep(3)
        XCUIDevice.shared.press(.home)
        sleep(2)
        keep("card-island")
        // Held down it opens; on a phone without a Dynamic Island this does nothing
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.035)).press(forDuration: 1.2)
        sleep(1)
        keep("card-island-open")
        lockAndLook()
        let pause = springboard.buttons["Pause recording"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10), "the card is on the Lock Screen")
        // iOS asks once whether the app's cards may stay
        if springboard.buttons["Allow"].exists { springboard.buttons["Allow"].tap() }
        keep("card-recording")
        pause.tap()
        let resume = springboard.buttons["Resume recording"]
        XCTAssertTrue(resume.waitForExistence(timeout: 10), "paused without unlocking")
        keep("card-paused")
        resume.tap()
        XCTAssertTrue(pause.waitForExistence(timeout: 10), "and going again")
        pause.tap()
        XCTAssertTrue(resume.waitForExistence(timeout: 10))
        app.activate()
        XCTAssertTrue(app.buttons["Resume"].waitForExistence(timeout: 10), "the app agrees that it is paused")
        app.buttons["Stop"].firstMatch.tap()
        sleep(3)
        lockAndLook()
        XCTAssertFalse(resume.exists, "the card leaves when the person stops")
        keep("card-gone")
    }

    /// The owner wants the timer, never "Is it still recording?". If the app is ended mid-recording,
    /// the card says what happened once the app is opened again
    @MainActor func testACardLeftByAnEndedAppSaysSo() {
        let app = record()
        XCUIDevice.shared.press(.home)
        lockAndLook()
        XCTAssertTrue(springboard.buttons["Pause recording"].waitForExistence(timeout: 10))
        if springboard.buttons["Allow"].exists { springboard.buttons["Allow"].tap() }
        app.terminate()
        // The screen sleeps by itself meanwhile, so one press wakes it
        pressSideButton()
        sleep(110)
        pressSideButton()
        XCTAssertTrue(springboard.staticTexts["Recording"].waitForExistence(timeout: 20), "the timer stays")
        XCTAssertFalse(springboard.staticTexts["Open Chatterleaf to check"].exists)
        keep("card-quiet")
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = nil
        app.launch()
        sleep(2)
        lockAndLook()
        XCTAssertTrue(springboard.staticTexts["Open Chatterleaf to see it"].waitForExistence(timeout: 10))
        keep("card-stopped")
    }
}
