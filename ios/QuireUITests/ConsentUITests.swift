// PI24: the desktop's "Read more" guidance on the phone, from Settings and from the reminder.

import XCTest

final class ConsentUITests: XCTestCase {
    @MainActor func testTheGuidanceOpensFromSettingsWithLinesToCopy() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launch()
        app.buttons["Settings"].tap()
        app.buttons["Privacy"].tap()
        let guide = app.buttons["Read the guidance"]
        for _ in 0..<6 where !guide.isHittable { app.swipeUp(velocity: .slow) }
        guide.tap()
        XCTAssertTrue(app.staticTexts["Why it matters"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["This page is general guidance, not legal advice."].exists || { app.swipeUp(); return app.staticTexts["This page is general guidance, not legal advice."].exists }())
        let copy = app.buttons["Copy the spoken line"]
        XCTAssertTrue(copy.exists)
        copy.tap()
        XCTAssertTrue(app.buttons["Spoken line copied"].waitForExistence(timeout: 2))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "consent-guide"
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testTheReminderLeadsToTheGuidance() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        // No real model in the folder, and the microphone no longer waits for one (plan PAD10)
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Read more"].waitForExistence(timeout: 5))
        app.buttons["Read more"].tap()
        XCTAssertTrue(app.staticTexts["What to do"].waitForExistence(timeout: 5))
    }

    /// "Never show this again" was for good: nothing in Settings brought the reminder back
    @MainActor func testAReminderTurnedOffForGoodComesBackFromSettings() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        let never = app.switches["Never show this again"]
        XCTAssertTrue(never.waitForExistence(timeout: 5))
        never.switches.firstMatch.tap()
        app.buttons["Got it"].tap()
        // Kept over a restart, and turned on again in Settings
        app.terminate()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = nil
        app.launch()
        app.buttons["Settings"].tap()
        app.buttons["Privacy"].tap()
        let reminder = app.switches["Remind me to tell people"]
        for _ in 0..<6 where !reminder.isHittable { app.swipeUp(velocity: .slow) }
        XCTAssertEqual(reminder.value as? String, "0")
        (reminder.switches.firstMatch.exists ? reminder.switches.firstMatch : reminder).tap()
        XCTAssertEqual(reminder.value as? String, "1")
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "settings-reminder"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// A bookmark says it was made, on the recording screen
    @MainActor func testABookmarkSaysItWasMade() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 5))
        app.buttons["Got it"].tap()
        app.buttons["Bookmark this moment"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Bookmarked at'")).firstMatch.waitForExistence(timeout: 3))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "bookmark-made"
        shot.lifetime = .keepAlways
        add(shot)
    }
    @MainActor func testALineTheModelWasUnsureOfSaysSo() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 5))
        app.buttons["Got it"].tap()
        // The stand-in model is a little unsure of its second line and very unsure of its fourth
        let marked = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'costs forty pounds to fix. The model was a little unsure of this line'")).firstMatch
        XCTAssertTrue(marked.waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'by Friday. The model was very unsure of this line'")).firstMatch.waitForExistence(timeout: 20))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "unsure-lines"
        shot.lifetime = .keepAlways
        add(shot)
    }
    @MainActor func testTheLanguageCanBeChangedWhileRecording() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launchEnvironment["QUIRE_PRETEND_LANGUAGES"] = "en-US,de-DE,fr-FR"
        app.launchArguments += ["-speechModel", "apple", "-appleSpeechLanguage", "en-US"]
        app.launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 5))
        app.buttons["Got it"].tap()
        let language = app.buttons["Language of this recording"]
        XCTAssertTrue(language.waitForExistence(timeout: 10))
        XCTAssertEqual(language.value as? String, "English (United States)")
        language.tap()
        let german = app.buttons["German (Germany)"]
        XCTAssertTrue(german.waitForExistence(timeout: 5))
        let open = XCTAttachment(screenshot: app.screenshot())
        open.name = "recording-language-menu"
        open.lifetime = .keepAlways
        add(open)
        german.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label == 'Language of this recording' AND value == 'German (Germany)'")).firstMatch.waitForExistence(timeout: 5))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "recording-language"
        shot.lifetime = .keepAlways
        add(shot)
    }
}
