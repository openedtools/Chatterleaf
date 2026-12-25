// AC-IOS-2: the desktop vault shown read-only, using the shared, fictional fixture vault.

import XCTest

final class QuireUITests: XCTestCase {
    /// A fresh copy of the shared fictional vault: the app writes its own recordings into the vault
    /// it opens, so the repository's fixture is never opened directly
    private var fixtureVault: String {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try? FileManager.default.copyItem(at: source, to: copy)
        // The device that wrote the fixture's meetings says what it is (sync-format.md section 9b)
        let devices = copy.appendingPathComponent("_devices")
        try? FileManager.default.createDirectory(at: devices, withIntermediateDirectories: true)
        try? Data("{\"quire\":1,\"id\":\"dev-0a1b2c3d\",\"name\":\"Windows PC\",\"platform\":\"windows\"}\n".utf8).write(to: devices.appendingPathComponent("dev-0a1b2c3d.json"))
        return copy.path
    }

    @MainActor private func launch(vault: String?) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        if let vault { app.launchEnvironment["QUIRE_VAULT_PATH"] = vault }
        app.launch()
        return app
    }

    @MainActor func testWithoutAVaultSettingsOfferToChooseOne() {
        let app = launch(vault: nil)
        XCTAssertTrue(app.staticTexts["Record & Transcribe"].waitForExistence(timeout: 5))
        app.buttons["Settings"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        app.buttons["Library"].tap()
        XCTAssertTrue(app.switches["Sync with iCloud"].waitForExistence(timeout: 5))
        app.buttons["Use a folder instead"].tap()
        XCTAssertTrue(app.alerts.buttons["Choose the folder"].waitForExistence(timeout: 5))
    }

    /// PAD8: Home's title stays at the top, clear of the clock and camera, when the page scrolls
    @MainActor func testHomeTitleStaysPinnedWhenScrolled() {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = fixtureVault
        // Larger text, so the page is taller than the screen and scrolls
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryXXXL"]
        app.launch()
        let title = app.staticTexts["Record & Transcribe"]
        XCTAssertTrue(app.staticTexts["Garden Club"].firstMatch.waitForExistence(timeout: 5))
        for _ in 0..<3 { app.scrollViews.firstMatch.swipeUp() }
        XCTAssertTrue(title.exists && title.isHittable, "the title is still on screen")
        XCTAssertGreaterThan(title.frame.minY, app.windows.firstMatch.frame.minY + 44, "the title sits below the status bar")
    }

    @MainActor func testSettingsIsReachableFromEveryPlace() {
        let app = launch(vault: fixtureVault)
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 5))
        app.buttons["Meetings"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Settings"].firstMatch.isHittable, "on Meetings")
        app.staticTexts["Garden Club"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Settings"].firstMatch.isHittable, "inside a folder")
        app.buttons["Settings"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
    }

    @MainActor func testAMeetingFromAnotherDeviceIsRenamedHereAndSyncSaysHowItIs() {
        let app = launch(vault: fixtureVault)
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 5))
        app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label ENDSWITH 'Windows PC'")).firstMatch.waitForExistence(timeout: 5), "each row says where it was recorded")
        app.staticTexts["Garden club budget"].tap()
        app.buttons["More"].tap()
        XCTAssertFalse(app.buttons["Continue recording"].exists)
        app.buttons["Rename"].tap()
        let field = app.textFields["Name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText(" agreed")
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts["Garden club budget agreed"].waitForExistence(timeout: 5))
        let meeting = XCTAttachment(screenshot: app.screenshot())
        meeting.name = "from-another-device"
        meeting.lifetime = .keepAlways
        add(meeting)

        app.navigationBars.buttons.firstMatch.tap()
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Settings"].firstMatch.tap()
        app.buttons["Library"].tap()
        XCTAssertTrue(app.buttons["Show in Files"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["sync-line"].exists)
        let settings = XCTAttachment(screenshot: app.screenshot())
        settings.name = "sync-settings"
        settings.lifetime = .keepAlways
        add(settings)
    }

    @MainActor func testDesktopMeetingsFoldersAndPeopleAppearReadOnly() {
        let app = launch(vault: fixtureVault)
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 5))
        app.buttons.containing(.staticText, identifier: "Garden Club").firstMatch.tap()
        app.staticTexts["Garden club budget"].tap()
        XCTAssertTrue(app.staticTexts["Welcome to the garden club budget meeting."].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Alex Rivera"].exists, "the speaker is linked to a person")
        app.buttons["Summary"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Buy one bench'")).firstMatch.exists)
        XCTAssertTrue(app.staticTexts["Recorded on your Windows PC. Edit it there."].exists)

        XCTAssertTrue(app.staticTexts["Recorded on your Windows PC. Edit it there."].exists)
        XCTAssertFalse(app.buttons["Delete audio now"].exists, "desktop meetings are read-only (F-IOS-VAULT-4)")

        app.tabBars.buttons["People"].tap()
        XCTAssertTrue(app.staticTexts["Alex Rivera"].waitForExistence(timeout: 5))
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testRetentionIsChosenInSettingsWithItsLimitsSaidPlainly() {
        let app = launch(vault: nil)
        app.buttons["Settings"].tap()
        // Found by typing, and opened at its place
        let search = app.textFields["Search settings"]
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("keep audio")
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Keep audio'")).firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Privacy"].waitForExistence(timeout: 5))
        let week = app.buttons["For 7 days"], month = app.buttons["For 30 days"]
        XCTAssertTrue(week.waitForExistence(timeout: 5))
        XCTAssertTrue(week.isSelected, "the desktop's default")
        month.tap()
        XCTAssertTrue(month.isSelected && !week.isSelected, "one at a time")
        app.buttons["More about this"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'outside Chatterleaf\\'s control'")).firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'cannot delete anything'")).firstMatch.exists)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "settings-retention"
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testWithAVaultARecordingCanGoIntoADesktopFolder() {
        let app = launch(vault: fixtureVault)
        XCTAssertTrue(app.staticTexts["Garden Club"].waitForExistence(timeout: 5))
        app.buttons["Record"].tap()
        let picker = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Save in'")).firstMatch
        XCTAssertTrue(app.buttons["Start recording"].waitForExistence(timeout: 5))
        for _ in 0..<5 where !(picker.exists && picker.isHittable) { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(picker.waitForExistence(timeout: 5))
        XCTAssertEqual(picker.label, "Save in, Not in a folder", "unfiled unless a folder is chosen (PI14)")
        picker.tap()
        app.buttons["Garden Club"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Save in, Garden Club"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'The meeting moves into your Chatterleaf folder when it ends.'")).firstMatch.exists)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "record-into-folder"
        shot.lifetime = .keepAlways
        add(shot)
    }
}
