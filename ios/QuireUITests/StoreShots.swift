// Photographs the real screens for the App Store pictures, over a made-up library. Skipped unless
// asked for: TEST_RUNNER_STORE_SHOTS=1 xcodebuild test-without-building ... (see ios/store/README.md).

import VaultKit
import XCTest

final class StoreShots: XCTestCase {
    private let vault = FileManager.default.temporaryDirectory.appendingPathComponent("store-\(UUID().uuidString)")
    private let device = "dev-0a1b2c3d"
    private let people = ["Nora Rivera", "Sam Lee", "Priya Shah", "Jordan Patel", "Morgan Bell", "Robin Cole", "Dana Wu", "Kit Olsen", "Theo Marsh"]

    private func id(_ kind: String, _ n: Int) -> String { "01JC\(kind)" + String(repeating: "0", count: 19 - String(n).count) + "\(n)" }

    private let springFair = """

    ## Summary

    ## Summary

    The committee settled the plan for the spring fair. It moves to the first Saturday in May, with the plant stall by the gate and music from noon.

    ## Decisions

    - Hold the fair on Saturday, May 1
    - Put the plant stall by the gate
    - Keep entry free, with a donation box

    ## Action Items

    | Owner | Task | Due |
    | --- | --- | --- |
    | Nora Rivera | Book the village hall in case of rain | Friday |
    | Sam Lee | Ask the choir to sing at noon | Tuesday |
    | Priya Shah | Order seedlings for the stall | April 2 |

    ## Main Points

    - Last year's date clashed with the school play
    - Two more volunteers are needed for setup

    ## Notes

    Ask about the tea urn.

    """

    private func tasks(_ rows: [(String, String, String)], _ summary: String) -> String {
        "\n## Summary\n\n## Summary\n\n\(summary)\n\n## Action Items\n\n| Owner | Task | Due |\n| --- | --- | --- |\n"
            + rows.map { "| \($0.0) | \($0.1) | \($0.2) |" }.joined(separator: "\n") + "\n"
    }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["STORE_SHOTS"] != nil, "only when store pictures are wanted")
        continueAfterFailure = true
        let folders = ["Garden Club", "Choir", "Allotment", "Book Group"]
        for folder in folders + ["_people"] { try FileManager.default.createDirectory(at: vault.appendingPathComponent(folder), withIntermediateDirectories: true) }
        let t = "T09:30:00.000Z"
        try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: id("8Z0", 0), created: "2026-10-01\(t)", createdBy: device)).utf8)
            .write(to: vault.appendingPathComponent("quire-format.json"))
        for (i, name) in folders.enumerated() {
            let f = Folder(id: id("9F0", i), name: name, created: "2026-0\(i + 1)-05\(t)", updated: "2026-0\(i + 1)-05\(t)", updatedBy: device)
            try Data(renderFolder(f).utf8).write(to: vault.appendingPathComponent("\(name)/_folder.json"))
        }
        for (i, name) in people.enumerated() {
            let p = Person(id: id("7P0", i), name: name, aliases: [], created: "2026-01-05\(t)", updated: "2026-01-05\(t)", updatedBy: device, rev: 1, mergedInto: nil, extra: [], body: "")
            try Data(renderPerson(p).utf8).write(to: vault.appendingPathComponent("_people/\(p.id).md"))
        }
        // The first Saturday of May 2027 is May 1. Three people take turns, so each promise in the
        // summary is made by the person it names
        let talk = [
            "Let's start with the spring fair. Last year it clashed with the school play.", "The first Saturday in May is free. I checked with the hall this morning.",
            "Then May it is. Where do we want the plant stall?", "By the gate. People see it on the way in, and again on the way out.",
            "Could we have some music this year? The choir might sing at noon.", "Lovely. I can order the seedlings by April 2. They need a few weeks to grow.",
            "And I'll book the village hall by Friday, in case it rains.", "I'll ask the choir on Tuesday, before rehearsal.",
            "Are we still keeping entry free?", "Yes, with a donation box by the door.",
            "That worked well last time.", "We need two more people to help set up.",
            "I'll put a note in the newsletter.", "Who is looking after the tea urn?", "I have it at home. I'll bring it along.",
        ]
        let meetings: [(String, String, String, [Int], String)] = [
            ("Spring fair plan", "Garden Club", "2026-12-14", [0, 1, 2], springFair),
            ("Water tap repair", "Garden Club", "2026-12-07", [0, 2], tasks([("Nora Rivera", "Get a second quote for the tap", "Dec 18")], "The tap by the gate leaks. A repair takes a morning.")),
            ("Budget review", "Garden Club", "2026-11-23", [0, 1, 2, 8], ""), ("Winter planting", "Garden Club", "2026-11-16", [0, 1], ""),
            ("Winter concert", "Choir", "2026-12-12", [3, 4, 5, 0], tasks([("Nora Rivera", "Send the poster to the printer", "Wednesday")], "The concert has nine pieces and one interval.")),
            ("Rehearsal plan", "Choir", "2026-12-05", [3, 4, 0], ""), ("New music", "Choir", "2026-11-21", [3, 5], ""),
            ("Plot boundaries", "Allotment", "2026-12-10", [6, 7], ""), ("Seed order", "Allotment", "2026-11-28", [6, 7, 1], ""), ("Shed repairs", "Allotment", "2026-11-14", [6, 8], ""),
            ("January pick", "Book Group", "2026-12-09", [8, 2, 4], ""),
        ]
        for (n, (title, folder, date, there, body)) in meetings.enumerated() {
            let note = id("90M", n)
            let lines = (0..<24).map { i in
                Segment(id: "s\(String(format: "%02d", i))", start: Double(i * 20), end: Double(i * 20 + 5 + (i * (n + 3) * 5) % 13), speaker: Int64(i % there.count + 1), text: talk[i % talk.count])
            }
            let sidecar = Data(renderSidecar(noteID: note, segments: lines).utf8)
            let hash = sha256Hex(sidecar)
            let place = vault.appendingPathComponent(folder)
            try sidecar.write(to: place.appendingPathComponent(sidecarName(noteID: note, sha256: hash)))
            let meeting = Note(
                id: note, title: title, created: date + t, updated: date + t, updatedBy: device, rev: 1, started: date + t, ended: nil, durationS: 2480,
                language: nil, source: "recorded", mode: "transcript_only", speakers: there.enumerated().map { Speaker(slot: Int64($0 + 1), name: people[$1], person: id("7P0", $1)) },
                transcript: TranscriptRef(file: sidecarName(noteID: note, sha256: hash), sha256: hash, segments: Int64(lines.count)),
                summary: body.isEmpty ? nil : SummaryMeta(status: "done", generatedAt: date + t, model: "apple-on-device"),
                audio: AudioMeta(retention: "keep", expires: nil, state: "none", deletedAt: nil), extra: [], body: body.isEmpty ? "## Notes\n\nBring the list.\n" : body)
            try Data(renderNote(meeting).utf8).write(to: place.appendingPathComponent("\(note).md"))
        }
    }

    override func tearDown() { try? FileManager.default.removeItem(at: vault) }

    @MainActor private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    @MainActor private func launch(dark: Bool = false) -> XCUIApplication {
        XCUIDevice.shared.appearance = dark ? .dark : .light
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        app.launchArguments += ["-nameMeetingsAutomatically", "0", "-summarizeWhenRecordingEnds", "0"]
        app.launch()
        return app
    }

    @MainActor private func keep(_ name: String) {
        Thread.sleep(forTimeInterval: 1.5)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func button(_ app: XCUIApplication, _ start: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", start)).firstMatch
    }

    @MainActor private func go(_ app: XCUIApplication, _ place: String) {
        let tab = pad ? app.buttons[place].firstMatch : app.tabBars.buttons[place]
        if pad, !tab.waitForExistence(timeout: 5), app.buttons["Open the sidebar"].exists { app.buttons["Open the sidebar"].tap() }
        XCTAssertTrue(tab.waitForExistence(timeout: 8), place)
        tab.tap()
    }

    @MainActor func testMeetingsAndFolders() {
        let app = launch()
        keep("home")
        if !pad { go(app, "Meetings") }
        XCTAssertTrue(button(app, "Garden Club").waitForExistence(timeout: 8))
        keep("meetings")
        button(app, "Garden Club").press(forDuration: 1.2)
        XCTAssertTrue(app.buttons["Copy everything for AI"].waitForExistence(timeout: 5))
        keep("folder")
    }

    @MainActor func testAMeeting() {
        let app = launch()
        if !pad { go(app, "Meetings") }
        XCTAssertTrue(button(app, "Garden Club").waitForExistence(timeout: 8))
        button(app, "Garden Club").tap()
        XCTAssertTrue(button(app, "Spring fair plan").waitForExistence(timeout: 8))
        keep("folder-list")
        button(app, "Spring fair plan").tap()
        if !pad, app.buttons["Summary"].waitForExistence(timeout: 5) { keep("transcript"); app.buttons["Summary"].tap() }
        keep("summary")
        app.swipeUp(velocity: .slow)
        keep("summary-lower")
    }

    @MainActor func testSettings() {
        let app = launch()
        go(app, "Settings")
        XCTAssertTrue((pad ? app.buttons["General"] : app.staticTexts["Keep audio"]).firstMatch.waitForExistence(timeout: 8))
        keep("settings")
        app.swipeUp(velocity: .slow)
        keep("settings-lower")
    }

    @MainActor func testDarkPages() {
        defer { XCUIDevice.shared.appearance = .light }
        let app = launch(dark: true)
        keep("home-dark")
        if !pad {
            go(app, "Meetings")
            XCTAssertTrue(button(app, "Garden Club").waitForExistence(timeout: 8))
            keep("meetings-dark")
        }
        go(app, "Settings")
        keep("settings-dark")
    }

    @MainActor func testPeople() {
        let app = launch()
        go(app, "People")
        XCTAssertTrue(app.staticTexts["Nora Rivera"].firstMatch.waitForExistence(timeout: 8))
        keep("people")
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Web'")).firstMatch.tap()
        let nora = button(app, "Nora Rivera, ")
        XCTAssertTrue(nora.waitForExistence(timeout: 8))
        keep("web")
        nora.tap()
        XCTAssertTrue(app.buttons["Open Nora Rivera"].waitForExistence(timeout: 5))
        keep("web-chosen")
        app.buttons["Open Nora Rivera"].tap()
        XCTAssertTrue(app.staticTexts["Agreed to do"].firstMatch.waitForExistence(timeout: 8))
        keep("person")
    }

    @MainActor func testRecording() {
        defer { XCUIDevice.shared.appearance = .light }
        for dark in [false, true] {
            let app = launch(dark: dark)
            let record = pad ? app.buttons["Record now"].firstMatch : app.buttons["Record"].firstMatch
            XCTAssertTrue(record.waitForExistence(timeout: 8))
            record.tap()
            if app.buttons["Start recording"].waitForExistence(timeout: 4) { app.buttons["Start recording"].tap() }
            if app.buttons["Got it"].waitForExistence(timeout: 5) { app.buttons["Got it"].tap() }
            Thread.sleep(forTimeInterval: 10.5)
            keep(dark ? "recording-dark" : "recording")
            app.terminate()
        }
    }
}
