// The iPad workspace (spec-ipad.md F-PAD-2 to 12): run on an iPad simulator. All content is made
// up; the recording uses the debug build's pretend microphone.

import RecordingKit
import VaultKit
import XCTest

final class WorkspaceUITests: XCTestCase {
    private let device = "dev-7e570003"
    private var vault = URL(fileURLWithPath: "/")

    override func setUpWithError() throws {
        continueAfterFailure = false
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "the workspace is on iPad only")
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        vault = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: vault)
        var session = RecordingSession(folder: vault, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        let lines = [
            "Welcome everyone, this is the pond committee.", "The water tap by the gate costs forty pounds to fix.",
            "We agreed to buy two benches for the pond.", "Sam will order the benches by Friday.",
        ]
        for (i, line) in lines.enumerated() { try session.add(text: line, start: Double(i * 20), end: Double(i * 20 + 15)) }
        try session.finish(at: Date().addingTimeInterval(-500), duration: 80)
    }

    @MainActor private func launch(_ orientation: UIDeviceOrientation = .landscapeLeft, largeText: Bool = false) -> XCUIApplication {
        XCUIDevice.shared.orientation = orientation
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        // No Apple model in the test: the recording is not renamed under it
        app.launchArguments += ["-nameMeetingsAutomatically", "0", "-summarizeWhenRecordingEnds", "0"]
        if largeText { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"] }
        app.launch()
        return app
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        Thread.sleep(forTimeInterval: 0.8)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The notes of every meeting in the vault, as written on disk
    private func vaultNotes() throws -> [Note] {
        let files = FileManager.default.enumerator(at: vault, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        return files.filter { $0.pathExtension == "md" && !$0.path.contains("_people") }.compactMap { try? parseNote(Data(contentsOf: $0)) }
    }

    @MainActor private func eventually(_ seconds: TimeInterval = 10, _ what: String, _ check: () throws -> Bool) rethrows {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if try check() { return }
            Thread.sleep(forTimeInterval: 0.3)
        }
        XCTFail(what)
    }

    @MainActor private func row(_ app: XCUIApplication, _ name: String) -> XCUIElement {
        // A meeting also says when it was, and where if that was another device
        app.buttons.matching(NSPredicate(format: "label == %@ OR identifier == %@ OR label BEGINSWITH %@", name, name, "\(name), ")).firstMatch
    }

    @MainActor private func checkLabels(_ app: XCUIApplication, _ screen: String) {
        // The system keyboard and its predictive-text bar are Apple's, not the app's
        let keyboard = app.keyboards.firstMatch
        let keyboardFrame = keyboard.exists ? keyboard.frame.insetBy(dx: 0, dy: -60) : .null
        for control in app.buttons.allElementsBoundByIndex + app.switches.allElementsBoundByIndex + app.textViews.allElementsBoundByIndex where control.exists && control.isHittable {
            if control.elementType == .switch, control.label.isEmpty { continue } // the inner switch of a labelled toggle
            if keyboardFrame.contains(control.frame) { continue }
            let label = control.label.trimmingCharacters(in: .whitespaces)
            XCTAssertFalse(label.isEmpty, "\(screen): a \(control.elementType) at \(control.frame) has no label")
            XCTAssertNil(label.wholeMatch(of: /[a-z]+(\.[a-z]+)+/), "\(screen): \"\(label)\" is a symbol name, not a label")
        }
    }

    @MainActor func testTheSidebarHasTheDesktopsItemsFoldsAndSearchesInside() throws {
        let app = launch()
        XCTAssertTrue(app.staticTexts["Record & Transcribe"].waitForExistence(timeout: 15))
        for name in ["New meeting", "Record now", "Home", "People", "Import audio", "Settings", "About"] { XCTAssertTrue(row(app, name).exists, name) }
        XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 10))
        checkLabels(app, "Home")
        keep(app, "home")
        row(app, "Garden Club, 1 meeting").tap()
        XCTAssertTrue(row(app, "Garden club budget").waitForExistence(timeout: 5))
        keep(app, "tree-open")

        let search = app.textFields["Search meeting content"]
        search.tap()
        search.typeText("forty")
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS 'costs forty pounds'")).firstMatch.waitForExistence(timeout: 5), "found inside a transcript, with the words around it")
        XCTAssertFalse(row(app, "Ideas for spring").exists)
        keep(app, "search")
        app.buttons["Clear the search"].tap()

        app.buttons["Close the sidebar"].tap()
        XCTAssertTrue(app.buttons["Open the sidebar"].waitForExistence(timeout: 5))
        checkLabels(app, "Rail")
        keep(app, "rail")
        // From a keyboard: the sidebar back, then a new meeting
        // The simulator loses some presses made with Control (Command alone always arrives), so it is
        // pressed until it lands; that it lands at once needs a real keyboard
        for _ in 0..<8 where !app.buttons["Close the sidebar"].exists {
            app.typeKey("s", modifierFlags: [.command, .control])
            _ = app.buttons["Close the sidebar"].waitForExistence(timeout: 3)
        }
        XCTAssertTrue(app.buttons["Close the sidebar"].exists)
        app.typeKey("n", modifierFlags: .command)
        XCTAssertTrue(app.staticTexts["No recording yet"].waitForExistence(timeout: 5))
    }

    /// The first recording opens the options: Start has to be in sight, not under the sheet's edge
    @MainActor func testStartRecordingIsInSightWithoutScrolling() {
        for (way, large) in [(UIDeviceOrientation.portrait, false), (.landscapeLeft, false), (.landscapeLeft, true)] {
            let app = launch(way, largeText: large)
            let record = app.buttons["Record now"].firstMatch
            XCTAssertTrue(record.waitForExistence(timeout: 15))
            record.tap()
            let start = app.buttons["Start recording"]
            XCTAssertTrue(start.waitForExistence(timeout: 5), "in sight")
            XCTAssertTrue(start.isHittable, "can be tapped")
            keep(app, "record-options-\(way.rawValue)-\(large)")
            app.terminate()
        }
    }

    @MainActor func testASavedMeetingShowsTranscriptBesideNotesAndDesktopOnesAreReadOnly() throws {
        let app = launch()
        XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 15))
        row(app, "Garden Club, 1 meeting").tap()
        row(app, "Garden club budget").tap()
        XCTAssertTrue(app.staticTexts["Buy one bench."].waitForExistence(timeout: 5), "opens on Summary when there is one")
        XCTAssertTrue(app.buttons["Summary"].isSelected)
        app.buttons["My notes"].tap()
        XCTAssertTrue(app.staticTexts["Ask about the water tap."].waitForExistence(timeout: 5))
        XCTAssertEqual(app.textViews.count, 0, "a desktop meeting has no editor")
        XCTAssertTrue(app.staticTexts["Recorded on another device. Edit it there."].exists)
        keep(app, "desktop-meeting")

        row(app, "Pond benches").tap()
        let notes = app.textViews["My notes"]
        XCTAssertTrue(notes.waitForExistence(timeout: 5), "opens on My notes when there is no summary")
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'two benches for the pond'")).firstMatch.exists, "the transcript is beside them")
        checkLabels(app, "Meeting")

        // The divider: dragged, and kept within reach
        let divider = app.descendants(matching: .any)["Divider between the transcript and your notes"].firstMatch
        XCTAssertEqual(divider.value as? String, "Transcript 36 percent")
        let from = divider.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 180, dy: 0)))
        let moved = divider.value as? String
        XCTAssertNotEqual(moved, "Transcript 36 percent")

        notes.tap()
        notes.typeText("Ask Sam about oak.")
        try eventually(6, "saved within two seconds of the last key, in the meeting's own file") {
            try vaultNotes().first { $0.title == "Pond benches" }?.body.contains("Ask Sam about oak.") == true
        }
        keep(app, "my-meeting")
        // Left and opened again, typing goes on at the end
        row(app, "Home").tap()
        row(app, "Pond benches").tap()
        XCTAssertTrue(notes.waitForExistence(timeout: 5))
        notes.tap()
        XCTAssertEqual(divider.value as? String, moved, "the divider is where it was left")
        notes.typeText(" And pine.")
        XCTAssertEqual(notes.value as? String, "Ask Sam about oak. And pine.")
        app.buttons["Hide the transcript"].tap()
        XCTAssertTrue(app.buttons["Show the transcript"].waitForExistence(timeout: 5))
        keep(app, "transcript-hidden")
    }

    @MainActor func testANewMeetingIsTypedThenRecordedIntoAndOtherPagesOpenMeanwhile() throws {
        let app = launch()
        XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 15))
        let before = try vaultNotes().count
        // Home's own New meeting link, right of the sidebar (PAD6); the sidebar has one too
        let links = app.buttons.matching(NSPredicate(format: "label == %@", "New meeting")).allElementsBoundByIndex
        (links.max { $0.frame.minX < $1.frame.minX } ?? row(app, "New meeting")).tap()
        let notes = app.textViews["My notes"]
        keep(app, "opened-new")
        XCTAssertTrue(notes.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["No recording yet"].exists)
        XCTAssertFalse(app.staticTexts["Tell people you're recording"].exists, "nothing is recorded by opening a meeting")
        row(app, "Home").tap()
        XCTAssertTrue(app.staticTexts["Record & Transcribe"].waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertEqual(try vaultNotes().count, before, "an empty meeting is not a file")

        row(app, "New meeting").tap()
        XCTAssertTrue(notes.waitForExistence(timeout: 5))
        notes.tap()
        notes.typeText("Bring the plan.")
        keep(app, "new-meeting")
        app.buttons["Record"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 10))
        if app.buttons["Got it"].waitForExistence(timeout: 3) {
            keep(app, "reminder")
            app.buttons["Got it"].tap()
        }
        XCTAssertEqual(notes.value as? String, "Bring the plan.", "the notes came along")
        notes.tap()
        notes.typeText(" Also the map.")
        XCTAssertEqual(notes.value as? String, "Bring the plan. Also the map.")
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'this is the pond committee'")).firstMatch.waitForExistence(timeout: 20))
        checkLabels(app, "Recording")
        keep(app, "recording")

        row(app, "People").tap()
        XCTAssertTrue(row(app, "Go to the recording").waitForExistence(timeout: 5), "the recording goes on")
        Thread.sleep(forTimeInterval: 3)
        row(app, "Go to the recording").tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 5))
        app.buttons["Stop"].tap()

        // The finished meeting opens by itself: one file, with the transcript and all the notes
        XCTAssertTrue(app.buttons["Hide the transcript"].waitForExistence(timeout: 15))
        try eventually(15, "one meeting in the vault with the notes and the transcript") {
            let mine = try vaultNotes().filter { $0.body.contains("Bring the plan.") }
            return mine.count == 1 && mine[0].body.contains("Also the map.") && (mine[0].transcript != nil) && mine[0].source == "recorded"
        }
        XCTAssertEqual(try vaultNotes().count, before + 1)
        keep(app, "recorded-meeting")
    }

    @MainActor func testPeopleSettingsAndAbout() throws {
        let app = launch()
        XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 15))
        row(app, "People").tap()
        app.buttons.containing(NSPredicate(format: "label BEGINSWITH 'Alex Rivera'")).firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Fictional person for the shared fixtures."].waitForExistence(timeout: 5))
        checkLabels(app, "People")
        keep(app, "people")
        row(app, "Settings").tap()
        for (part, shows) in [("Recording", "Voice Isolation"), ("Transcription", "Speech model"), ("Summaries", "Who writes summaries"), ("Library", "Sync your devices"), ("Privacy", "Keep audio"), ("General", "Appearance"), ("About", "Licences")] {
            // The sidebar has an About and a Record of its own: the section is the one beside the sheet
            let tab = app.buttons.matching(identifier: part).allElementsBoundByIndex.max { $0.frame.minX < $1.frame.minX }
            XCTAssertNotNil(tab, part)
            tab?.tap()
            XCTAssertTrue(app.staticTexts[shows].firstMatch.waitForExistence(timeout: 5), part)
            checkLabels(app, "Settings \(part)")
            keep(app, "settings-\(part.lowercased())")
        }
        // Search, and a result that opens at its place
        let search = app.textFields["Search settings"]
        search.tap()
        search.typeText("claude")
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Who writes summaries'")).firstMatch.tap()
        XCTAssertTrue(app.buttons["Claude (Anthropic)"].waitForExistence(timeout: 5))
        keep(app, "settings-found")
        row(app, "About").tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'happen on this iPad'")).firstMatch.waitForExistence(timeout: 5))
        keep(app, "about")
    }

    @MainActor func testPortraitTurnsWithoutLosingTheRecording() throws {
        let app = launch(.portrait)
        defer { XCUIDevice.shared.orientation = .portrait }
        XCTAssertTrue(app.staticTexts["Record & Transcribe"].waitForExistence(timeout: 15))
        keep(app, "portrait-home")
        if app.buttons["Open the sidebar"].exists {
            app.buttons["Open the sidebar"].tap()
            XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 5))
            keep(app, "portrait-sidebar-over")
        }
        row(app, "Pond benches").tap()
        XCTAssertTrue(app.textViews["My notes"].waitForExistence(timeout: 5))
        keep(app, "portrait-meeting")
        app.buttons["Continue recording"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 10))
        if app.buttons["Got it"].waitForExistence(timeout: 3) { app.buttons["Got it"].tap() }
        keep(app, "portrait-recording")
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Recording"].exists, "turning the iPad does not stop it")
        app.buttons["Stop"].tap()
        XCTAssertTrue(app.buttons["Hide the transcript"].waitForExistence(timeout: 15))
        keep(app, "continued-meeting")
    }

    @MainActor func testTwoNewMeetingsInARowBothKeepTheirWords() throws {
        let app = launch()
        XCTAssertTrue(row(app, "New meeting").waitForExistence(timeout: 15))
        let notes = app.textViews["My notes"]
        for text in ["First thoughts.", "Second thoughts."] {
            row(app, "New meeting").tap()
            XCTAssertTrue(notes.waitForExistence(timeout: 5))
            notes.tap()
            notes.typeText(text)
        }
        row(app, "Home").tap()
        try eventually(15, "both meetings are saved") {
            let bodies = try vaultNotes().map(\.body).joined()
            return bodies.contains("First thoughts.") && bodies.contains("Second thoughts.")
        }
    }

    @MainActor func testWordsTypedRightAfterStopJoinTheOnesTypedWhileRecording() throws {
        let app = launch()
        XCTAssertTrue(row(app, "New meeting").waitForExistence(timeout: 15))
        row(app, "New meeting").tap()
        let notes = app.textViews["My notes"]
        XCTAssertTrue(notes.waitForExistence(timeout: 5))
        notes.tap()
        notes.typeText("One.")
        app.buttons["Record"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 10))
        if app.buttons["Got it"].waitForExistence(timeout: 3) { app.buttons["Got it"].tap() }
        notes.tap()
        notes.typeText(" Two.")
        app.buttons["Stop"].tap()
        XCTAssertTrue(app.buttons["Stop"].waitForNonExistence(timeout: 15))
        notes.tap()
        notes.typeText(" Three.")
        try eventually(15, "all three are saved") { try vaultNotes().contains { $0.body.contains("One. Two. Three.") } }
    }

    @MainActor func testAMeetingIsDraggedIntoAFolder() throws {
        let app = launch()
        let meeting = row(app, "Pond benches")
        XCTAssertTrue(meeting.waitForExistence(timeout: 15))
        let folder = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden Club'")).firstMatch
        // Moved before the long-press menu opens, which would cover the folders
        meeting.press(forDuration: 0.6, thenDragTo: folder, withVelocity: .slow, thenHoldForDuration: 0.8)
        try eventually(15, "the meeting's file is in the folder") {
            let files = FileManager.default.enumerator(at: vault, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
            return files.contains { file in
                file.pathExtension == "md" && file.deletingLastPathComponent().lastPathComponent != vault.lastPathComponent
                    && (try? parseNote(Data(contentsOf: file)))?.title == "Pond benches"
            }
        }
    }

    @MainActor func testAskKeepsItsFieldWhileTheKeyboardIsUp() throws {
        let app = launch()
        XCTAssertTrue(row(app, "Pond benches").waitForExistence(timeout: 15))
        row(app, "Pond benches").tap()
        XCTAssertTrue(app.buttons["Ask about this meeting"].firstMatch.waitForExistence(timeout: 5))
        app.buttons["Ask about this meeting"].firstMatch.tap()
        let question = app.textFields["Question about this meeting"]
        XCTAssertTrue(question.waitForExistence(timeout: 5))
        question.tap()
        question.typeText("Who orders the benches?")
        XCTAssertEqual(question.value as? String, "Who orders the benches?")
        XCTAssertTrue(question.isHittable, "the field stays above the keyboard")
        keep(app, "ask")
    }

    @MainActor func testDarkAndLargeText() throws {
        XCUIDevice.shared.appearance = .dark
        defer { XCUIDevice.shared.appearance = .light }
        let app = launch(largeText: true)
        XCUIDevice.shared.appearance = .dark
        XCTAssertTrue(app.staticTexts["Record & Transcribe"].waitForExistence(timeout: 15))
        checkLabels(app, "Home, large text")
        keep(app, "dark-large-home")
        row(app, "Pond benches").tap()
        XCTAssertTrue(app.textViews["My notes"].waitForExistence(timeout: 5))
        checkLabels(app, "Meeting, large text")
        keep(app, "dark-large-meeting")
    }
}
