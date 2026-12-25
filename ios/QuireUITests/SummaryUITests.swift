// A summary of one's own on screen, on iPhone and iPad: pasted back from an AI chat, changed by
// hand, never lost by leaving, and a way to connect an AI. All content is made up.

import RecordingKit
import VaultKit
import XCTest

final class SummaryUITests: XCTestCase {
    private let device = "dev-7e570009"
    private var vault = URL(fileURLWithPath: "/")
    private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    @MainActor private func launch() throws -> XCUIApplication {
        continueAfterFailure = false
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        vault = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: vault)
        var session = RecordingSession(folder: vault, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        try session.add(text: "We agreed to buy two benches for the pond.", start: 2, end: 6)
        try session.finish(at: Date().addingTimeInterval(-500), duration: 10)
        if pad { XCUIDevice.shared.orientation = .landscapeLeft }
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = vault.path
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_NO_APPLE_AI"] = "1"
        app.launch()
        openSummary(app)
        return app
    }

    @MainActor private func openSummary(_ app: XCUIApplication) {
        if !pad {
            XCTAssertTrue(app.staticTexts["Not in a folder"].waitForExistence(timeout: 10))
            app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch.tap()
        }
        let meeting = app.buttons.matching(NSPredicate(format: pad ? "label BEGINSWITH 'Pond benches, '" : "label CONTAINS 'Pond benches'")).firstMatch
        XCTAssertTrue(meeting.waitForExistence(timeout: 15))
        meeting.tap()
        let tab = app.buttons["Summary"].firstMatch
        if tab.waitForExistence(timeout: pad ? 2 : 8) { tab.tap() }
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        Thread.sleep(forTimeInterval: 0.8)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name + (pad ? "-ipad" : "-iphone")
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func saved() -> String {
        let files = FileManager.default.enumerator(at: vault, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL } ?? []
        return files.filter { $0.pathExtension == "md" }.compactMap { try? String(contentsOf: $0, encoding: .utf8) }.first { $0.contains("Pond benches") } ?? ""
    }

    @MainActor private func scroll(to element: XCUIElement, _ app: XCUIApplication) {
        for _ in 0..<6 where !element.isHittable { app.swipeUp(velocity: .slow) }
    }

    @MainActor func testMyOwnSummaryIsWrittenChangedAndKept() throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["No summary yet"].waitForExistence(timeout: 8))
        keep(app, "summary-ways")
        let write = app.buttons["Write the summary"]
        scroll(to: write, app)
        write.tap()
        let field = app.textViews["Summary"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("## Decided\nTwo benches.")
        // Leaving asks first
        app.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(app.alerts["Leave without saving?"].waitForExistence(timeout: 5))
        app.alerts.buttons["Keep editing"].tap()
        keep(app, "summary-editor")
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts["Two benches."].waitForExistence(timeout: 10))
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'AI generated'")).firstMatch.exists, "my words are not called AI generated")
        XCTAssertTrue(saved().contains("Two benches.") && saved().contains("summary_by"))
        app.buttons["Edit summary"].tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(" And a map. ")
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'And a map.'")).firstMatch.waitForExistence(timeout: 10))
        keep(app, "summary-mine")
        // Pasting over my own words asks first
        UIPasteboard.general.string = "Something else."
        let paste = app.buttons["Paste"].firstMatch
        scroll(to: paste, app)
        paste.tap()
        XCTAssertTrue(app.alerts["Replace your summary?"].waitForExistence(timeout: 8))
        app.alerts.buttons["Cancel"].tap()
        XCTAssertTrue(saved().contains("And a map."))
    }

    @MainActor func testWordsNotSavedYetAreStillThereAfterTheAppIsEnded() throws {
        let app = try launch()
        let write = app.buttons["Write the summary"]
        XCTAssertTrue(write.waitForExistence(timeout: 8))
        scroll(to: write, app)
        write.tap()
        let field = app.textViews["Summary"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("Half a thought")
        // iOS ends apps that are out of sight
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10) || app.state == .runningBackgroundSuspended)
        Thread.sleep(forTimeInterval: 1)
        app.terminate()
        app.launch()
        openSummary(app)
        let go = app.buttons["Go on with it"]
        XCTAssertTrue(go.waitForExistence(timeout: 8))
        keep(app, "summary-unsaved")
        go.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertTrue((field.value as? String ?? "").contains("Half a thought"))
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts["Half a thought"].waitForExistence(timeout: 10))
        XCTAssertFalse(go.exists, "saved, so nothing is left to go on with")
    }

    @MainActor func testTheMeetingGoesToMyAIAndItsAnswerComesBack() throws {
        let app = try launch()
        let copy = app.buttons["Copy for your AI"]
        XCTAssertTrue(copy.waitForExistence(timeout: 8))
        scroll(to: copy, app)
        copy.tap()
        let paste = app.buttons["Paste"].firstMatch
        XCTAssertTrue(paste.waitForExistence(timeout: 5))
        // Pasted straight back, it is noticed
        paste.tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'That is the meeting you copied'")).firstMatch.waitForExistence(timeout: 8))
        // The answer, as an AI gives it
        UIPasteboard.general.string = "## Decided\nBuy two benches for the pond."
        paste.tap()
        let field = app.textViews["Summary"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        XCTAssertTrue((field.value as? String ?? "").contains("two benches for the pond"))
        // iOS says for a few seconds where the words came from, and on an iPhone that covers Save
        for _ in 0..<4 where app.buttons["Save"].exists {
            app.buttons["Save"].tap()
            if app.buttons["Edit summary"].waitForExistence(timeout: 3) { break }
        }
        XCTAssertTrue(app.buttons["Edit summary"].waitForExistence(timeout: 10))
        keep(app, "summary-pasted")
    }

    @MainActor func testConnectingAnAIOpensItsSetting() throws {
        let app = try launch()
        let connect = app.buttons["Connect an AI"]
        XCTAssertTrue(connect.waitForExistence(timeout: 8))
        scroll(to: connect, app)
        connect.tap()
        XCTAssertTrue(app.buttons["Claude (Anthropic)"].waitForExistence(timeout: 8))
        app.buttons["Claude (Anthropic)"].tap()
        XCTAssertTrue(app.alerts["Send meetings to Anthropic?"].waitForExistence(timeout: 5))
        app.alerts.buttons["Allow"].tap()
        XCTAssertTrue(app.secureTextFields["Anthropic API key"].waitForExistence(timeout: 5))
        keep(app, "connect-claude")
    }

    @MainActor func testTheBuiltInModelAsksBeforeItsDownload() throws {
        let app = try launch()
        let connect = app.buttons["Connect an AI"]
        XCTAssertTrue(connect.waitForExistence(timeout: 8))
        scroll(to: connect, app)
        connect.tap()
        let builtIn = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Built-in, on this '")).firstMatch
        XCTAssertTrue(builtIn.waitForExistence(timeout: 8))
        builtIn.tap()
        let download = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Download ('")).firstMatch
        XCTAssertTrue(download.waitForExistence(timeout: 5))
        keep(app, "built-in")
        scroll(to: download, app)
        download.tap()
        XCTAssertTrue(app.alerts["Download the built-in model?"].waitForExistence(timeout: 5))
        app.alerts.buttons["Cancel"].tap()
        XCTAssertTrue(download.waitForExistence(timeout: 5), "nothing is downloaded")
    }
}
