// The drawn look, the People pages and giving a folder to an AI (plan Phase Y), over a made-up
// library. Works on iPhone and iPad.

import VaultKit
import XCTest

final class DrawnUITests: XCTestCase {
    private let vault = FileManager.default.temporaryDirectory.appendingPathComponent("drawn-\(UUID().uuidString)")
    private let day = "T09:30:00.000Z"

    private func id(_ kind: String, _ n: Int) -> String { "01JC\(kind)" + String(repeating: "0", count: 19 - String(n).count) + "\(n)" }

    override func setUpWithError() throws {
        continueAfterFailure = false
        let files = FileManager.default
        for folder in ["Garden Club", "Choir", "Allotment", "_people"] { try files.createDirectory(at: vault.appendingPathComponent(folder), withIntermediateDirectories: true) }
        try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: id("8Z0", 0), created: "2026-10-01\(day)", createdBy: "dev-0a1b2c3d")).utf8)
            .write(to: vault.appendingPathComponent("quire-format.json"))
        for (i, name) in ["Garden Club", "Choir", "Allotment"].enumerated() {
            let f = Folder(id: id("9F0", i), name: name, created: "2026-0\(i + 1)-05\(day)", updated: "2026-0\(i + 1)-05\(day)", updatedBy: "dev-0a1b2c3d")
            try Data(renderFolder(f).utf8).write(to: vault.appendingPathComponent("\(name)/_folder.json"))
        }
        let people = ["Alex Rivera", "Sam Lee", "Priya Shah", "Jordan Patel", "Morgan Bell", "Robin Cole", "Dana Wu", "Kit Olsen"]
        for (i, name) in people.enumerated() {
            let p = Person(id: id("7P0", i), name: name, aliases: [], created: "2026-01-05\(day)", updated: "2026-01-05\(day)", updatedBy: "dev-0a1b2c3d", rev: 1, mergedInto: nil, extra: [], body: "")
            try Data(renderPerson(p).utf8).write(to: vault.appendingPathComponent("_people/\(p.id).md"))
        }
        let meetings: [(String, String, String, [Int])] = [
            ("Budget review", "Garden Club", "2026-11-03", [0, 1, 2]), ("Spring planting", "Garden Club", "2026-11-10", [0, 1]),
            ("Water tap repair", "Garden Club", "2026-11-17", [0, 2]), ("Concert programme", "Choir", "2026-11-05", [3, 4, 5]),
            ("Rehearsal plan", "Choir", "2026-11-12", [3, 4, 0]), ("Plot boundaries", "Allotment", "2026-11-08", [6, 7]),
            ("Seed order", "Allotment", "2026-11-15", [6, 7, 1]), ("Open day", "", "2026-11-20", [0, 3, 6]),
        ]
        for (n, (title, folder, date, there)) in meetings.enumerated() {
            let note = id("90M", n)
            let lines = (0..<24).map { i in
                let words = String(repeating: "We can look at this again next week. ", count: 1 + (i * (n + 3) * 7) % 5)
                return Segment(id: "s\(String(format: "%02d", i))", start: Double(i * 20), end: Double(i * 20 + 12 + (i * n) % 7), speaker: Int64(i % there.count + 1), text: words.trimmingCharacters(in: .whitespaces))
            }
            let sidecar = Data(renderSidecar(noteID: note, segments: lines).utf8)
            let hash = sha256Hex(sidecar)
            let place = folder.isEmpty ? vault : vault.appendingPathComponent(folder)
            try sidecar.write(to: place.appendingPathComponent(sidecarName(noteID: note, sha256: hash)))
            let meeting = Note(
                id: note, title: title, created: date + day, updated: date + day, updatedBy: "dev-0a1b2c3d", rev: 1, started: date + day, ended: nil, durationS: 480,
                language: nil, source: "recorded", mode: "audio", speakers: there.enumerated().map { Speaker(slot: Int64($0 + 1), name: people[$1], person: id("7P0", $1)) },
                transcript: TranscriptRef(file: sidecarName(noteID: note, sha256: hash), sha256: hash, segments: Int64(lines.count)), summary: nil,
                audio: AudioMeta(retention: "d7", expires: nil, state: "deleted", deletedAt: date + day), extra: [], body: "## Notes\n\nBring the list.\n")
            try Data(renderNote(meeting).utf8).write(to: place.appendingPathComponent("\(note).md"))
        }
    }

    override func tearDown() { try? FileManager.default.removeItem(at: vault) }

    @MainActor private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    @MainActor private func launch(dark: Bool = false) -> XCUIApplication {
        XCUIDevice.shared.appearance = dark ? .dark : .light
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launch()
        return app
    }

    @MainActor private func go(_ app: XCUIApplication, _ place: String) {
        let button = pad ? app.buttons[place].firstMatch : app.tabBars.buttons[place]
        XCTAssertTrue(button.waitForExistence(timeout: 8), place)
        button.tap()
    }

    @MainActor private func keep(_ name: String) {
        Thread.sleep(forTimeInterval: 1)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func tour(_ app: XCUIApplication, _ look: String) {
        if pad, app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden Club, '")).firstMatch.waitForExistence(timeout: 8) {
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden Club, '")).firstMatch.tap()
        }
        keep("1-home-\(look)")
        if !pad {
            go(app, "Meetings")
            keep("2-meetings-\(look)")
        }
        go(app, "People")
        XCTAssertTrue(app.staticTexts["Alex Rivera"].firstMatch.waitForExistence(timeout: 8))
        keep("3-people-\(look)")
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Web'")).firstMatch.tap()
        let alex = app.buttons["Alex Rivera, 5 meetings"].firstMatch
        XCTAssertTrue(alex.waitForExistence(timeout: 8))
        keep("4-web-\(look)")
        alex.tap()
        XCTAssertTrue(app.buttons["Open Alex Rivera"].waitForExistence(timeout: 5))
        keep("5-web-chosen-\(look)")
        app.buttons["Open Alex Rivera"].tap()
        XCTAssertTrue(app.staticTexts["Budget review"].firstMatch.waitForExistence(timeout: 8))
        keep("6-person-\(look)")
    }

    @MainActor func testTheDrawnLookAndPeople() { tour(launch(), "light") }
    @MainActor func testTheDrawnLookAndPeopleInTheDark() {
        defer { XCUIDevice.shared.appearance = .light }
        tour(launch(dark: true), "dark")
    }

    @MainActor func testAFolderIsCopiedForAnAIAndOffersFiles() {
        let app = launch()
        if !pad { go(app, "Meetings") }
        let folder = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Garden Club'")).firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 8))
        folder.press(forDuration: 1.2)
        XCTAssertTrue(app.buttons["Copy everything for AI"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Export as one file"].exists)
        XCTAssertTrue(app.buttons["Export each as a file"].exists)
        keep("7-folder-menu")
        app.buttons["Copy everything for AI"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Copied 3 meetings, about '")).firstMatch.waitForExistence(timeout: 5))
        keep("8-copied")
        // The file goes to the share sheet with the folder's name
        Thread.sleep(forTimeInterval: 4)
        folder.press(forDuration: 1.2)
        app.buttons["Export as one file"].tap()
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Save to Files' OR identifier == 'ActivityListView'")).firstMatch.waitForExistence(timeout: 10))
        keep("9-share")
    }
}
