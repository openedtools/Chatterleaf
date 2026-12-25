// IQ review: the desktop's price file is built into the app, so the Settings model picker is
// never empty, and with the cloud switch off Apple's model is used and nothing can be sent.

import Foundation
import RecordingKit
import Testing
@testable import Quire

@Test func thePriceFileIsBuiltIntoTheApp() throws {
    let prices = try #require(cloudPrices, "cloud-prices.json must be in the app bundle")
    for provider in CloudProvider.allCases {
        #expect(prices.defaultModel(provider) != nil, "\(provider.rawValue) has a model to start with")
    }
}

@Test @MainActor func withTheSwitchOffAppleIsUsedAndNothingIsSent() async throws {
    let defaults = UserDefaults.standard
    let before = (defaults.object(forKey: cloudAllowedKey), defaults.object(forKey: summaryEngineKey))
    defer {
        defaults.set(before.0, forKey: cloudAllowedKey)
        defaults.set(before.1, forKey: summaryEngineKey)
    }
    defaults.set(false, forKey: cloudAllowedKey)
    defaults.set(CloudProvider.gemini.rawValue, forKey: summaryEngineKey)
    #expect(activeProvider() == nil)
    #expect(currentModel() is AppleModel)
    // Even a request built by hand is refused before it leaves, stand-in or not
    let request = try cloudRequest(.gemini, model: "gemini-2.5-flash-lite", key: "k", instructions: "I", prompt: "P")
    await #expect(throws: TextModelError.unavailable("Cloud services are off.")) { _ = try await cloudSend(request) }
    // Nor with the switch on, until the person has agreed to this provider by name
    let agreedBefore = agreed(to: .gemini)
    defer { setAgreed(agreedBefore, to: .gemini) }
    defaults.set(true, forKey: cloudAllowedKey)
    setAgreed(false, to: .gemini)
    #expect(activeProvider() == nil && currentModel() is AppleModel)
    await #expect(throws: TextModelError.unavailable("Cloud services are off.")) { _ = try await cloudSend(request) }
    setAgreed(true, to: .gemini)
    #expect(activeProvider() == .gemini)
    // Work under way stops when another is chosen, though the person agreed to both
    let otherBefore = agreed(to: .openrouter)
    defer { setAgreed(otherBefore, to: .openrouter) }
    setAgreed(true, to: .openrouter)
    defaults.set(CloudProvider.openrouter.rawValue, forKey: summaryEngineKey)
    await #expect(throws: TextModelError.unavailable("Another AI was chosen in Settings, so this stopped.")) { _ = try await cloudSend(request) }
}

@Test func theConsentNamesEverythingSentWithoutAsking() {
    #expect(providerConfirmation(.gemini).contains("This includes summaries and names made when a recording ends."))
}

@Test func everyLicenceNamedInTheAppIsInTheApp() {
    for file in ["Apache-2.0", "fastcluster", "NemoTextProcessing", "OFL-Source-Sans-3", "OFL-Source-Serif-4"] {
        #expect((licenceText(file) ?? "").count > 400, "\(file)")
    }
    #expect(Bundle.main.url(forResource: "PrivacyInfo", withExtension: "xcprivacy") != nil)
}

@Suite(.serialized) @MainActor struct TurningCloudOn {
    private static let keys = [cloudAllowedKey, summaryEngineKey, transcriptionEngineKey, sonioxAgreedKey]

    @Test func aCompanyAllowedEarlierNeverComesBackByItself() {
        let defaults = UserDefaults.standard
        let before = Self.keys.map { ($0, defaults.object(forKey: $0)) }
        let claude = agreed(to: .claude)
        defer {
            for (key, value) in before { defaults.set(value, forKey: key) }
            setAgreed(claude, to: .claude)
        }
        // Soniox and Claude allowed once, then everything turned off
        defaults.set(sonioxEngine, forKey: transcriptionEngineKey)
        defaults.set(true, forKey: sonioxAgreedKey)
        defaults.set(CloudProvider.claude.rawValue, forKey: summaryEngineKey)
        setAgreed(true, to: .claude)
        defaults.set(false, forKey: cloudAllowedKey)
        turnCloudOn()
        #expect(cloudAllowed())
        #expect(chosenProvider() == nil)
        #expect(!agreed(to: .claude))
        #expect(defaults.string(forKey: transcriptionEngineKey) != sonioxEngine)
        #expect(!defaults.bool(forKey: sonioxAgreedKey))
        // While it is on, allowing a second one leaves the first alone
        setAgreed(true, to: .claude)
        turnCloudOn()
        #expect(agreed(to: .claude))
    }
}

@Test @MainActor func aSummaryNotSavedYetSurvivesTheAppBeingEnded() {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString)/unsaved.json")
    let drafts = SummaryDrafts(file: file)
    drafts.keep("a", .init(text: "Half a summary", pasted: false))
    drafts.write()
    #expect(SummaryDrafts(file: file).kept["a"]?.text == "Half a summary")
    drafts.drop("a")
    #expect(SummaryDrafts(file: file).kept.isEmpty)
}
