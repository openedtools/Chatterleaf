// IQ1 (AC-IOS-11): the cloud requests, answers, errors and the cost guide, with no network. The
// prices come from the desktop's own file, so both apps show the same figures.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private func body(_ request: URLRequest) throws -> [String: Any] {
    let data = try #require(request.httpBody)
    return try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
}

@Test func openAIAndGeminiGetTheChatShapeWithABearerKey() throws {
    for provider in [CloudProvider.openai, .gemini, .groq, .openrouter] {
        let request = try cloudRequest(provider, model: "m-1", key: "test-key", instructions: "Be brief.", prompt: "Hello")
        #expect(request.httpMethod == "POST")
        #expect(request.url == provider.endpoint)
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer test-key")
        #expect(request.value(forHTTPHeaderField: "x-api-key") == nil)
        let json = try body(request)
        #expect(json["model"] as? String == "m-1")
        let messages = try #require(json["messages"] as? [[String: String]])
        #expect(messages == [["role": "system", "content": "Be brief."], ["role": "user", "content": "Hello"]])
    }
    #expect(CloudProvider.gemini.endpoint.host == "generativelanguage.googleapis.com")
    #expect(CloudProvider.openai.endpoint.host == "api.openai.com")
}

@Test func openRouterMayOnlyUseCompaniesThatKeepNothing() throws {
    let sent = try body(cloudRequest(.openrouter, model: "openai/gpt-6-luna", key: "k", instructions: "I", prompt: "P"))
    let rules = try #require(sent["provider"] as? [String: Any])
    #expect(rules["data_collection"] as? String == "deny")
    #expect(rules["zdr"] as? Bool == true)
    #expect(try body(cloudRequest(.groq, model: "m", key: "k", instructions: "I", prompt: "P"))["provider"] == nil)
    #expect(CloudProvider.groq.endpoint.host == "api.groq.com")
    #expect(CloudProvider.openrouter.endpoint.host == "openrouter.ai")
}

@Test func claudeGetsTheMessagesShapeWithItsOwnHeaders() throws {
    let request = try cloudRequest(.claude, model: "claude-haiku-5-5", key: "test-key", instructions: "Be brief.", prompt: "Hello")
    #expect(request.url?.absoluteString == "https://api.anthropic.com/v1/messages")
    #expect(request.value(forHTTPHeaderField: "x-api-key") == "test-key")
    #expect(request.value(forHTTPHeaderField: "anthropic-version") == "2023-06-01")
    #expect(request.value(forHTTPHeaderField: "Authorization") == nil)
    let json = try body(request)
    #expect(json["system"] as? String == "Be brief.")
    #expect(json["max_tokens"] as? Int == 8192)
    #expect((json["messages"] as? [[String: String]]) == [["role": "user", "content": "Hello"]])
}

@Test func answersAreReadFromEachShape() throws {
    let chat = ###"{"choices":[{"message":{"role":"assistant","content":"## Summary\nTwo benches."},"finish_reason":"stop"}]}"###
    #expect(try cloudAnswer(.openai, status: 200, data: Data(chat.utf8)) == "## Summary\nTwo benches.")
    #expect(try cloudAnswer(.gemini, status: 200, data: Data(chat.utf8)) == "## Summary\nTwo benches.")
    let claude = #"{"content":[{"type":"thinking","thinking":"hm"},{"type":"text","text":"Two "},{"type":"text","text":"benches."}],"stop_reason":"end_turn"}"#
    #expect(try cloudAnswer(.claude, status: 200, data: Data(claude.utf8)) == "Two benches.", "only text blocks, joined")
}

@Test func emptyAndRefusedAnswersAreNamed() {
    let empty = #"{"choices":[{"message":{"content":"  "},"finish_reason":"stop"}]}"#
    #expect(throws: TextModelError.emptyAnswer) { try cloudAnswer(.openai, status: 200, data: Data(empty.utf8)) }
    let filtered = #"{"choices":[{"message":{"content":""},"finish_reason":"content_filter"}]}"#
    #expect(throws: TextModelError.refused) { try cloudAnswer(.openai, status: 200, data: Data(filtered.utf8)) }
    let refusal = #"{"content":[],"stop_reason":"refusal"}"#
    #expect(throws: TextModelError.refused) { try cloudAnswer(.claude, status: 200, data: Data(refusal.utf8)) }
    #expect(throws: TextModelError.emptyAnswer) { try cloudAnswer(.gemini, status: 200, data: Data("not json".utf8)) }
    let openAIRefusal = #"{"choices":[{"message":{"content":null,"refusal":"I can't help with that."},"finish_reason":"stop"}]}"#
    #expect(throws: TextModelError.refused) { try cloudAnswer(.openai, status: 200, data: Data(openAIRefusal.utf8)) }
}

@Test func answersCutShortAreNeverTakenAsWhole() {
    let cut = #"{"choices":[{"message":{"content":"Half a summ"},"finish_reason":"length"}]}"#
    #expect(throws: TextModelError.tooLong) { try cloudAnswer(.gemini, status: 200, data: Data(cut.utf8)) }
    let claudeCut = #"{"content":[{"type":"text","text":"Half"}],"stop_reason":"max_tokens"}"#
    #expect(throws: TextModelError.tooLong) { try cloudAnswer(.claude, status: 200, data: Data(claudeCut.utf8)) }
}

@Test func errorsReadInPlainWords() {
    func problem(_ provider: CloudProvider, _ status: Int, _ json: String = "{}") -> TextModelError? {
        do { _ = try cloudAnswer(provider, status: status, data: Data(json.utf8)); return nil } catch { return error as? TextModelError }
    }
    #expect(problem(.openai, 401) == .unavailable("OpenAI did not accept the key. Check it in Settings, Summaries and Ask."))
    #expect(problem(.claude, 429)?.isUnavailable(containing: "no credit left") == true)
    #expect(problem(.gemini, 503) == .unavailable("Google is not responding right now. Try again in a little while."))
    // Gemini's compatible endpoint sends its error as a list
    #expect(problem(.gemini, 400, #"[{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}]"#)
        == .unavailable("Google did not accept the key. Check it in Settings, Summaries and Ask."))
    #expect(problem(.gemini, 404, #"[{"error":{"message":"models/x is not found"}}]"#)
        == .unavailable("Google returned an error (404): models/x is not found."))
    #expect(problem(.gemini, 400, #"[{"error":{"message":"The input token count exceeds the maximum number of tokens allowed"}}]"#) == .tooLong)
    #expect(problem(.openai, 400, #"{"error":{"message":"This model's maximum context length is 400000 tokens."}}"#) == .tooLong)
    #expect(problem(.claude, 400, #"{"error":{"type":"invalid_request_error","message":"prompt is too long: 250000 tokens"}}"#) == .tooLong)
    #expect(problem(.groq, 413, #"{"error":{"message":"Request too large for model `openai/gpt-oss-120b` on tokens per minute (TPM): Limit 8000, Requested 13000"}}"#)?
        .isUnavailable(containing: "too long for your Groq plan") == true)
    #expect(problem(.openrouter, 404, #"{"error":{"code":404,"message":"No endpoints found matching your data policy"}}"#)?.isUnavailable(containing: "without keeping what you send") == true)
    #expect(problem(.openrouter, 200, #"{"error":{"code":402,"message":"Insufficient credits"}}"#)?.isUnavailable(containing: "no credit left") == true)
    #expect(problem(.openai, 404, #"{"error":{"message":"The model does not exist"}}"#)
        == .unavailable("OpenAI returned an error (404): The model does not exist."))
}

@Test func theModelSendsOneRequestAndReturnsTheAnswer() async throws {
    let seen = Seen()
    let model = CloudModel(provider: .claude, model: "claude-haiku-5-5", key: "test-key") { request in
        await seen.add(request)
        return (Data(#"{"content":[{"type":"text","text":"Sam orders the benches."}]}"#.utf8), 200)
    }
    #expect(model.name == "claude-haiku-5-5")
    #expect(await model.contextTokens == cloudContextTokens)
    #expect(try await model.respond(instructions: "I", prompt: "P") == "Sam orders the benches.")
    let requests = await seen.requests
    #expect(requests.count == 1)
    #expect(requests.first?.url?.host == "api.anthropic.com")
}

@Test func aWholeMeetingGoesInOneCall() async throws {
    // An hour of talk is about 60,000 characters; the summary should not be split for it
    let seen = Seen()
    let model = CloudModel(provider: .gemini, model: "gemini-2.5-flash-lite", key: "k") { request in
        await seen.add(request)
        return (Data(###"{"choices":[{"message":{"content":"## Summary\nDone."}}]}"###.utf8), 200)
    }
    let segments: [Segment] = (0..<600).map { (i: Int) -> Segment in
        let start = Double(i * 6)
        return Segment(id: "seg-\(i)", start: start, end: start + 5, speaker: nil,
                       text: "Line \(i) of the made-up garden club meeting about benches, taps and the pond rota.")
    }
    _ = try await Summarizer(model: model).summarize(segments: segments, speakers: [:], notes: nil)
    #expect(await seen.requests.count == 1)
}

actor Seen {
    var requests: [URLRequest] = []
    func add(_ request: URLRequest) { requests.append(request) }
}

extension TextModelError {
    func isUnavailable(containing text: String) -> Bool {
        if case let .unavailable(reason) = self { return reason.contains(text) }
        return false
    }
}

// ===== The cost guide, from the desktop's price file =====

private func prices() throws -> CloudPrices {
    let file = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("frontend/src/config/cloud-prices.json")
    return try CloudPrices(data: Data(contentsOf: file))
}

@Test func everyProviderHasPricesAndADefault() throws {
    let p = try prices()
    for provider in CloudProvider.allCases {
        let list = try #require(p.prices(provider)?.models)
        #expect(!list.isEmpty)
        #expect(p.defaultModel(provider) != nil)
        #expect(list.allSatisfy { $0.inPerM > 0 && $0.outPerM > 0 })
    }
    #expect(p.prices(.gemini)?.freeTierNote?.isEmpty == false)
}

@Test func meetingCostsMatchTheDesktop() {
    // The desktop's formula and rounding (cloudPrices.ts): 12,000 tokens in, 1,000 out
    let prices = CloudPrices.sample
    let nano = ModelPrice(id: "gpt-5-nano", inPerM: 0.05, outPerM: 0.4, tokenFactor: nil, recommended: true)
    let haiku = ModelPrice(id: "claude-haiku-5-5", inPerM: 0.1, outPerM: 0.5, tokenFactor: 1.3, recommended: true)
    #expect(abs(prices.meetingCost(nano) - 0.001) < 1e-12)
    #expect(abs(prices.meetingCost(haiku) - 0.00221) < 1e-12)
    #expect(formatMeetingCost(0.001) == "about $0.001")
    #expect(formatMeetingCost(0.00221) == "about $0.002")
    #expect(formatMeetingCost(0.0096) == "about $0.01")
    #expect(formatMeetingCost(0.045) == "about $0.05")
    #expect(formatMeetingCost(0.36) == "about $0.4")
    #expect(formatMeetingCost(1.2) == "about $1")
    #expect(formatMeetingCost(0.0004) == "under $0.001")
}

@Test func theCostLineNamesTheCheapest() {
    let p = CloudPrices.sample
    #expect(p.checkedDate == "30 November 2026")
    #expect(p.costLine(.openai, model: "gpt-5-nano") == "About $0.001 for an hour-long meeting, the cheapest here. Prices checked 30 November 2026.")
    #expect(p.costLine(.openai, model: "gpt-5-mini")
        == "About $0.005 for an hour-long meeting. Cheapest here: gpt-5-nano, about $0.001. Prices checked 30 November 2026.")
    #expect(p.costLine(.openai, model: "gpt-unknown")?.hasPrefix("No price on file for this model.") == true)
    #expect(p.costLine(.claude, model: "x") == nil, "no prices, no line")
}

extension CloudPrices {
    static var sample: CloudPrices {
        try! CloudPrices(data: Data(#"""
        {"checked":"2026-11-30","meeting":{"inputTokens":12000,"outputTokens":1000},
         "providers":{"openai":{"company":"OpenAI","pricesUrl":"https://example.com","models":[
           {"id":"gpt-5-mini","inPerM":0.25,"outPerM":2.0},
           {"id":"gpt-5-nano","inPerM":0.05,"outPerM":0.4,"recommended":true}]}}}
        """#.utf8))
    }
}
