import Testing
@testable import RecordingKit

@Test func everySettingHasItsOwnNameAndEverySectionHasSettings() {
    #expect(Set(allSettings.map(\.id)).count == allSettings.count)
    for part in SettingsPart.allCases { #expect(allSettings.contains { $0.part == part }, "\(part)") }
}

@Test func searchFindsByNameThenByOtherWords() {
    #expect(searchSettings("claude").map(\.id).contains("summary-model"))
    #expect(searchSettings("micro").first?.id == "microphone")
    #expect(searchSettings("NOISE").map(\.id) == ["voice-isolation"])
    #expect(searchSettings("keep au").first?.id == "retention")
    #expect(searchSettings("german").map(\.id) == ["summary-language"])
    #expect(Set(searchSettings("detect speakers").map(\.id)) == ["speaker-model", "detect-on-save"])
    #expect(searchSettings("remind").first?.id == "reminder")
    #expect(Set(Retention.choices) == Set(Retention.allCases), "every choice is offered")
    #expect(searchSettings("  ").isEmpty && searchSettings("zebra").isEmpty)
}

@Test func thePrivacySentenceSaysOnlyWhatIsTrue() {
    func said(_ sound: String?, _ text: String?, _ summaries: Bool, _ keep: Retention, _ cloud: Bool) -> String {
        privacySentence(soundTo: sound, textTo: text, summaries: summaries, retention: keep, cloudAllowed: cloud).map(\.text).joined()
    }
    #expect(said(nil, nil, false, .d7, false) == "Speech is turned into text on this iPhone, no summary model is set up yet, recordings keep their audio for 7 days, and nothing is sent to cloud services.")
    #expect(said("Soniox", "Anthropic", true, .keep, true) == "The sound of live recordings goes to Soniox to be turned into text, summaries, names, Ask and the transcript check use Anthropic, so the transcript and your notes go there, recordings are kept until you delete them, and cloud services are allowed.")
    #expect(said(nil, nil, true, .off, true).hasSuffix("cloud services are allowed but none is used."))
    for part in privacySentence(soundTo: nil, textTo: nil, summaries: true, retention: .d7, cloudAllowed: false) where part.setting != nil {
        #expect(allSettings.contains { $0.id == part.setting })
    }
}

private struct Echo: TextModel {
    var name: String { "echo" }
    var contextTokens: Int { get async { 4000 } }
    func respond(instructions: String, prompt: String) async throws -> String { prompt.contains("Order the benches") ? "Benches." : "Nothing." }
}

@Test func aMeetingThatWasOnlyTypedCanBeSummarized() async throws {
    #expect(try await Summarizer(model: Echo()).summarize(segments: [], notes: "Order the benches") == "Benches.")
    await #expect(throws: TextModelError.nothingToSummarize) { _ = try await Summarizer(model: Echo()).summarize(segments: [], notes: "  ") }
}
