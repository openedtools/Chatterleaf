// Correcting a transcript on screen (the desktop's PL5 and PW2), on iPhone and iPad: a line by
// hand, a replace everywhere with its count and undo, saved into the vault's files. All content
// is made up.

import RecordingKit
import VaultKit
import XCTest

final class TranscriptEditUITests: XCTestCase {
    private let device = "dev-7e570004"
    private var vault = URL(fileURLWithPath: "/")

    override func setUpWithError() throws {
        continueAfterFailure = false
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        vault = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: vault)
        var session = RecordingSession(folder: vault, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        for (i, line) in ["Welcome to the pond comity.", "We agreed to buy two benchs.", "Sam will order the benchs by Friday."].enumerated() {
            try session.add(text: line, start: Double(i * 20), end: Double(i * 20 + 15))
        }
        try session.finish(at: Date().addingTimeInterval(-500), duration: 80)
    }

    @MainActor private func keep(_ name: String) {
        Thread.sleep(forTimeInterval: 0.6)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func savedLines() throws -> [String]? {
        try VaultReader(root: vault).read().meetings.first { $0.note.title == "Pond benches" }?.segments?.map(\.text)
    }

    @MainActor private func text(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    @MainActor func testALineIsCorrectedAndAWordReplacedEverywhere() throws {
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        if pad { XCUIDevice.shared.orientation = .landscapeLeft }
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launch()
        if !pad {
            XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))
            app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        }
        let row = app.staticTexts["Pond benches"].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.tap()

        let edit = app.buttons["Edit the transcript"]
        XCTAssertTrue(edit.waitForExistence(timeout: 10))
        keep("edit-button")
        edit.tap()
        app.buttons["Welcome to the pond comity."].tap()
        let field = app.descendants(matching: .any)["Line at 00:00"].firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText(" Hello.")
        XCTAssertTrue(app.staticTexts["Edited"].waitForExistence(timeout: 5))
        keep("edit-line")

        if pad {
            // Turning the iPad keeps the corrections, even if the editor has to be opened again
            for turn in [UIDeviceOrientation.portrait, .landscapeLeft] {
                XCUIDevice.shared.orientation = turn
                Thread.sleep(forTimeInterval: 1.5)
                if !app.buttons["Find and replace"].exists { edit.tap() }
                XCTAssertTrue(app.staticTexts["Edited"].waitForExistence(timeout: 5))
            }
        }

        app.buttons["Find and replace"].tap()
        let find = app.textFields["Find"]
        XCTAssertTrue(find.waitForExistence(timeout: 5))
        find.tap()
        find.typeText("benchs")
        app.textFields["Replace with"].tap()
        app.textFields["Replace with"].typeText("benches")
        XCTAssertTrue(app.staticTexts["2 lines would change."].waitForExistence(timeout: 5))
        keep("edit-replace")
        app.buttons["Replace all"].tap()
        XCTAssertTrue(app.buttons["We agreed to buy two benches."].waitForExistence(timeout: 5))
        app.buttons["Undo replace"].tap()
        XCTAssertTrue(app.buttons["We agreed to buy two benchs."].waitForExistence(timeout: 5))
        app.buttons["Replace all"].tap()
        XCTAssertEqual(try savedLines()?[1], "We agreed to buy two benchs.", "nothing is written before Save")
        app.buttons["Save"].tap()

        XCTAssertTrue(edit.waitForExistence(timeout: 10))
        XCTAssertTrue(text(app, "order the benches by Friday").waitForExistence(timeout: 10), "the meeting shows it at once")
        let saved = try XCTUnwrap(try savedLines())
        XCTAssertTrue(saved[0].contains("Hello."), saved[0])
        XCTAssertEqual(Array(saved[1...]), ["We agreed to buy two benches.", "Sam will order the benches by Friday."])

        // Opened again, the first words are still known and can be put back
        edit.tap()
        app.buttons["We agreed to buy two benches."].tap()
        XCTAssertTrue(app.staticTexts["It first said: We agreed to buy two benchs."].waitForExistence(timeout: 5))
        keep("edit-first-text")
        app.buttons["Put back the first text"].tap()
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.buttons["Discard"].waitForExistence(timeout: 5), "corrections are not lost without asking")
        app.buttons["Discard"].tap()
        XCTAssertTrue(edit.waitForExistence(timeout: 10))
        XCTAssertEqual(try savedLines()?[1], "We agreed to buy two benches.")
    }
}
