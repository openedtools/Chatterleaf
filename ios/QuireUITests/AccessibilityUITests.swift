// AC-IOS-10, F-IOS-UI-1: every control on every screen has a spoken label (none falls back to a
// symbol name), and the screens are captured in dark mode and at the largest accessibility text
// size for review. All content is made up.

import RecordingKit
import XCTest

final class AccessibilityUITests: XCTestCase {
    private let device = "dev-7e570002"

    override func setUpWithError() throws {
        // It walks the iPhone's tabs. On iPad WorkspaceUITests checks the labels of its own pages.
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .phone, "the iPhone's pages")
    }

    private func vaultWithPhoneMeeting() throws -> String {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("docs/vault-fixtures/canonical")
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent("vault-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: source, to: copy)
        var session = RecordingSession(folder: copy, title: "Pond benches", started: Date().addingTimeInterval(-600), deviceID: device, transcriptOnly: true)
        try session.add(text: "We agreed to buy two benches for the pond.", start: 2, end: 6)
        try session.bookmark(at: 3)
        try session.finish(at: Date().addingTimeInterval(-500), duration: 10)
        return copy.path
    }

    @MainActor private func launch(largeText: Bool = false) throws -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["QUIRE_FRESH_DEFAULTS"] = "1"
        app.launchEnvironment["QUIRE_VAULT_PATH"] = try vaultWithPhoneMeeting()
        app.launchEnvironment["QUIRE_DEVICE_ID"] = device
        app.launchEnvironment["QUIRE_MODEL_DIR"] = NSTemporaryDirectory()
        // No real model in the folder, and the microphone no longer waits for one (plan PAD10)
        app.launchEnvironment["QUIRE_PRETEND_MIC"] = "1"
        if largeText { app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"] }
        app.launch()
        return app
    }

    /// Every button, switch, slider and text field has a label a person would say, on the whole
    /// screen: checked, then scrolled and checked again until the bottom
    @MainActor private func checkLabels(_ app: XCUIApplication, _ screen: String) {
        Thread.sleep(forTimeInterval: 1)
        let top = places(app)
        var last = top
        for _ in 0..<6 {
            checkVisibleLabels(app, screen)
            app.swipeUp()
            Thread.sleep(forTimeInterval: 1) // the bounce at the end is not scrolling
            let now = places(app)
            if now == last { break }
            last = now
        }
        // Back to the top, no further: one swipe too many closes a sheet
        for _ in 0..<6 {
            if places(app) == top { break }
            app.swipeDown()
            Thread.sleep(forTimeInterval: 1)
        }
    }

    /// Where the words are, to tell whether a swipe moved the screen. Not the buttons: Home's Record
    /// button pulses, also behind a sheet, so it is never twice in the same place.
    @MainActor private func places(_ app: XCUIApplication) -> [CGRect] {
        // One snapshot of the screen, not a query per text: a live transcript has hundreds of lines
        guard let tree = try? app.snapshot() else { return [] }
        return Self.descendants(of: tree).filter { $0.elementType == .staticText }.map { $0.frame.integral }
    }

    private static func descendants(of node: XCUIElementSnapshot) -> [XCUIElementSnapshot] {
        node.children.flatMap { [$0] + descendants(of: $0) }
    }

    @MainActor private func checkVisibleLabels(_ app: XCUIApplication, _ screen: String) {
        // Let sheets and the reminder finish sliding in, so every frame is read at rest
        Thread.sleep(forTimeInterval: 1)
        let switches = app.switches.allElementsBoundByIndex
        let labelledSwitches = switches.filter { !$0.label.isEmpty }.map(\.frame)
        let controls = app.buttons.allElementsBoundByIndex + switches
            + app.sliders.allElementsBoundByIndex + app.textFields.allElementsBoundByIndex
        // The system keyboard and its predictive-text bar are Apple's, not the app's
        let keyboard = app.keyboards.firstMatch
        let keyboardFrame = keyboard.exists ? keyboard.frame.insetBy(dx: 0, dy: -60) : .null
        for control in controls where control.exists && control.isHittable {
            if keyboardFrame.contains(control.frame) { continue }
            // A toggle's inner switch sits inside the labelled toggle; VoiceOver reads them as one
            if control.elementType == .switch, control.label.isEmpty, labelledSwitches.contains(where: { $0.insetBy(dx: -4, dy: -1).contains(control.frame) }) { continue }
            let label = control.label.trimmingCharacters(in: .whitespaces)
            XCTAssertFalse(label.isEmpty, "\(screen): a \(control.elementType) at \(control.frame) has no label")
            XCTAssertNil(label.wholeMatch(of: /[a-z]+(\.[a-z]+)+/), "\(screen): \"\(label)\" is a symbol name, not a label")
        }
    }

    @MainActor private func keep(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    @MainActor private func walk(_ app: XCUIApplication, prefix: String) {
        XCTAssertTrue(app.buttons["Record"].waitForExistence(timeout: 10))
        checkLabels(app, "Home")
        keep(app, "\(prefix)-home")

        // Leftover recordings from other tests can push the row down the page
        let unfiled = app.buttons.containing(.staticText, identifier: "Not in a folder").firstMatch
        _ = unfiled.waitForExistence(timeout: 5)
        for _ in 0..<8 where !(unfiled.exists && unfiled.isHittable) { app.swipeUp() }
        unfiled.tap()
        // Recordings left on the simulator by other tests can push it down the list at large text
        let meeting = app.staticTexts["Pond benches"]
        _ = meeting.waitForExistence(timeout: 3)
        for _ in 0..<12 where !(meeting.exists && meeting.isHittable) { app.swipeUp() }
        meeting.tap()
        XCTAssertTrue(app.buttons["Ask about this meeting"].waitForExistence(timeout: 5))
        checkLabels(app, "Meeting")
        keep(app, "\(prefix)-meeting")
        app.buttons["Ask about this meeting"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Done"].waitForExistence(timeout: 5))
        checkLabels(app, "Ask")
        app.buttons["Done"].tap()
        app.navigationBars.buttons.firstMatch.tap()
        app.navigationBars.buttons.firstMatch.tap()

        app.buttons["Settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        checkLabels(app, "Settings")
        keep(app, "\(prefix)-settings")
        app.buttons["Home"].tap()

        app.buttons["Record"].tap()
        XCTAssertTrue(app.navigationBars["Record"].waitForExistence(timeout: 5))
        checkLabels(app, "Record sheet")
        // At the largest text sizes the sheet scrolls
        for _ in 0..<4 where !app.buttons["Start recording"].isHittable { app.swipeUp() }
        app.buttons["Start recording"].tap()
        XCTAssertTrue(app.staticTexts["New Recording"].waitForExistence(timeout: 5))
        checkLabels(app, "Recording")
        keep(app, "\(prefix)-recording")
        for _ in 0..<4 where !app.buttons["Read more"].isHittable { app.swipeUp() }
        app.buttons["Read more"].tap()
        XCTAssertTrue(app.staticTexts["Why it matters"].waitForExistence(timeout: 5))
        checkLabels(app, "Consent guidance")
        keep(app, "\(prefix)-consent")
    }

    @MainActor func testEveryControlIsLabelledInDarkMode() throws {
        XCUIDevice.shared.appearance = .dark
        defer { XCUIDevice.shared.appearance = .light }
        walk(try launch(), prefix: "dark")
    }

    @MainActor func testEveryControlIsLabelledAtTheLargestTextSize() throws {
        walk(try launch(largeText: true), prefix: "large")
    }
}
