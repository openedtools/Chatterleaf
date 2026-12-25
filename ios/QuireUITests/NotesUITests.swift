// Notes on the iPhone's recording screen, and recording into a meeting that was typed first.

import RecordingKit
import VaultKit
import XCTest

final class NotesUITests: XCTestCase {
    private let device = "dev-7e570004"
    private var vault = URL(fileURLWithPath: "/")

    override func setUpWithError() throws {
        continueAfterFailure = false
        vault = FileManager.default.temporaryDirectory.appendingPathComponent("notes-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: device)).utf8)
            .write(to: vault.appendingPathComponent("quire-format.json"))
        let vault = vault
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
    }

    @MainActor private func launch(large: Bool = false, dark: Bool = false) throws -> XCUIApplication {
        XCUIDevice.shared.appearance = dark ? .dark : .light
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "the iPad's recording page has its own tests")
        let app = XCUIApplication()
        app.launchEnvironment = ["QUIRE_FRESH_DEFAULTS": "1", "QUIRE_DEVICE_ID": device, "QUIRE_MODEL_DIR": NSTemporaryDirectory(), "QUIRE_PRETEND_MIC": "1", "QUIRE_VAULT_PATH": vault.path]
        app.launchArguments += ["-nameMeetingsAutomatically", "0", "-summarizeWhenRecordingEnds", "0"]
        if large { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
        app.launch()
        return app
    }

    @MainActor private func keep(_ name: String) {
        Thread.sleep(forTimeInterval: 0.8)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "iphone-" + name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Scrolled to, and clear of the tab bar
    @MainActor private func reach(_ app: XCUIApplication, _ e: XCUIElement, _ what: String, _ line: UInt = #line) {
        _ = e.waitForExistence(timeout: 8)
        func clear() -> Bool {
            guard e.exists, e.isHittable else { return false }
            let bar = app.tabBars.firstMatch
            return !bar.exists || e.frame.midY < bar.frame.minY
        }
        for _ in 0..<10 where !clear() { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(clear(), what, line: line)
    }

    private func notes() -> [Note] {
        let files = FileManager.default.enumerator(at: vault, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL }.filter { $0.pathExtension == "md" } ?? []
        return files.compactMap { try? parseNote(Data(contentsOf: $0)) }
    }
    private func saved(_ words: String) -> Note? {
        for _ in 0..<60 {
            if let note = notes().first(where: { $0.body.contains(words) && $0.ended != nil }) { return note }
            Thread.sleep(forTimeInterval: 0.5)
        }
        return nil
    }

    @MainActor func testNotesAreTypedWhileRecording() throws {
        let app = try launch()
        app.buttons["Record"].tap()
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 10))
        app.buttons["Got it"].tap()
        keep("recording")
        app.buttons["My notes"].tap()
        let editor = app.textViews["My notes"].firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 5))
        keep("recording-notes")
        editor.tap()
        XCTAssertTrue(app.buttons["Hide keyboard"].waitForExistence(timeout: 5))
        // In two parts: the page around the editor changed when the keyboard came
        editor.typeText("Ask about ")
        editor.typeText("the hall")
        XCTAssertEqual(editor.value as? String, "Ask about the hall")
        XCTAssertTrue(app.buttons["Stop"].firstMatch.isHittable, "Stop stays in reach")
        XCTAssertGreaterThan(app.buttons["Stop"].firstMatch.frame.width, 95, "with its whole word")
        keep("recording-writing")
        app.buttons["Hide keyboard"].tap()
        XCTAssertTrue(app.buttons["Bookmark this moment"].waitForExistence(timeout: 5))
        app.buttons["Bookmark this moment"].tap()
        app.buttons["Transcript"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'pond committee'")).firstMatch.waitForExistence(timeout: 20), "the lines came in meanwhile")
        app.buttons["My notes"].tap()
        XCTAssertEqual(editor.value as? String, "Ask about the hall", "still there after looking at the transcript")
        app.buttons["Stop"].firstMatch.tap()
        let note = try XCTUnwrap(saved("Ask about the hall"), "the notes are in the file")
        XCTAssertFalse(bookmarkTimes(in: bodySections(note.body).notes).isEmpty, "and so is the bookmark")
    }

    /// Every button can be reached at the largest text
    @MainActor func testRecordingFitsTheLargestText() throws {
        let app = try launch(large: true)
        reach(app, app.buttons["Record"].firstMatch, "Record")
        app.buttons["Record"].firstMatch.tap()
        reach(app, app.buttons["Start recording"], "Start recording")
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 10))
        reach(app, app.buttons["Got it"], "Got it")
        app.buttons["Got it"].tap()
        keep("large-recording")
        for name in ["Stop", "Pause", "Bookmark this moment", "My notes"] {
            let b = app.buttons[name].firstMatch
            reach(app, b, name)
            XCTAssertTrue(b.frame.minX >= 0 && b.frame.maxX <= app.frame.maxX, "\(name) is inside the screen: \(b.frame)")
        }
        keep("large-recording-lower")
        app.buttons["My notes"].firstMatch.tap()
        let editor = app.textViews["My notes"].firstMatch
        reach(app, editor, "the notes")
        editor.tap()
        editor.typeText("Big words")
        XCTAssertTrue(app.buttons["Stop"].firstMatch.waitForExistence(timeout: 5))
        keep("large-recording-writing")
        app.swipeDown()
        for _ in 0..<6 where !app.buttons["Stop"].firstMatch.isHittable { app.swipeDown() }
        app.buttons["Stop"].firstMatch.tap()
        XCTAssertNotNil(saved("Big words"))
    }

    /// Typed first, recorded later: one meeting, with its notes
    @MainActor func testATypedMeetingIsRecordedInto() throws {
        let app = try launch()
        reach(app, app.buttons["Write without recording"].firstMatch, "Write without recording")
        app.buttons["Write without recording"].firstMatch.tap()
        let editor = app.textViews["My notes"].firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 10))
        editor.tap()
        editor.typeText("Two benches")
        app.buttons["Done"].firstMatch.tap()
        app.buttons["Transcript"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["No recording yet"].waitForExistence(timeout: 5))
        keep("typed-no-recording")
        app.buttons.matching(identifier: "Record").allElementsBoundByIndex.last { $0.isHittable }?.tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 10))
        app.buttons["Got it"].tap()
        app.buttons["My notes"].firstMatch.tap()
        XCTAssertEqual(app.textViews["My notes"].firstMatch.value as? String, "Two benches", "its notes are there to go on from")
        app.buttons["Transcript"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'pond committee'")).firstMatch.waitForExistence(timeout: 20))
        app.buttons["Stop"].firstMatch.tap()
        var note: Note?
        for _ in 0..<60 {
            note = notes().first { $0.body.contains("Two benches") && $0.transcript != nil }
            if note != nil { break }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssertNotNil(note, "it has a transcript now")
        XCTAssertEqual(notes().filter { $0.body.contains("Two benches") }.count, 1, "one meeting, not two")
    }

    // ===== Promises =====

    /// A meeting typed here, and one from another device with a summary
    private func fillWithPromises() throws {
        try FileManager.default.createDirectory(at: vault.appendingPathComponent("_people"), withIntermediateDirectories: true)
        let people = ["Nora Rivera", "Sam Lee"].enumerated().map { i, name in
            Person(id: "01JC7P0" + String(repeating: "0", count: 18) + "\(i)", name: name, aliases: [], created: "2026-01-05T09:30:00.000Z", updated: "2026-01-05T09:30:00.000Z", updatedBy: device, rev: 1, mergedInto: nil, extra: [], body: "")
        }
        for p in people { try Data(renderPerson(p).utf8).write(to: vault.appendingPathComponent("_people/\(p.id).md")) }
        func meeting(_ title: String, days: Double, by: String, _ body: String) throws {
            var note = typedMeeting(title: title, now: Date().addingTimeInterval(-86_400 * days), deviceID: by)
            note.body = body
            note.speakers = people.enumerated().map { Speaker(slot: Int64($0 + 1), name: $1.name, person: $1.id) }
            try Data(renderNote(note).utf8).write(to: vault.appendingPathComponent("\(note.id).md"))
        }
        try meeting("Garden walk", days: 12, by: device, "\n## Notes\n\n- [ ] Send the map by Friday\n- [ ] Sam: Bring the wheelbarrow\n- [x] Nora: Find the key\n")
        try meeting("Spring fair plan", days: 2, by: "dev-0a0b0c0d", "\n## Summary\n\n## Action Items\n\n| Owner | Task | Due |\n| --- | --- | --- |\n| Nora Rivera | Book the village hall in case it rains | Friday |\n| TBD | Order the soil | |\n")
        try meeting("Old plan", days: 200, by: device, "\n## Notes\n\n- [ ] Rake the path\n")
    }

    @MainActor private func openPromises(_ app: XCUIApplication) {
        let row = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Promises'")).firstMatch
        reach(app, row, "Promises on Home")
        row.tap()
        XCTAssertTrue(app.staticTexts["What everyone agreed to do, from your notes and summaries."].waitForExistence(timeout: 10))
    }

    @MainActor private func promise(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@ AND value IN {'Done', 'Not done'}", words)).firstMatch
    }

    @MainActor func testPromisesAreListedAndTicked() throws {
        try fillWithPromises()
        let app = try launch()
        let row = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Promises'")).firstMatch
        reach(app, row, "Promises on Home")
        XCTAssertTrue(row.label.contains("4 open"), row.label)
        keep("promises-home")
        openPromises(app)
        keep("promises")
        XCTAssertTrue(promise(app, "Send the map").label.contains("Late, due"), promise(app, "Send the map").label)
        XCTAssertFalse(promise(app, "Find the key").exists, "done ones are folded away")
        // A line of this device's notes: the file is ticked too
        promise(app, "Bring the wheelbarrow").tap()
        for _ in 0..<40 where !notes().contains(where: { $0.body.contains("- [x] Sam: Bring the wheelbarrow") }) { Thread.sleep(forTimeInterval: 0.25) }
        XCTAssertTrue(notes().contains { $0.body.contains("- [x] Sam: Bring the wheelbarrow") }, "ticked in the notes")
        XCTAssertEqual(promise(app, "Bring the wheelbarrow").value as? String, "Done", "it stays, to be taken back")
        // What a summary says is ticked here only
        let hall = promise(app, "Book the village hall")
        reach(app, hall, "the summary's")
        hall.tap()
        XCTAssertEqual(hall.value as? String, "Done")
        XCTAssertFalse(notes().contains { $0.body.contains("[x] Book") })
        keep("promises-ticked")
        reach(app, app.buttons["Show 1 older"], "the older one")
        app.buttons["Show 1 older"].tap()
        XCTAssertTrue(promise(app, "Rake the path").waitForExistence(timeout: 5))
        for _ in 0..<6 where !app.switches["Show done"].isHittable { app.swipeDown() }
        let done = app.switches["Show done"]
        done.coordinate(withNormalizedOffset: CGVector(dx: 0.93, dy: 0.5)).tap()
        XCTAssertTrue(promise(app, "Find the key").waitForExistence(timeout: 5))
        // Its meeting opens
        let from = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden walk'")).firstMatch
        reach(app, from, "the meeting")
        from.tap()
        XCTAssertTrue(app.buttons["Notes"].firstMatch.waitForExistence(timeout: 10))
        // After closing and opening the app, the tick kept here is still there
        app.terminate()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = nil
        app.launch()
        reach(app, row, "Promises on Home")
        XCTAssertTrue(row.label.contains("2 open"), row.label)
    }

    @MainActor func testPromisesDarkAndLarge() throws {
        try fillWithPromises()
        for large in [false, true] {
            let app = try launch(large: large, dark: true)
            openPromises(app)
            keep(large ? "large-promises" : "promises-dark")
            reach(app, promise(app, "Order the soil"), "the last one")
            keep(large ? "large-promises-lower" : "promises-dark-lower")
            app.terminate()
        }
        XCUIDevice.shared.appearance = .light
    }

    // ===== Search =====

    /// A result opens at its words: in the transcript far down the page, and in the notes
    @MainActor func testSearchOpensAtTheWords() throws {
        let start = Date().addingTimeInterval(-86_400)
        var session = RecordingSession(folder: vault, title: "Pond committee", started: start, deviceID: device, transcriptOnly: true, retention: .keep)
        for i in 0..<60 {
            try session.add(text: i == 44 ? "The heron took another goldfish on Tuesday." : "Line \(i) is about the paths, the benches and the budget for the year.", start: Double(i * 20), end: Double(i * 20 + 9), speaker: Int64(i % 2 + 1))
        }
        try session.finish(at: start.addingTimeInterval(1200), duration: 1200)
        var note = try parseNote(Data(contentsOf: session.noteURL))
        note.body = "\n## Notes\n\n" + (0..<40).map { "Point \($0) of the plan\n\n" }.joined() + "Ask about the lighthouse\n"
        try Data(renderNote(note).utf8).write(to: session.noteURL)
        let app = try launch()
        app.tabBars.buttons["Meetings"].tap()
        for (words, line, place) in [("goldfish", "The heron took another goldfish", "In the transcript"), ("lighthouse", "Ask about the lighthouse", "In the notes")] {
            let field = app.searchFields.firstMatch
            for _ in 0..<3 where !field.exists || !field.isHittable { app.swipeDown() }
            field.tap()
            if app.buttons["Clear text"].exists { app.buttons["Clear text"].tap() }
            field.typeText(words)
            let hit = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", line, place)).firstMatch
            XCTAssertTrue(hit.waitForExistence(timeout: 10), "\(words) with \(place)")
            keep("search-\(words)")
            hit.tap()
            XCTAssertTrue(app.buttons["Notes"].waitForExistence(timeout: 10))
            let there = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", line))
            var seen = false
            for _ in 0..<20 where !seen {
                seen = there.allElementsBoundByIndex.contains { $0.isHittable && app.frame.insetBy(dx: 0, dy: 90).contains($0.frame) }
                if !seen { Thread.sleep(forTimeInterval: 0.2) }
            }
            let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            shot.name = "iphone-search-\(words)-opened"
            shot.lifetime = .keepAlways
            add(shot)
            XCTAssertTrue(seen, "\(line) is on the screen")
            app.navigationBars.buttons.firstMatch.tap()
        }
    }

    /// In a folder, with a list that Return goes on with
    @MainActor func testATypedMeetingInAFolderWithAList() throws {
        try FileManager.default.createDirectory(at: vault.appendingPathComponent("Garden"), withIntermediateDirectories: true)
        let now = timestampString(Date())
        try Data(renderFolder(Folder(id: newULID(at: Date()), name: "Garden", created: now, updated: now, updatedBy: device)).utf8).write(to: vault.appendingPathComponent("Garden/_folder.json"))
        let app = try launch()
        app.tabBars.buttons["Meetings"].tap()
        let folder = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden'")).firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 10))
        folder.tap()
        app.buttons["More"].firstMatch.tap()
        app.buttons["Write without recording"].tap()
        let editor = app.textViews["My notes"].firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 10))
        editor.tap()
        editor.typeText("- [ ] Rake\n")
        editor.typeText("Sweep\n\nPlain\n")
        XCTAssertEqual(editor.value as? String, "- [ ] Rake\n- [ ] Sweep\nPlain\n")
        keep("list")
        app.buttons["Done"].firstMatch.tap()
        // Saved on the iPhone first, and in the folder's list at once
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Garden"].waitForExistence(timeout: 5) || app.staticTexts["Garden"].exists)
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS 'Dec' OR label CONTAINS 'Rake'")).firstMatch.waitForExistence(timeout: 10), "in the folder it was started from")
        keep("folder")
        // Coming back to the app moves it into the folder itself
        XCUIDevice.shared.press(.home)
        app.activate()
        let file = { FileManager.default.enumerator(at: self.vault.appendingPathComponent("Garden"), includingPropertiesForKeys: nil)?.compactMap { $0 as? URL }.first { $0.pathExtension == "md" } }
        for _ in 0..<50 where file() == nil { Thread.sleep(forTimeInterval: 0.2) }
        XCTAssertTrue(try String(contentsOf: XCTUnwrap(file(), "moved into the folder"), encoding: .utf8).contains("- [ ] Sweep"))
    }
}
