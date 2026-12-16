// Cloud summaries and Ask (plan IQ, F-IOS-AI-4): the request for each provider, reading its
// answer, its errors in plain words, and the cost guide from the desktop's dated price file.
// Nothing here opens a connection: the app passes in how a request is sent, so the tests run
// with no network.

import Foundation

public enum CloudProvider: String, CaseIterable, Sendable, Identifiable {
    case gemini, openai, claude, groq, openrouter

    public var id: String { rawValue }

    /// The company, as people know it
    public var company: String {
        switch self {
        case .gemini: "Google"
        case .openai: "OpenAI"
        case .claude: "Anthropic"
        case .groq: "Groq"
        case .openrouter: "OpenRouter"
        }
    }

    /// The name in the model picker
    public var label: String {
        switch self {
        case .gemini: "Gemini (Google)"
        case .openai: "OpenAI"
        case .claude: "Claude (Anthropic)"
        case .groq: "Groq"
        case .openrouter: "OpenRouter"
        }
    }

    /// The only address each provider's requests go to (the desktop's endpoints)
    public var endpoint: URL {
        switch self {
        case .gemini: URL(string: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions")!
        case .openai: URL(string: "https://api.openai.com/v1/chat/completions")!
        case .claude: URL(string: "https://api.anthropic.com/v1/messages")!
        case .groq: URL(string: "https://api.groq.com/openai/v1/chat/completions")!
        case .openrouter: URL(string: "https://openrouter.ai/api/v1/chat/completions")!
        }
    }

    /// Where a key is made
    public var keyURL: URL {
        switch self {
        case .gemini: URL(string: "https://aistudio.google.com/apikey")!
        case .openai: URL(string: "https://platform.openai.com/api-keys")!
        case .claude: URL(string: "https://platform.claude.com/settings/keys")!
        case .groq: URL(string: "https://console.groq.com/keys")!
        case .openrouter: URL(string: "https://openrouter.ai/settings/keys")!
        }
    }
}

/// The room a cloud model gets: the desktop sends a whole meeting in one call, and every
/// provider here takes far more than this, so only a meeting of several hours is split.
public let cloudContextTokens = 100_000

/// The desktop's answer budget for Claude, which covers thinking as well as the answer.
let claudeMaxTokens = 8192

/// The request for one call: the instructions as the system message, the prompt as the user's.
public func cloudRequest(_ provider: CloudProvider, model: String, key: String, instructions: String, prompt: String) throws -> URLRequest {
    var request = URLRequest(url: provider.endpoint, timeoutInterval: 180)
    request.httpMethod = "POST"
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    var body: [String: Any]
    switch provider {
    case .gemini, .openai, .groq, .openrouter:
        request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        body = ["model": model, "messages": [
            ["role": "system", "content": instructions],
            ["role": "user", "content": prompt],
        ]]
        // OpenRouter passes the meeting on to a company that runs the model: only to one that
        // neither keeps nor trains on it
        if provider == .openrouter { body["provider"] = ["data_collection": "deny", "zdr": true] }
    case .claude:
        request.setValue(key, forHTTPHeaderField: "x-api-key")
        request.setValue("2023-06-01", forHTTPHeaderField: "anthropic-version")
        body = ["model": model, "max_tokens": claudeMaxTokens, "system": instructions,
                "messages": [["role": "user", "content": prompt]]]
    }
    request.httpBody = try JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])
    return request
}

/// The answer's text from a provider's reply, or the error in the app's terms.
public func cloudAnswer(_ provider: CloudProvider, status: Int, data: Data) throws -> String {
    let parsed = try? JSONSerialization.jsonObject(with: data)
    // Gemini's compatible endpoint sends an error as a list holding one object
    let json = parsed as? [String: Any] ?? (parsed as? [[String: Any]])?.first
    guard (200..<300).contains(status) else { throw cloudError(provider, status: status, json: json) }
    let text: String
    switch provider {
    case .gemini, .openai, .groq, .openrouter:
        // OpenRouter can report the running company's error inside a reply that says it worked
        if json?["choices"] == nil, let error = json?["error"] as? [String: Any] {
            throw cloudError(provider, status: error["code"] as? Int ?? 500, json: json)
        }
        guard let choice = (json?["choices"] as? [[String: Any]])?.first else { throw TextModelError.emptyAnswer }
        let message = choice["message"] as? [String: Any]
        if choice["finish_reason"] as? String == "content_filter" || (message?["refusal"] as? String).map({ !$0.isEmpty }) == true {
            throw TextModelError.refused
        }
        // An answer cut off at the length limit is never saved as if it were whole
        if choice["finish_reason"] as? String == "length" { throw TextModelError.tooLong }
        text = message?["content"] as? String ?? ""
    case .claude:
        if json?["stop_reason"] as? String == "refusal" { throw TextModelError.refused }
        if json?["stop_reason"] as? String == "max_tokens" { throw TextModelError.tooLong }
        let blocks = json?["content"] as? [[String: Any]] ?? []
        text = blocks.filter { $0["type"] as? String == "text" }.compactMap { $0["text"] as? String }.joined()
    }
    guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw TextModelError.emptyAnswer }
    return text
}

private func cloudError(_ provider: CloudProvider, status: Int, json: [String: Any]?) -> TextModelError {
    let message = (json?["error"] as? [String: Any])?["message"] as? String ?? ""
    let lower = message.lowercased()
    if status == 400 || status == 413,
       ["context length", "context window", "too long", "too many tokens", "maximum context", "exceeds the maximum"].contains(where: lower.contains) {
        return .tooLong
    }
    let company = provider.company
    if provider == .groq, lower.contains("tokens per minute") || lower.contains("(tpm)"), status == 413 || lower.contains("too large") {
        return .unavailable("This meeting is too long for your Groq plan's limit per minute. Choose another model or provider, or check your plan with Groq.")
    }
    if provider == .openrouter, status == 404 || status == 503, lower.contains("data policy") || lower.contains("privacy") || lower.contains("routing requirements") || lower.contains("zdr") {
        return .unavailable("No company offers this model without keeping what you send. Choose another OpenRouter model.")
    }
    switch status {
    case 401, 403, 400 where lower.contains("api key"):
        return .unavailable("\(company) did not accept the key. Check it in Settings, Summaries and Ask.")
    case 402, 429:
        return .unavailable("\(company) refused the request: too many requests, or the account has no credit left. Try again later, or check your plan with \(company).")
    case 500...:
        return .unavailable("\(company) is not responding right now. Try again in a little while.")
    default:
        let detail = message.isEmpty ? "" : ": " + String(message.prefix(200))
        return .unavailable("\(company) returned an error (\(status))\(detail).")
    }
}

/// How a request is sent; the app passes the network, the tests a stand-in.
public typealias CloudSend = @Sendable (URLRequest) async throws -> (Data, Int)

/// A cloud model for summaries, Ask, names and prompts, behind the same interface as Apple's.
public struct CloudModel: TextModel {
    public let provider: CloudProvider
    public let model: String
    let key: String
    let send: CloudSend

    public init(provider: CloudProvider, model: String, key: String, send: @escaping CloudSend) {
        self.provider = provider
        self.model = model
        self.key = key
        self.send = send
    }

    public var name: String { model }
    public var contextTokens: Int { get async { cloudContextTokens } }

    public func respond(instructions: String, prompt: String) async throws -> String {
        let request = try cloudRequest(provider, model: model, key: key, instructions: instructions, prompt: prompt)
        let (data, status) = try await send(request)
        try Task.checkCancellation()
        return try cloudAnswer(provider, status: status, data: data)
    }
}

// ===== The cost guide (the desktop's `cloudPrices.ts`, from the same file) =====

public struct ModelPrice: Decodable, Sendable, Equatable {
    public let id: String
    /// US dollars per million input tokens
    public let inPerM: Double
    /// US dollars per million output tokens
    public let outPerM: Double
    /// A newer tokenizer that counts more tokens for the same text
    public let tokenFactor: Double?
    public let recommended: Bool?
}

public struct ProviderPrices: Decodable, Sendable {
    public let company: String
    public let pricesUrl: String
    public let freeTierNote: String?
    public let models: [ModelPrice]
}

public struct CloudPrices: Decodable, Sendable {
    public struct Meeting: Decodable, Sendable {
        public let inputTokens: Int
        public let outputTokens: Int
    }

    public let checked: String
    public let meeting: Meeting
    public let providers: [String: ProviderPrices]

    public init(data: Data) throws {
        self = try JSONDecoder().decode(CloudPrices.self, from: data)
    }

    public func prices(_ provider: CloudProvider) -> ProviderPrices? { providers[provider.rawValue] }

    /// US dollars for an hour-long meeting with this model
    public func meetingCost(_ model: ModelPrice) -> Double {
        (model.tokenFactor ?? 1) * (Double(meeting.inputTokens) * model.inPerM + Double(meeting.outputTokens) * model.outPerM) / 1_000_000
    }

    public func cheapest(_ provider: CloudProvider) -> ModelPrice? {
        prices(provider)?.models.min { meetingCost($0) < meetingCost($1) }
    }

    /// The model a provider starts with: the recommended one, else the cheapest
    public func defaultModel(_ provider: CloudProvider) -> String? {
        (prices(provider)?.models.first { $0.recommended == true } ?? cheapest(provider))?.id
    }

    /// "30 November 2026"
    public var checkedDate: String {
        let parts = checked.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3, (1...12).contains(parts[1]) else { return checked }
        let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
        return "\(parts[2]) \(months[parts[1] - 1]) \(parts[0])"
    }

    /// One sentence for under the model picker.
    public func costLine(_ provider: CloudProvider, model: String) -> String? {
        guard let cheapest = cheapest(provider) else { return nil }
        let date = "Prices checked \(checkedDate)."
        let cheapestText = "Cheapest here: \(cheapest.id), \(formatMeetingCost(meetingCost(cheapest)))."
        guard let price = prices(provider)?.models.first(where: { $0.id == model }) else {
            return "No price on file for this model. \(cheapestText) \(date)"
        }
        let cost = formatMeetingCost(meetingCost(price))
        let lead = cost.prefix(1).uppercased() + cost.dropFirst()
        if price.id == cheapest.id { return "\(lead) for an hour-long meeting, the cheapest here. \(date)" }
        return "\(lead) for an hour-long meeting. \(cheapestText) \(date)"
    }
}

/// One significant figure, as the desktop shows it: "about $0.002", or "under $0.001".
public func formatMeetingCost(_ dollars: Double) -> String {
    guard dollars > 0 else { return "under $0.001" }
    let exponent = floor(log10(dollars))
    let unit = pow(10, exponent)
    let rounded = (dollars / unit).rounded() * unit
    if rounded < 0.001 { return "under $0.001" }
    let decimals = max(0, -Int(floor(log10(rounded))))
    var text = String(format: "%.\(decimals)f", rounded)
    if text.contains(".") {
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
    }
    return "about $\(text)"
}
