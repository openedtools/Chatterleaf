// AC-IOS-3 and F-IOS-AI-1, 2 on screen: a meeting this iPhone recorded, in a test vault, gets a
// summary and answers with times to tap, made by Apple's model on the device. Where the model is
// not available the app says why instead (PI18). All content is made up.

import RecordingKit
import VaultKit
import XCTest

final class AssistUITests: XCTestCase {
    private let device = "dev-7e570001"

    /// A copy of the shared fictional vault with one meeting recorded "on this iPhone"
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

    @MainActor private func launch() throws -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = try vaultWithPhoneMeeting()
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launch()
        return app
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testAQuestionIsAnsweredWithTimesToTapAndASummaryIsMade() throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))
        app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        app.staticTexts["Pond benches"].tap()
        XCTAssertTrue(app.staticTexts["Recorded on this iPhone."].waitForExistence(timeout: 5))

        // Copy in one tap, on every tab
        app.buttons["Copy the transcript"].tap()
        XCTAssertTrue(app.buttons["Transcript copied"].waitForExistence(timeout: 2))

        app.buttons["Ask about this meeting"].firstMatch.tap()
        let unavailable = app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Apple Intelligence'")).firstMatch
        if unavailable.waitForExistence(timeout: 2) {
            keep(app, "ask-unavailable")
            throw XCTSkip("Apple Intelligence is not on in this simulator; the app says why instead")
        }
        let field = app.textFields["Question about this meeting"]
        field.tap()
        field.typeText("How much does the water tap cost?")
        app.buttons["Ask"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'AI generated'")).firstMatch.waitForExistence(timeout: 60))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS[c] 'forty' OR label CONTAINS '40'")).firstMatch.exists)
        // The model is asked to cite, not forced to (as on the desktop): when it does, the time jumps to its line
        let citation = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Go to '")).firstMatch
        if citation.exists {
            citation.tap()
            XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'water tap by the gate'")).firstMatch.waitForExistence(timeout: 5))
        }
        keep(app, "ask-answer")

        if app.buttons["Done"].exists { app.buttons["Done"].tap() }
        app.buttons["Summary"].tap()
        app.buttons["Summarize"].tap()
        XCTAssertTrue(app.staticTexts["AI generated on this iPhone."].waitForExistence(timeout: 120))
        XCTAssertTrue(app.buttons["Summarize again"].exists)
        app.buttons["Copy the summary"].tap()
        XCTAssertTrue(app.buttons["Summary copied"].waitForExistence(timeout: 2))
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH '# '")).firstMatch.exists, "headings are drawn, not shown as #")
        app.swipeUp()
        keep(app, "summary")
    }

    @MainActor func testDesktopMeetingsCanBeAskedButNotSummarizedAgain() throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 10))
        app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.tap()
        app.staticTexts["Garden club budget"].tap()
        XCTAssertTrue(app.buttons["Ask about this meeting"].waitForExistence(timeout: 5), "Ask only reads (PI21)")
        app.buttons["Summary"].tap()
        XCTAssertFalse(app.buttons["Summarize again"].exists)
        XCTAssertFalse(app.buttons["Summarize"].exists, "desktop meetings keep their own summaries (PI20)")
    }
}

/// Continue recording (2026-12-01): a phone meeting offers it, the recording screen names the
/// meeting, and a start that fails (the simulator's stand-in model) leaves the meeting untouched.
final class ContinueUITests: XCTestCase {
    private let device = "dev-7e570003"

    @MainActor func testAPhoneMeetingCanBeContinuedAndAFailedStartChangesNothing() throws {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: copy)
        var session = RecordingSession(folder: copy, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        for (i, line) in ["Welcome to the pond committee.", "We agreed to buy two benches."].enumerated() {
            try session.add(text: line, start: Double(i * 20), end: Double(i * 20 + 15))
        }
        try session.finish(at: Date().addingTimeInterval(-500), duration: 40)

        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = copy.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launch()
        XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))
        app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        app.staticTexts["Pond benches"].tap()
        app.buttons["More"].tap()
        app.buttons["Continue recording"].tap()
        // The stand-in model cannot start, so the recording screen can come and go within a second;
        // the meeting must be exactly as it was
        _ = app.staticTexts["The recording could not start."].waitForExistence(timeout: 10)
        let note = try parseNote(Data(contentsOf: session.noteURL))
        XCTAssertEqual(note.title, "Pond benches")
        let ref = try XCTUnwrap(note.transcript)
        let (_, lines) = try parseSidecar(Data(contentsOf: copy.appendingPathComponent(ref.file)))
        XCTAssertEqual(lines.count, 2)

        // With a microphone that answers, the recording screen opens on that meeting and stays
        app.terminate()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))
        app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        app.staticTexts["Pond benches"].tap()
        app.buttons["More"].tap()
        app.buttons["Continue recording"].tap()
        XCTAssertTrue(app.staticTexts["Continuing \u{201C}Pond benches\u{201D}"].waitForExistence(timeout: 15))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "continue-recording"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Notes written before are still there once the meeting has been continued and stopped
    @MainActor func testContinuingAMeetingKeepsItsNotes() throws {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: vault)
        var session = RecordingSession(folder: vault, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        try session.add(text: "Welcome to the pond committee.", start: 0, end: 15)
        try session.finish(at: Date().addingTimeInterval(-500), duration: 40)
        let file = session.noteURL
        var note = try parseNote(Data(contentsOf: file))
        setNotes(&note, text: "Bring the plan.", now: Date(), deviceID: device)
        try Data(renderNote(note).utf8).write(to: file)

        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launchArguments += ["-nameMeetingsAutomatically", "0", "-summarizeWhenRecordingEnds", "0"]
        app.launch()
        let home = app.buttons["Continue \u{201C}Pond benches\u{201D}"]
        XCTAssertTrue(home.waitForExistence(timeout: 15))
        home.tap()
        let stop = app.buttons["Stop"]
        XCTAssertTrue(stop.waitForExistence(timeout: 10))
        if app.buttons["Got it"].waitForExistence(timeout: 2) { app.buttons["Got it"].tap() }
        Thread.sleep(forTimeInterval: 5)
        stop.tap()
        // Saved back into the vault: a higher revision, with the notes
        let before = note.rev
        let end = Date().addingTimeInterval(20)
        var after: Note?
        while Date() < end {
            after = try? parseNote(Data(contentsOf: file))
            if let after, after.rev > before, after.extra.contains(where: { $0.0 == "continued" }) { break }
            Thread.sleep(forTimeInterval: 0.3)
        }
        let saved = try XCTUnwrap(after)
        XCTAssertTrue(saved.extra.contains { $0.0 == "continued" }, "the meeting was continued")
        XCTAssertTrue(saved.body.contains("Bring the plan."), "its notes were kept")
    }
}

/// Copy options (2026-12-01): the Transcript tab offers timestamps and speaker names for Copy.
final class CopyOptionsUITests: XCTestCase {
    @MainActor func testTheTranscriptCopyHasChoicesThatStick() throws {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: copy)
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = copy.path
        app.launch()
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 10))
        app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.tap()
        app.staticTexts["Garden club budget"].tap()

        let choices = app.buttons["Choose what to copy"]
        XCTAssertTrue(choices.waitForExistence(timeout: 5), "beside Copy on the Transcript tab")
        XCTAssertTrue(app.buttons["Copy the transcript"].exists, "Copy is still one tap")
        func item(_ name: String) -> XCUIElement { app.switches[name].exists ? app.switches[name] : app.buttons[name] }

        choices.tap()
        XCTAssertTrue(item("Timestamps").waitForExistence(timeout: 3))
        XCTAssertTrue(item("Speaker names").exists)
        XCTAssertTrue(item("Timestamps").isSelected && item("Speaker names").isSelected, "both on, as copying always was")
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "copy-choices"
        shot.lifetime = .keepAlways
        add(shot)
        item("Timestamps").tap()

        // The choice is kept: the menu shows timestamps off, speaker names still on
        choices.tap()
        XCTAssertTrue(item("Timestamps").waitForExistence(timeout: 3))
        XCTAssertFalse(item("Timestamps").isSelected)
        XCTAssertTrue(item("Speaker names").isSelected)
        item("Timestamps").tap() // back to the default, which also closes the menu

        // Not offered on the Summary tab
        app.buttons["Summary"].tap()
        XCTAssertFalse(app.buttons["Choose what to copy"].waitForExistence(timeout: 2))
    }
}
