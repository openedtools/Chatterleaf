// Plan PN1 and PN2: the Meetings tab (folders first, then meetings in no folder, with search),
// over the shared, fictional fixture vault.

import XCTest

final class MeetingsUITests: XCTestCase {
    private var fixtureVault: String {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try? FileManager.default.copyItem(at: source, to: copy)
        return copy.path
    }

    @MainActor private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = fixtureVault
        app.launch()
        return app
    }

    @MainActor func testMeetingsShowsFoldersFirstAndSearches() {
        let app = launch()
        app.tabBars.buttons["Meetings"].tap()
        XCTAssertTrue(app.navigationBars["Meetings"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Folders"].exists)
        XCTAssertTrue(app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.exists)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.lifetime = .keepAlways
        add(shot)

        let search = app.searchFields["Search meetings"]
        if !search.exists { app.swipeDown() }
        search.tap()
        search.typeText("budget")
        XCTAssertTrue(app.staticTexts["Garden club budget"].waitForExistence(timeout: 5))
        search.typeText(" nothing like this")
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'No Results'")).firstMatch.waitForExistence(timeout: 5))
    }

    @MainActor func testAFolderCanBeMadeOnThePhone() {
        let app = launch()
        app.tabBars.buttons["Meetings"].tap()
        app.buttons["New folder"].tap()
        let field = app.textFields["Name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("Choir")
        app.buttons["Make folder"].tap()
        XCTAssertTrue(app.buttons.containing(.staticText, identifier: "Choir").firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'the same on all your devices'")).firstMatch.exists)
    }

    /// Folders before a vault folder is chosen (the owner's request, 2026-11-30)
    @MainActor func testAFolderCanBeMadeWithNoVaultChosen() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launch()
        app.tabBars.buttons["Meetings"].tap()
        XCTAssertTrue(app.navigationBars["Meetings"].waitForExistence(timeout: 5))
        app.buttons["New folder"].tap()
        let field = app.textFields["Name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        // The phone's own folder persists between runs, so each run uses a new made-up name
        let name = "Choir \(UUID().uuidString.prefix(4))"
        field.typeText(name)
        app.buttons["Make folder"].tap()
        XCTAssertTrue(app.buttons.containing(.staticText, identifier: name).firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'they join it, matched by name'")).firstMatch.exists)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "folders-without-vault"
        shot.lifetime = .keepAlways
        add(shot)
    }

    // New meeting in a folder (F-NM-8, AC-NM-5)
    @MainActor func testAFolderHasANewMeetingButtonThatFilesTheRecordingThere() {
        let app = launch()
        app.tabBars.buttons["Meetings"].tap()
        app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.tap()
        let new = app.buttons["New meeting in Garden Club"]
        XCTAssertTrue(new.waitForExistence(timeout: 5))
        new.tap()
        // First run: the options open, with this folder chosen below the choice of a speech model
        XCTAssertTrue(app.buttons["Start recording"].waitForExistence(timeout: 5))
        for _ in 0..<5 where !app.buttons["Save in, Garden Club"].exists { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(app.buttons["Save in, Garden Club"].waitForExistence(timeout: 5))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "new-meeting-in-folder"
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// What could not be done is said on the page where it was tried, not only on Home
    @MainActor func testAProblemIsSaidWhereItHappens() {
        let app = launch()
        app.tabBars.buttons["Meetings"].tap()
        app.buttons["New folder"].tap()
        XCTAssertTrue(app.alerts["New folder"].waitForExistence(timeout: 5))
        app.alerts.buttons["Make folder"].tap()
        XCTAssertTrue(app.staticTexts["A folder needs a name."].waitForExistence(timeout: 5))
        app.buttons["Close this message"].tap()
        XCTAssertTrue(app.staticTexts["A folder needs a name."].waitForNonExistence(timeout: 5))
    }
}
