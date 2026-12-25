// The short version and Before you meet (prototypes), driven by hand over a made-up library.

import AVFoundation
import RecordingKit
import VaultKit
import XCTest

final class IdeasUITests: XCTestCase {
    private let device = "dev-7e570003"
    private let names = ["Nora Rivera", "Sam Lee", "Priya Shah"]
    private func person(_ n: Int) -> String { "01JC7P0" + String(repeating: "0", count: 18) + "\(n)" }

    private let plan = """

    ## Summary

    ## Decisions

    - Hold the spring fair on the first Saturday in May
    - Put the plant stall by the gate

    ## Action Items

    | Owner | Task | Due |
    | --- | --- | --- |
    | Nora Rivera | Book the village hall in case it rains | Friday |
    | Sam Lee | Ask the choir to sing at noon | Tuesday |

    """

    @MainActor private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    /// The meetings a phone made: `seconds` of audio goes to `audio` when given
    private func fill(_ root: URL, audio: URL? = nil) throws {
        try FileManager.default.createDirectory(at: root.appendingPathComponent("_people"), withIntermediateDirectories: true)
        let marker = root.appendingPathComponent("quire-format.json")
        if !FileManager.default.fileExists(atPath: marker.path) {
            try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: device)).utf8).write(to: marker)
        }
        for (i, name) in names.enumerated() {
            let p = Person(id: person(i), name: name, aliases: [], created: "2026-01-05T09:30:00.000Z", updated: "2026-01-05T09:30:00.000Z", updatedBy: device, rev: 1, mergedInto: nil, extra: [], body: "")
            try Data(renderPerson(p).utf8).write(to: root.appendingPathComponent("_people/\(p.id).md"))
        }
        let said: [Int: (Int64, String)] = [
            0: (1, "Let's start with the spring fair. Last year it clashed with the school play."), 3: (2, "The first Saturday in May is free, so we hold the fair then."),
            8: (3, "Let's put the plant stall by the gate, people see it on the way in."), 14: (1, "I'll book the village hall by Friday, in case it rains."),
            19: (2, "I'll ask the choir on Tuesday if they can sing at noon."), 23: (3, "Lovely. Thank you both."),
        ]
        for (title, days, body) in [("Spring fair plan", 1.0, plan), ("Water tap repair", 8, "\n## Summary\n\n| Owner | Task |\n| --- | --- |\n| Sam Lee | Get a second quote for the tap |\n")] {
            let start = Date().addingTimeInterval(-86_400 * days)
            var session = RecordingSession(folder: root, title: title, started: start, deviceID: device, transcriptOnly: audio == nil, retention: .keep)
            for i in 0..<24 {
                let (who, text) = said[i] ?? (Int64(i % 3 + 1), ["That sounds fine to me.", "Shall we look at the budget next?", "I have the tea urn at home."][i % 3])
                try session.add(text: text, start: Double(i * 20 + 2), end: Double(i * 20 + 9), speaker: who)
            }
            if let url = session.audioURL {
                let file = try RecordingAudio.makeFile(at: url)
                try RecordingAudio.writeSilence(485, to: file)
            }
            try session.finish(at: start.addingTimeInterval(485), duration: 485)
            var note = try parseNote(Data(contentsOf: session.noteURL))
            note.speakers = names.indices.map { Speaker(slot: Int64($0 + 1), name: names[$0], person: person($0)) }
            note.body = body
            note.summary = SummaryMeta(status: "done", generatedAt: timestampString(start), model: "apple-on-device")
            try Data(renderNote(note).utf8).write(to: session.noteURL)
        }
    }

    @MainActor private func app(_ more: [String: String] = [:], dark: Bool = false, large: Bool = false) -> XCUIApplication {
        XCUIDevice.shared.appearance = dark ? .dark : .light
        let app = XCUIApplication()
        app.launchEnvironment = ["QUIRE_FRESH_DEFAULTS": "1", "QUIRE_DEVICE_ID": device, "QUIRE_MODEL_DIR": NSTemporaryDirectory(), "QUIRE_PRETEND_MIC": "1"].merging(more) { $1 }
        app.launchArguments += ["-nameMeetingsAutomatically", "0", "-summarizeWhenRecordingEnds", "0"]
        if large { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
        app.launch()
        return app
    }

    @MainActor private func keep(_ name: String) {
        Thread.sleep(forTimeInterval: 0.8)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = (pad ? "ipad-" : "iphone-") + name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func tap(_ app: XCUIApplication, _ start: String, _ line: UInt = #line) {
        let b = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", start)).firstMatch
        XCTAssertTrue(b.waitForExistence(timeout: 10), start, line: line)
        b.tap()
    }

    @MainActor private func go(_ app: XCUIApplication, _ place: String) {
        if pad, !app.buttons[place].firstMatch.waitForExistence(timeout: 5), app.buttons["Open the sidebar"].exists { app.buttons["Open the sidebar"].tap() }
        let tab = pad ? app.buttons[place].firstMatch : app.tabBars.buttons[place]
        XCTAssertTrue(tab.waitForExistence(timeout: 10), place)
        tab.tap()
    }

    /// The app's own folder on this simulator: only recordings kept there have audio
    private func appFolder() -> URL? {
        let all = URL(fileURLWithPath: NSHomeDirectory()).deletingLastPathComponent()
        let apps = (try? FileManager.default.contentsOfDirectory(at: all, includingPropertiesForKeys: nil)) ?? []
        let mine = apps.first { app in
            let about = (try? Data(contentsOf: app.appendingPathComponent(".com.apple.mobile_container_manager.metadata.plist"))).flatMap { try? PropertyListSerialization.propertyList(from: $0, format: nil) as? [String: Any] }
            return about?["MCMMetadataIdentifier"] as? String == "com.openedtools.notes"
        }
        return mine?.appendingPathComponent("Library/Application Support/OnThisPhone")
    }

    @MainActor func testTheShortVersionPlays() throws {
        defer { XCUIDevice.shared.appearance = .light }
        let first = app()
        XCTAssertTrue(first.wait(for: .runningForeground, timeout: 10))
        Thread.sleep(forTimeInterval: 2)
        first.terminate()
        guard let folder = appFolder() else { throw XCTSkip("the app's folder can only be reached on a simulator") }
        let before = Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
        addTeardownBlock {
            let now = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
            for name in now where !before.contains(name) { try? FileManager.default.removeItem(at: folder.appendingPathComponent(name)) }
        }
        try fill(folder, audio: folder)
        for dark in [false, true] {
            let app = app(dark: dark)
            tap(app, pad ? "Spring fair plan" : "Latest recording")
            let short = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Short version'")).firstMatch
            XCTAssertTrue(short.waitForExistence(timeout: 10))
            if !dark { keep("short-offered") }
            short.tap()
            let moment = { (n: Int) in app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Moment \(n) of 4'")).firstMatch }
            XCTAssertTrue(moment(1).waitForExistence(timeout: 5))
            XCTAssertTrue(app.buttons["Pause"].firstMatch.exists)
            XCTAssertFalse(app.buttons["Previous moment"].isEnabled)
            keep(dark ? "short-dark" : "short")
            app.buttons["Next moment"].tap()
            XCTAssertTrue(moment(2).waitForExistence(timeout: 5))
            app.buttons["Play the whole meeting"].tap()
            XCTAssertTrue(short.waitForExistence(timeout: 5))
            app.terminate()
        }
    }

    @MainActor func testSpeakersAreDetectedInAMeeting() throws {
        let first = app()
        XCTAssertTrue(first.wait(for: .runningForeground, timeout: 10))
        Thread.sleep(forTimeInterval: 2)
        first.terminate()
        guard let folder = appFolder() else { throw XCTSkip("the app's folder can only be reached on a simulator") }
        let before = Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
        addTeardownBlock {
            let now = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
            for name in now where !before.contains(name) { try? FileManager.default.removeItem(at: folder.appendingPathComponent(name)) }
        }
        try fill(folder, audio: folder)

        // Without the model: the download is offered, and nothing starts by itself
        var app = app()
        // By name: another test may have left a newer recording
        if !pad { go(app, "Meetings") }
        tap(app, "Spring fair plan")
        tap(app, "Detect speakers")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Download ('")).firstMatch.waitForExistence(timeout: 5))
        keep("speakers-download")
        app.terminate()

        app = self.app(["QUIRE_PRETEND_SPEAKERS": "1"])
        // By name: another test may have left a newer recording
        if !pad { go(app, "Meetings") }
        tap(app, "Spring fair plan")
        tap(app, "Detect speakers")
        XCTAssertTrue(app.staticTexts["This replaces the speakers this meeting has now. Names you gave stay with the voices that still match."].waitForExistence(timeout: 5))
        keep("speakers-ask")
        let start = { app.buttons.matching(NSPredicate(format: "label == 'Detect speakers'")).allElementsBoundByIndex.last { $0.isHittable } }
        try XCTUnwrap(start()).tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 3))
        app.buttons["Stop"].tap()
        XCTAssertTrue(app.staticTexts["Stopped. Nothing was changed."].waitForExistence(timeout: 5))
        app.buttons["Detect again"].tap()
        try XCTUnwrap(start()).tap()
        XCTAssertTrue(app.staticTexts["Found 2 speakers across 24 lines."].waitForExistence(timeout: 10))
        keep("speakers-found")
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Nora Rivera"].firstMatch.waitForExistence(timeout: 10), "a voice that still matches keeps its name")
        // What was saved: two voices, every line as it was, and nobody named is lost
        let fair = try XCTUnwrap(try VaultReader(root: folder).read().meetings.first { $0.note.title == "Spring fair plan" })
        XCTAssertEqual(Set((fair.segments ?? []).map(\.speaker)), [1, 2])
        XCTAssertEqual(fair.segments?.first?.text, "Let's start with the spring fair. Last year it clashed with the school play.")
        XCTAssertEqual(Set(fair.note.speakers.map(\.name)), Set(names))
        keep("speakers-meeting")
        if !pad {
            app.navigationBars.buttons.firstMatch.tap()
        }
        go(app, "Settings")
        tap(app, "Transcription")
        let row = app.staticTexts["Detect speakers when a recording ends"]
        for _ in 0..<5 where !row.isHittable { app.swipeUp() }
        XCTAssertTrue(row.isHittable)
        keep("speakers-settings")
    }

    @MainActor func testBeforeYouMeet() throws {
        defer { XCUIDevice.shared.appearance = .light }
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("ideas-\(UUID().uuidString)")
        try fill(vault)
        defer { try? FileManager.default.removeItem(at: vault) }
        for dark in [false, true] {
            let app = app(["QUIRE_VAULT_PATH": vault.path], dark: dark)
            go(app, "People")
            XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Before you meet'")).firstMatch.waitForExistence(timeout: 10))
            if !dark { keep("people") }
            tap(app, "Before you meet")
            XCTAssertTrue(app.staticTexts["Who are you meeting?"].firstMatch.waitForExistence(timeout: 5))
            app.chooseInSheet("Sam Lee")
            if !dark { keep("who") }
            app.buttons["Show"].tap()
            XCTAssertTrue(app.staticTexts["Sam Lee agreed to"].waitForExistence(timeout: 10))
            XCTAssertTrue(app.staticTexts["Get a second quote for the tap"].exists || app.buttons.matching(NSPredicate(format: "label CONTAINS 'second quote'")).firstMatch.exists)
            app.buttons["Which one is you?"].tap()
            let nora = app.buttons.matching(NSPredicate(format: "label == 'Nora Rivera'")).allElementsBoundByIndex.last { $0.isHittable }
            try XCTUnwrap(nora).tap()
            XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS 'Book the village hall'")).firstMatch.waitForExistence(timeout: 5))
            keep(dark ? "before-dark" : "before")
            if !dark {
                app.swipeUp()
                keep("before-lower")
            }
            let quote = app.buttons.matching(NSPredicate(format: "label CONTAINS 'second quote'")).firstMatch
            // At its top already, a swipe down would close the sheet
            if !quote.isHittable { app.swipeDown() }
            quote.tap()
            XCTAssertTrue(app.staticTexts["Water tap repair"].firstMatch.waitForExistence(timeout: 10), "its meeting opens")
            XCTAssertTrue(app.buttons["Done"].waitForNonExistence(timeout: 5))
            app.terminate()
        }
    }
}

extension IdeasUITests {
    /// Scrolls until `b` can be tapped, at the largest text size
    @MainActor private func reach(_ app: XCUIApplication, _ b: XCUIElement, _ what: String, _ line: UInt = #line) {
        _ = b.waitForExistence(timeout: 5)
        // Under the tab bar it counts as hittable, but a tap there lands on the bar
        func clear() -> Bool {
            guard b.exists, b.isHittable else { return false }
            let bar = app.tabBars.firstMatch
            return !bar.exists || b.frame.midY < bar.frame.minY
        }
        for _ in 0..<10 where !clear() { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(clear(), what, line: line)
    }

    /// Not under the sidebar and not past the window's edge
    @MainActor private func inside(_ app: XCUIApplication, _ e: XCUIElement, _ what: String, sidebarToo: Bool = false, _ line: UInt = #line) {
        XCTAssertTrue(e.waitForExistence(timeout: 10), what, line: line)
        let (window, frame) = (app.windows.firstMatch.frame, e.frame)
        let left = !sidebarToo && app.buttons["Close the sidebar"].exists ? WorkspaceLayout.sidebarWidth : 0
        XCTAssertTrue(frame.minX >= left && frame.maxX <= window.maxX, "\(what) at \(frame), the page from \(left) to \(window.maxX)", line: line)
    }

    @MainActor func testBothFitAtTheLargestTextSize() throws {
        // Upright, the iPad folds the sidebar with its meetings away
        if pad { XCUIDevice.shared.orientation = .landscapeLeft }
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("ideas-\(UUID().uuidString)")
        try fill(vault)
        defer { try? FileManager.default.removeItem(at: vault) }
        let first = app(["QUIRE_VAULT_PATH": vault.path], large: true)
        go(first, "People")
        let open = first.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Before you meet'")).firstMatch
        reach(first, open, "Before you meet")
        open.tap()
        let sam = first.sheetButton("Sam Lee")
        reach(first, sam, "Sam Lee")
        first.chooseInSheet("Sam Lee")
        let show = first.buttons["Show"].firstMatch
        reach(first, show, "Show")
        show.tap()
        XCTAssertTrue(first.staticTexts["Sam Lee agreed to"].waitForExistence(timeout: 10))
        keep("large-before")
        reach(first, first.buttons.matching(NSPredicate(format: "label CONTAINS 'second quote'")).firstMatch, "the last promise")
        keep("large-before-lower")
        first.terminate()

        guard let folder = appFolder() else { throw XCTSkip("the app's folder can only be reached on a simulator") }
        let before = Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
        addTeardownBlock {
            let now = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
            for name in now where !before.contains(name) { try? FileManager.default.removeItem(at: folder.appendingPathComponent(name)) }
        }
        try fill(folder, audio: folder)
        let second = app(large: true)
        let meeting = second.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", pad ? "Spring fair plan" : "Latest recording")).firstMatch
        reach(second, meeting, "the meeting")
        meeting.tap()
        if !pad { XCTAssertTrue(second.staticTexts["Audio kept"].firstMatch.waitForExistence(timeout: 10)) }
        keep("large-meeting")
        if pad {
            // One column at this size, clear of the sidebar and inside the page
            inside(second, second.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Copy'")).firstMatch, "Copy")
            inside(second, second.staticTexts["Spring fair plan"].firstMatch, "the title", sidebarToo: true)
            let (tab, menu) = (second.buttons["Summary"].firstMatch.frame, second.buttons["More"].firstMatch.frame)
            XCTAssertTrue(tab.width > 60 && tab.maxX < menu.minX, "the whole Summary tab shows: \(tab)")
            second.buttons["Transcript"].firstMatch.tap()
            inside(second, second.staticTexts["Audio kept"].firstMatch, "Audio kept")
            inside(second, second.buttons["Speed"].firstMatch, "Speed")
            keep("large-transcript")
        }
        let short = second.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Short version'")).firstMatch
        reach(second, short, "Short version")
        short.tap()
        reach(second, second.buttons["Next moment"], "Next moment")
        keep("large-short")
        reach(second, second.buttons["Play the whole meeting"], "Play the whole meeting")
        if pad {
            second.buttons["Continue recording"].firstMatch.tap()
            XCTAssertTrue(second.buttons["Stop"].firstMatch.waitForExistence(timeout: 10))
            if second.buttons["Got it"].waitForExistence(timeout: 3) { second.buttons["Got it"].tap() }
            inside(second, second.buttons["Stop"].firstMatch, "Stop")
            inside(second, second.buttons["My notes"].firstMatch, "My notes")
            keep("large-recording")
            second.buttons["Stop"].firstMatch.tap()
            XCTAssertTrue(second.buttons["Continue recording"].firstMatch.waitForExistence(timeout: 20) || second.buttons["Transcript"].firstMatch.exists)
        }
        second.terminate()
    }
}

private extension XCUIApplication {
    /// The list behind a sheet has the same names
    /// Chooses a person in "Who are you meeting?". A tap while the sheet still slides in can miss,
    /// so it is repeated until the choice shows
    @MainActor func chooseInSheet(_ name: String) {
        let show = buttons["Show"].firstMatch
        for _ in 0..<4 where !show.isEnabled {
            sheetButton(name).tap()
            _ = show.wait(for: \.isEnabled, toEqual: true, timeout: 3)
        }
        XCTAssertTrue(show.isEnabled, "\(name) is chosen")
    }

    @MainActor func sheetButton(_ name: String) -> XCUIElement {
        let all = buttons.matching(NSPredicate(format: "label BEGINSWITH %@", name))
        _ = all.firstMatch.waitForExistence(timeout: 5)
        return all.allElementsBoundByIndex.last { $0.isHittable } ?? all.firstMatch
    }
}

// ===== A meeting that is only typed =====

extension IdeasUITests {
    /// Every note file under a folder, as text
    private func written(_ root: URL) -> String {
        let files = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL }.filter { $0.pathExtension == "md" } ?? []
        return files.compactMap { try? String(contentsOf: $0, encoding: .utf8) }.joined()
    }

    @MainActor private func aTypedMeeting(dark: Bool, large: Bool) throws {
        defer { XCUIDevice.shared.appearance = .light }
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("ideas-\(UUID().uuidString)")
        try fill(vault)
        defer { try? FileManager.default.removeItem(at: vault) }
        let name = large ? "large-" : dark ? "dark-" : ""
        let app = app(["QUIRE_VAULT_PATH": vault.path], dark: dark, large: large)
        let new = pad ? app.buttons["New meeting"].firstMatch : app.buttons["Write without recording"].firstMatch
        reach(app, new, "a new meeting without recording")
        if !pad { keep(name + "typed-home") }
        new.tap()
        let editor = app.textViews["My notes"].firstMatch
        XCTAssertTrue(editor.waitForExistence(timeout: 10))
        editor.tap()
        editor.typeText("Frost is late\nring the hall by Friday")
        app.buttons["Promise"].firstMatch.tap()
        let mine = app.buttons["I promised"].firstMatch
        XCTAssertTrue(mine.waitForExistence(timeout: 5))
        keep(name + "typed-who")
        mine.tap()
        let marked = "Frost is late\n- [ ] me: ring the hall by Friday"
        XCTAssertEqual(editor.value as? String, marked)
        // Typing goes on where the mark left the cursor
        editor.typeText(" noon\nplant in April")
        app.buttons["Decision"].firstMatch.tap()
        XCTAssertEqual(editor.value as? String, marked + " noon\n- Decision: plant in April")
        keep(name + "typed-editing")
        app.buttons["Done"].firstMatch.tap()

        let box = app.descendants(matching: .any).matching(NSPredicate(format: "label == 'me: ring the hall by Friday noon'")).firstMatch
        XCTAssertTrue(box.waitForExistence(timeout: 10))
        XCTAssertEqual(box.value as? String, "Not done")
        XCTAssertGreaterThanOrEqual(box.frame.height, 44)
        reach(app, box, "the box")
        box.tap()
        let done = NSPredicate(format: "value == 'Done'")
        expectation(for: done, evaluatedWith: box)
        waitForExpectations(timeout: 10)
        keep(name + "typed-ticked")

        // Who was there, with nothing recorded
        let people = app.buttons["Add people"].firstMatch
        if !people.isHittable { app.swipeDown() }
        reach(app, people, "Add people")
        people.tap()
        let add = app.buttons["Add someone"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: 5))
        add.tap()
        reach(app, app.buttons["Sam Lee"].firstMatch, "Sam Lee")
        app.buttons["Sam Lee"].firstMatch.tap()
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        keep(name + "typed-people")
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Sam Lee"].firstMatch.waitForExistence(timeout: 10))
        // The file itself, wherever it is by now
        var said = ""
        for _ in 0..<20 {
            said = written(vault) + (appFolder().map(written) ?? "")
            if said.contains("- [x] me: ring the hall by Friday noon\n- Decision: plant in April"), said.contains("source: \"typed\"") { break }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssertTrue(said.contains("- [x] me: ring the hall by Friday noon\n- Decision: plant in April"), "the tick is in the file")
        app.terminate()
        if let folder = appFolder() {
            for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where name.hasSuffix(".md") {
                let file = folder.appendingPathComponent(name)
                if (try? String(contentsOf: file, encoding: .utf8))?.contains("ring the hall by Friday noon") == true { try? FileManager.default.removeItem(at: file) }
            }
        }
    }

    @MainActor func testAMeetingWithoutARecording() throws { try aTypedMeeting(dark: false, large: false) }
    @MainActor func testAMeetingWithoutARecordingInTheDark() throws { try aTypedMeeting(dark: true, large: false) }
    @MainActor func testAMeetingWithoutARecordingInLargeText() throws { try aTypedMeeting(dark: false, large: true) }

    /// What was typed counts in Before you meet, late things first
    @MainActor func testBeforeYouMeetReadsTypedNotes() throws {
        defer { XCUIDevice.shared.appearance = .light }
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("ideas-\(UUID().uuidString)")
        try fill(vault)
        defer { try? FileManager.default.removeItem(at: vault) }
        var note = typedMeeting(title: "Garden walk", now: Date().addingTimeInterval(-86_400 * 9), deviceID: device)
        note.speakers = [Speaker(slot: 1, name: "Sam Lee", person: person(1))]
        note.body = "\n## Notes\n\n- [ ] Sam: order the compost by tomorrow\n- [x] Sam: lend the ladder\n- [ ] me: draw the beds\n- Decision: beans by the wall\nFrost is late\n"
        try Data(renderNote(note).utf8).write(to: vault.appendingPathComponent("\(note.id).md"))
        for (dark, large) in [(false, false), (true, false), (false, true)] {
            let app = app(["QUIRE_VAULT_PATH": vault.path], dark: dark, large: large)
            go(app, "People")
            let open = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Before you meet'")).firstMatch
            reach(app, open, "Before you meet")
            open.tap()
            let sam = app.sheetButton("Sam Lee")
            reach(app, sam, "Sam Lee")
            app.chooseInSheet("Sam Lee")
            reach(app, app.buttons["Show"].firstMatch, "Show")
            app.buttons["Show"].firstMatch.tap()
            let late = app.buttons.matching(NSPredicate(format: "label CONTAINS 'order the compost' AND label CONTAINS 'Late, due '")).firstMatch
            reach(app, late, "the late promise")
            XCTAssertFalse(late.label.contains("tomorrow"), "the day itself, not a word that has gone stale")
            keep((large ? "large-" : dark ? "dark-" : "") + "typed-before")
            XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label CONTAINS 'ladder'")).firstMatch.exists, "a ticked one is done")
            reach(app, app.buttons.matching(NSPredicate(format: "label CONTAINS 'draw the beds'")).firstMatch, "yours, without saying who you are")
            app.terminate()
        }
    }
}
