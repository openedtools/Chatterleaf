// The switch under Settings, Library: Sync with iCloud. A folder stands in for iCloud.

import XCTest

final class ICloudUITests: XCTestCase {
    private func temp() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("icloud-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func vault() throws -> URL {
        let source = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: copy)
        return copy
    }

    @MainActor private func library(_ environment: [String: String], large: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment = environment.merging(["QUIRE_FRESH_DEFAULTS": "1"]) { a, _ in a }
        if large { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
        app.launch()
        XCTAssertTrue(app.buttons["Settings"].firstMatch.waitForExistence(timeout: 8))
        app.buttons["Settings"].firstMatch.tap()
        let part = app.buttons["Library"]
        XCTAssertTrue(part.waitForExistence(timeout: 5))
        for _ in 0..<6 where !part.isHittable { app.swipeUp() }
        part.tap()
        XCTAssertTrue(app.switches["Sync with iCloud"].waitForExistence(timeout: 5))
        return app
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor func testItIsAskedForTurnedOnAndTurnedOff() throws {
        let app = library(["QUIRE_ICLOUD_PATH": try temp().path])
        let toggle = app.switches["Sync with iCloud"]
        XCTAssertEqual(toggle.value as? String, "0", "off until the person says so")
        keep(app, "icloud-off")
        toggle.switches.firstMatch.tap()
        XCTAssertTrue(app.alerts["Sync with iCloud?"].waitForExistence(timeout: 5))
        keep(app, "icloud-asks")
        app.alerts.buttons["Cancel"].tap()
        XCTAssertEqual(toggle.value as? String, "0", "saying no leaves it off")
        toggle.switches.firstMatch.tap()
        app.alerts.buttons["Turn on"].tap()
        XCTAssertTrue(app.staticTexts["sync-line"].waitForExistence(timeout: 10))
        XCTAssertEqual(toggle.value as? String, "1")
        XCTAssertFalse(app.buttons["Stop using this folder"].exists)
        keep(app, "icloud-on")
        toggle.switches.firstMatch.tap()
        XCTAssertTrue(app.alerts["Stop syncing with iCloud?"].waitForExistence(timeout: 5))
        keep(app, "icloud-stops")
        app.alerts.buttons["Stop syncing"].tap()
        XCTAssertTrue(app.buttons["Use a folder instead"].waitForExistence(timeout: 5))
        XCTAssertEqual(toggle.value as? String, "0")
    }

    @MainActor func testWithoutICloudItSaysWhatToDo() {
        let app = library(["QUIRE_ICLOUD_PATH": ""])
        let toggle = app.switches["Sync with iCloud"]
        toggle.switches.firstMatch.tap()
        app.alerts.buttons["Turn on"].tap()
        XCTAssertTrue(app.staticTexts["icloud-problem"].waitForExistence(timeout: 10))
        XCTAssertEqual(toggle.value as? String, "0")
        keep(app, "icloud-unavailable")
    }

    @MainActor func testAFolderInUseCanStayOrMove() throws {
        let app = library(["QUIRE_ICLOUD_PATH": try temp().path, "QUIRE_VAULT_PATH": try vault().path])
        let toggle = app.switches["Sync with iCloud"]
        toggle.switches.firstMatch.tap()
        XCTAssertTrue(app.alerts.buttons["Move my meetings to iCloud"].waitForExistence(timeout: 5))
        keep(app, "icloud-folder-asks")
        app.alerts.buttons["Keep my folder, sync only keys"].tap()
        let move = app.buttons["Move my meetings to iCloud"]
        XCTAssertTrue(move.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Stop using this folder"].exists, "the folder goes on")
        keep(app, "icloud-keys-only")
        move.tap()
        app.alerts.buttons["Move my meetings to iCloud"].tap()
        XCTAssertTrue(app.buttons["Stop using this folder"].waitForNonExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts["sync-line"].label.hasPrefix("Up to date"), app.staticTexts["sync-line"].label)
        keep(app, "icloud-moved")
    }

    @MainActor func testItFitsTheLargestText() throws {
        let app = library(["QUIRE_ICLOUD_PATH": try temp().path], large: true)
        let toggle = app.switches["Sync with iCloud"]
        for _ in 0..<4 where !toggle.isHittable { app.swipeUp() }
        XCTAssertTrue(toggle.isHittable)
        keep(app, "icloud-largest-text")
    }
}
