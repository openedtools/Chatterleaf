// IQ3 (AC-IOS-11, F-IOS-AI-4): cloud summaries and Ask on screen, with a stand-in provider that
// answers in Google's shape without any network (QUIRE_CLOUD_STUB, debug builds only). The
// switch asks first, the key goes to the Keychain, each model shows its cost, and the summary
// and answer name the cloud model. All content is made up.

import RecordingKit
import XCTest

final class CloudUITests: XCTestCase {
    private let device = "dev-7e570002"

    private func vaultWithPhoneMeeting() throws -> String {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: copy)
        var session = RecordingSession(folder: copy, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        let lines = [
            "Welcome everyone, this is the pond committee.",
            "The water tap by the gate costs forty pounds to fix.",
            "We agreed to buy two benches for the pond.",
            "Sam will order the benches by Friday.",
        ]
        for (i, line) in lines.enumerated() { try session.add(text: line, start: Double(i * 20), end: Double(i * 20 + 15)) }
        try session.finish(at: Date().addingTimeInterval(-500), duration: 80)
        return copy.path
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func openSettings(_ app: XCUIApplication) {
        app.tabBars.buttons["Settings"].tap()
        // Left inside a section: back to the list
        if !app.navigationBars["Settings"].waitForExistence(timeout: 2) { app.navigationBars.buttons.firstMatch.tap() }
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
    }

    @MainActor private func scrollTo(_ element: XCUIElement, in app: XCUIApplication) {
        var tries = 0
        while !element.isHittable && tries < 8 {
            app.swipeUp()
            tries += 1
        }
        // Settings stays where it was left, so what is looked for can be above
        while !element.isHittable && tries < 16 {
            app.swipeDown()
            tries += 1
        }
    }

    /// A section of Settings, from its list
    @MainActor private func section(_ name: String, in app: XCUIApplication) {
        if app.navigationBars.buttons["Settings"].exists { app.navigationBars.buttons["Settings"].tap() }
        let row = app.buttons[name].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), name)
        row.tap()
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 5), name)
    }

    @MainActor func testSonioxIsOffUntilItIsChosenAndAllowedByName() throws {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launch()
        openSettings(app)
        section("Transcription", in: app)
        XCTAssertTrue(app.descendants(matching: .any)["speech-in-use"].label.contains("Parakeet v3, on this iPhone"), "the model in use is named")
        XCTAssertTrue(app.buttons["Parakeet v3"].isSelected)
        keep(app, "speech-models")
        let soniox = app.buttons["Soniox, sends audio"]
        scrollTo(soniox, in: app)
        soniox.tap()
        let question = app.alerts["Send audio to Soniox?"]
        XCTAssertTrue(question.waitForExistence(timeout: 5))
        XCTAssertTrue(question.staticTexts.containing(NSPredicate(format: "label CONTAINS 'no longer done only on this iPhone'")).firstMatch.exists)
        keep(app, "soniox-question")
        question.buttons["Don't allow"].tap()
        XCTAssertTrue(app.buttons["Parakeet v3"].waitForExistence(timeout: 5) && app.buttons["Parakeet v3"].isSelected, "no means no")
        soniox.tap()
        question.buttons["Allow"].tap()
        XCTAssertTrue(app.buttons["Stop sending audio to Soniox"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.secureTextFields["Soniox API key"].exists)
        XCTAssertTrue(app.descendants(matching: .any)["speech-in-use"].label.contains("Parakeet v3"), "without a key, the device goes on transcribing")
        keep(app, "soniox-settings")

        // A summary provider is asked about by name too
        section("Summaries", in: app)
        app.buttons["Gemini (Google)"].tap()
        XCTAssertTrue(app.alerts["Send meetings to Google?"].waitForExistence(timeout: 5))
    }

    @MainActor func testACloudModelSummarizesAndAnswersOnceTheSwitchIsOn() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = try vaultWithPhoneMeeting()
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_CLOUD_STUB"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))

        openSettings(app)
        section("Privacy", in: app)
        let toggle = app.switches["Send to cloud services"]
        XCTAssertTrue(toggle.waitForExistence(timeout: 5))
        XCTAssertEqual(toggle.value as? String, "0", "cloud services start off")
        XCTAssertTrue(app.descendants(matching: .any)["privacy-sentence"].firstMatch.label.contains("nothing is sent to cloud services"))
        keep(app, "privacy-settings")

        // Choosing a provider asks once, by name, with what is sent
        section("Summaries", in: app)
        app.buttons["Gemini (Google)"].tap()
        let named = app.alerts["Send meetings to Google?"]
        XCTAssertTrue(named.waitForExistence(timeout: 3))
        XCTAssertTrue(named.staticTexts.containing(NSPredicate(format: "label CONTAINS 'transcript, your notes and your questions to Google' AND label CONTAINS 'turns on cloud services'")).firstMatch.exists)
        named.buttons["Allow"].tap()

        // Each model's cost, and the cheapest named
        let cost = app.staticTexts["cloud-cost-line"]
        scrollTo(cost, in: app)
        XCTAssertTrue(cost.label.contains("for an hour-long meeting"), cost.label)
        XCTAssertTrue(cost.label.contains("Prices checked"), cost.label)

        // The key goes to the Keychain and is never shown again (a key left by an earlier run goes first)
        let key = app.secureTextFields["Google API key"]
        scrollTo(key, in: app)
        let leftover = app.buttons["Remove key"]
        if leftover.waitForExistence(timeout: 2) { leftover.tap() }
        XCTAssertTrue(app.buttons["Get a key"].waitForExistence(timeout: 3))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Add your Google key'")).firstMatch.exists)
        // The swipe can carry the field off the top, or under the title bar, where it still counts as
        // hittable but a tap lands on the bar and scrolls Settings to its top. Back in short steps.
        let bar = app.navigationBars["Summaries"]
        for _ in 0..<12 where !(key.exists && key.isHittable && key.frame.minY > bar.frame.maxY) {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4)).press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55)), withVelocity: .slow, thenHoldForDuration: 0.2)
        }
        key.tap()
        key.typeText("test-key-not-real")
        app.buttons["Save key"].tap()
        XCTAssertTrue(app.buttons["Remove key"].waitForExistence(timeout: 3))
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'test-key-not-real'")).firstMatch.exists)
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'sends the transcript and your notes to Google'")).firstMatch.exists)
        keep(app, "cloud-settings")
        app.buttons["Home"].tap()

        // Ask: the answer comes from the stand-in provider, with a time to tap
        app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        app.staticTexts["Pond benches"].tap()
        app.buttons["Ask about this meeting"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Answers are made by Google'")).firstMatch.waitForExistence(timeout: 3))
        let field = app.textFields["Question about this meeting"]
        field.tap()
        field.typeText("How much does the water tap cost?")
        app.buttons["Ask"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'forty pounds'")).firstMatch.waitForExistence(timeout: 10))
        let citation = app.buttons["Go to 00:20"]
        XCTAssertTrue(citation.exists, "a citation on a supplied line is kept")
        keep(app, "cloud-answer")
        if app.buttons["Done"].exists { app.buttons["Done"].tap() }

        // The summary names the cloud model, not this iPhone
        app.buttons["Summary"].tap()
        app.buttons["Summarize"].tap()
        XCTAssertTrue(app.staticTexts["AI generated by gemini-2.5-flash-lite."].waitForExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'agreed to buy two benches'")).firstMatch.exists)
        keep(app, "cloud-summary")

        // This summary alone in another language, asked for in the next one made
        let language = app.buttons["Language of this summary"]
        scrollTo(language, in: app)
        XCTAssertEqual(language.value as? String, "Auto")
        language.tap()
        let german = app.buttons["German"]
        for _ in 0..<6 where !(german.exists && german.isHittable) { app.swipeUp(velocity: .slow) }
        german.tap()
        XCTAssertTrue(language.waitForExistence(timeout: 5))
        XCTAssertEqual(language.value as? String, "German")
        keep(app, "summary-language")
        app.buttons["Summarize again"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'zwei Teichbaenke'")).firstMatch.waitForExistence(timeout: 15), "asked for in German")

        // Check transcript: says who it goes to, changes nothing by itself, and the same change in
        // two lines can be taken at once
        app.buttons["Transcript"].tap()
        app.buttons["Edit the transcript"].tap()
        XCTAssertTrue(app.staticTexts["Sends this transcript to Google. Nothing changes until you accept it."].waitForExistence(timeout: 5))
        app.buttons["Check for misheard words"].tap()
        let correction = app.textFields["Correction for pond"]
        XCTAssertTrue(correction.waitForExistence(timeout: 10))
        keep(app, "check-transcript")
        app.buttons["Skip"].firstMatch.tap()
        app.buttons["Skip"].firstMatch.tap()
        XCTAssertFalse(correction.exists)
        app.buttons["Accept all 2"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Nothing left to check."].waitForExistence(timeout: 5))
        keep(app, "check-accepted")
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'order the beeches by Friday'")).firstMatch.waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'The water tap by the gate'")).firstMatch.exists, "a skipped suggestion changes nothing")

        // Turning the switch off goes back to Apple's model, and the key can be removed
        var back = 0
        while !app.buttons["Settings"].exists && back < 4 {
            app.navigationBars.buttons.element(boundBy: 0).tap()
            back += 1
        }
        openSettings(app)
        section("Summaries", in: app)
        let remove = app.buttons["Remove key"]
        scrollTo(remove, in: app)
        remove.tap()
        XCTAssertTrue(app.buttons["Get a key"].waitForExistence(timeout: 3))
        section("Privacy", in: app)
        XCTAssertTrue(toggle.waitForExistence(timeout: 5))
        XCTAssertEqual(toggle.value as? String, "1", "allowing Google turned it on")
        toggle.tap()
        XCTAssertEqual(toggle.value as? String, "0")
        XCTAssertTrue(app.descendants(matching: .any)["privacy-sentence"].firstMatch.label.contains("nothing is sent to cloud services"))
    }
}
