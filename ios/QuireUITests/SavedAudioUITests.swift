// Phase AC: after iOS ends the app in the middle of a recording, what was recorded can be found in
// Settings, transcribed again or shared. The speech model is not here, so the try says it failed.

import XCTest

final class SavedAudioUITests: XCTestCase {
    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testAudioOfARecordingTheAppWasEndedInIsFound() {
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
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 20))
        sleep(15)
        app.terminate()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = nil
        app.launch()
        app.tabBars.buttons["Settings"].tap()
        app.buttons["Privacy"].tap()
        let link = app.buttons["Show the audio"]
        for _ in 0..<6 where !link.isHittable { app.swipeUp() }
        link.tap()
        XCTAssertTrue(app.buttons["Share the audio"].firstMatch.waitForExistence(timeout: 10))
        keep(app, "saved-audio")
        app.buttons["Transcribe again"].firstMatch.tap()
        let said = app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'This audio could not be transcribed'")).firstMatch
        XCTAssertTrue(said.waitForExistence(timeout: 20))
        app.navigationBars.buttons.firstMatch.tap()
        app.navigationBars.buttons["Settings"].tap()
        app.buttons["Recording"].firstMatch.tap()
        let open = app.buttons["Open the recording report"]
        for _ in 0..<4 where !open.isHittable { app.swipeUp() }
        open.tap()
        let report = app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'What is saved here'")).firstMatch
        XCTAssertTrue(report.waitForExistence(timeout: 10))
        app.navigationBars.buttons.firstMatch.tap()
        app.tabBars.buttons["Meetings"].tap()
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'New recording'")).firstMatch.tap()
        XCTAssertTrue(app.buttons["Transcribe again"].waitForExistence(timeout: 10), "also on the meeting's own page")
        keep(app, "meeting-page")
    }
}
