// Cloud summaries and Ask in the app (plan IQ, F-IOS-AI-4, F-IOS-PRIV-4 and 5): the cloud switch,
// off by default; the provider and model chosen in Settings; keys in the Keychain on this iPhone
// only; and the one place that decides which model a summary, answer or name uses. With the
// switch off, Apple's model on this iPhone is used and nothing is sent anywhere.

import Foundation
import RecordingKit
import Security
import SwiftUI

let cloudAllowedKey = "allowCloudServices"
let summaryEngineKey = "summaryEngine"
let appleEngine = "apple"

func cloudModelKey(_ provider: CloudProvider) -> String { "cloudModel.\(provider.rawValue)" }

/// The desktop's confirmation, for this iPhone (desktop `CLOUD_CONFIRMATION`).
let cloudConfirmation = here("This lets you choose Google, OpenAI, Anthropic, Groq or OpenRouter for summaries and Ask, and Soniox for transcription, with your own keys. Chatterleaf asks again before anything goes to one you pick. Until you pick one, everything stays on this iPhone. You can turn this off at any time.")

// ===== Agreeing to each provider (App Review 5.1.2(i)) =====

private func agreedKey(_ provider: CloudProvider) -> String { "agreedToSend.\(provider.rawValue)" }

/// Whether the person has agreed to send meetings to this provider, named.
func agreed(to provider: CloudProvider) -> Bool { UserDefaults.standard.bool(forKey: agreedKey(provider)) }

func setAgreed(_ yes: Bool, to provider: CloudProvider) { UserDefaults.standard.set(yes, forKey: agreedKey(provider)) }

/// What goes to a provider, and when, said before the first time.
func providerConfirmation(_ provider: CloudProvider) -> String {
    let passedOn = provider == .openrouter
        ? " OpenRouter passes it on to the company that runs the model you choose; Chatterleaf asks it to use only companies that do not keep it or train on it." : ""
    return "To write summaries, answers and meeting names, Chatterleaf will send the meeting's transcript, your notes and your questions to \(provider.company), with your key. "
        + "This includes summaries and names made when a recording ends. \(provider.company)'s own terms and privacy policy apply to what it receives. Audio is not sent to \(provider.company)." + passedOn
}

func cloudAllowed() -> Bool { UserDefaults.standard.bool(forKey: cloudAllowedKey) }

/// The provider chosen for summaries and Ask, or nil for Apple's model.
func chosenProvider() -> CloudProvider? {
    UserDefaults.standard.string(forKey: summaryEngineKey).flatMap(CloudProvider.init(rawValue:))
}

/// The provider actually used now: the chosen one, only while the cloud switch is on and the
/// person has agreed to that provider.
func activeProvider() -> CloudProvider? { cloudAllowed() ? chosenProvider().flatMap { agreed(to: $0) ? $0 : nil } : nil }

/// The desktop's price file, built into the app (one file for both apps).
let cloudPrices: CloudPrices? = Bundle.main.url(forResource: "cloud-prices", withExtension: "json")
    .flatMap { try? Data(contentsOf: $0) }.flatMap { try? CloudPrices(data: $0) }

func chosenModel(_ provider: CloudProvider) -> String {
    let saved = UserDefaults.standard.string(forKey: cloudModelKey(provider)) ?? ""
    return saved.isEmpty ? (cloudPrices?.defaultModel(provider) ?? "") : saved
}

/// Which providers have a key saved, read from the Keychain once and kept current by Save and
/// Remove. Observed, so a reason or a disabled button shown anywhere updates when a key changes,
/// and views never read the Keychain on every redraw.
@MainActor @Observable
final class SavedKeys {
    static let shared = SavedKeys()
    private(set) var providers: Set<CloudProvider> = Set(CloudProvider.allCases.filter { Keychain.read($0) != nil })

    func has(_ provider: CloudProvider) -> Bool { providers.contains(provider) }

    func save(_ key: String, for provider: CloudProvider) throws {
        try Keychain.save(key, for: provider)
        providers.insert(provider)
    }

    func remove(_ provider: CloudProvider) {
        Keychain.remove(provider)
        providers.remove(provider)
    }
}

/// The model for summaries, Ask, names and prompts now.
func currentModel() -> any TextModel {
    guard let provider = activeProvider(), let key = Keychain.read(provider) else { return localModel() }
    return CloudModel(provider: provider, model: chosenModel(provider), key: key, send: cloudSend)
}

/// Why summaries and Ask cannot run now, in plain words, or nil when they can.
@MainActor func assistUnavailableReason() -> String? {
    guard let provider = activeProvider() else { return localUnavailableReason() }
    if !SavedKeys.shared.has(provider) { return "Add your \(provider.company) key in Settings, Summaries and Ask." }
    if chosenModel(provider).isEmpty { return "Choose a \(provider.company) model in Settings, Summaries and Ask." }
    return nil
}

/// Who makes answers now, for the line under Ask.
func assistSourceLine() -> String {
    if let provider = activeProvider() {
        return "Answers are made by \(provider.company) from the transcript and are AI generated; check them against the lines they cite."
    }
    return here("Answers come from the transcript on this iPhone and are AI generated; check them against the lines they cite.")
}

// ===== Sending =====

/// No cache, no cookies: each request carries only what the call needs.
private let cloudSession = URLSession(configuration: .ephemeral)

/// Sends one request to the chosen provider. In debug builds a UI test can swap in a stand-in
/// that answers without any network (QUIRE_CLOUD_STUB).
let cloudSend: CloudSend = { request in
    // Sent only when the cloud switch is on, and only to a provider's own address
    guard cloudAllowed(), let host = request.url?.host, CloudProvider.allCases.contains(where: { $0.endpoint.host == host && agreed(to: $0) }) else {
        throw TextModelError.unavailable("Cloud services are off.")
    }
    // Long work asks many times: what is left of it never goes to an AI the person has left
    guard activeProvider()?.endpoint.host == host else {
        throw TextModelError.unavailable("Another AI was chosen in Settings, so this stopped.")
    }
    #if DEBUG
    if ProcessInfo.processInfo.environment["QUIRE_CLOUD_STUB"] != nil { return stubAnswer(request) }
    #endif
    do {
        // net: summaries and Ask with the chosen provider, only with the cloud switch on (plan IQ)
        let (data, response) = try await cloudSession.data(for: request)
        return (data, (response as? HTTPURLResponse)?.statusCode ?? 0)
    } catch is CancellationError {
        throw CancellationError()
    } catch let error as URLError where error.code == .cancelled {
        throw CancellationError()
    } catch {
        let company = CloudProvider.allCases.first { $0.endpoint.host == host }?.company ?? "The provider"
        throw TextModelError.unavailable("Could not reach \(company). Check the internet connection and try again.")
    }
}

#if DEBUG
/// A made-up answer in the provider's own shape, for the UI tests.
private func stubAnswer(_ request: URLRequest) -> (Data, Int) {
    let sent = request.httpBody.flatMap { String(data: $0, encoding: .utf8) } ?? ""
    let text = sent.contains("You proofread meeting transcripts")
        ? "1 | pond | Pond | a name\\n2 | tap | trap | misheard word\\n3 | benches | beeches | misheard word\\n4 | benches | beeches | misheard word"
        : sent.contains("meeting_content")
        ? "The water tap costs forty pounds to fix [00:20]."
        : "# Pond benches\\n\\n## Summary\\nThe committee agreed to buy two benches.\\n\\n## Action Items\\n- Sam orders the benches by Friday."
    let body = request.url?.host == CloudProvider.claude.endpoint.host
        ? #"{"content":[{"type":"text","text":"\#(text)"}],"stop_reason":"end_turn"}"#
        : #"{"choices":[{"message":{"role":"assistant","content":"\#(text)"},"finish_reason":"stop"}]}"#
    return (Data(body.utf8), 200)
}
#endif

// ===== Keys =====

/// API keys in the Keychain, on this iPhone only: never synced to iCloud Keychain, never in a
/// backup another phone can restore, never in the vault or the settings file (F-IOS-PRIV-5).
enum Keychain {
    private static let service = "com.openedtools.notes.cloud-keys"

    private static func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: account,
         kSecAttrSynchronizable as String: false]
    }

    static func save(_ key: String, account: String) throws {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        SecItemDelete(query(account) as CFDictionary)
        var add = query(account)
        add[kSecValueData as String] = Data(trimmed.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    static func read(account: String) -> String? {
        var find = query(account)
        find[kSecReturnData as String] = true
        find[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(find as CFDictionary, &item) == errSecSuccess, let data = item as? Data,
              let key = String(data: data, encoding: .utf8), !key.isEmpty else { return nil }
        return key
    }

    static func remove(account: String) {
        SecItemDelete(query(account) as CFDictionary)
    }

    static func save(_ key: String, for provider: CloudProvider) throws { try save(key, account: provider.rawValue) }
    static func read(_ provider: CloudProvider) -> String? { read(account: provider.rawValue) }
    static func remove(_ provider: CloudProvider) { remove(account: provider.rawValue) }
}

struct KeychainError: LocalizedError {
    let status: OSStatus
    var errorDescription: String? { "The key could not be saved in the Keychain (\(status))." }
}

// ===== Settings =====

/// "Cloud services" in Settings: the switch, with the desktop's confirmation before it turns on.
struct CloudSwitchSection: View {
    @AppStorage(cloudAllowedKey) private var allowed = false
    @State private var confirming = false

    var body: some View {
        Section {
            Toggle("Allow sending data to cloud services", isOn: Binding(
                get: { allowed },
                set: { on in if on { confirming = true } else { allowed = false } }
            ))
            .tint(Theme.accentStrong)
        } header: {
            Text("Cloud services")
        } footer: {
            Text(allowed
                 ? here("On. Only the services you choose below are used, each after you allow it.")
                 : here("Off. Nothing is sent anywhere; summaries and Ask use Apple's model on this iPhone."))
        }
        .alert("Allow cloud services?", isPresented: $confirming) {
            Button("Cancel", role: .cancel) {}
            Button("Allow") { allowed = true }
        } message: {
            Text(cloudConfirmation)
        }
    }
}

/// "Summaries and Ask" in Settings: Apple's model or a cloud provider, its model with the cost of
/// an hour-long meeting, and the key.
struct SummaryModelSection: View {
    @AppStorage(cloudAllowedKey) private var allowed = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @AppStorage(autoSummaryKey) private var autoSummary = true
    @State private var keyText = ""
    @State private var hasKey = false
    @State private var keyProblem: String?
    @State private var modelChoice = ""
    @State private var otherModel = ""
    @State private var asking: CloudProvider?
    @State private var hasAgreed = false
    @Environment(\.openURL) private var openURL

    private var provider: CloudProvider? { CloudProvider(rawValue: engine) }

    /// The question that names the provider, before anything can go to it
    private func askIfNeeded() {
        if allowed, let provider, !agreed(to: provider) { asking = provider }
    }

    @FocusState private var typing: Bool

    var body: some View {
        Section {
            Picker("Model", selection: $engine) {
                Text(here("Apple, on this iPhone")).tag(appleEngine)
                if BuiltInStore.shared.state == .ready || engine == builtInEngine { Text(here("Built-in, on this iPhone")).tag(builtInEngine) }
                ForEach(CloudProvider.allCases) { Text($0.label).tag($0.rawValue) }
            }
            // On this row, which is always here: on the section, choosing a provider changes its rows and the question is lost
            .alert("Send meetings to \(asking?.company ?? "")?", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { provider in
                Button("Don't allow", role: .cancel) { engine = appleEngine }
                Button("Allow") { setAgreed(true, to: provider); refresh() }
            } message: { Text(providerConfirmation($0)) }
            if let provider {
                if !allowed {
                    Text(here("Turn on cloud services above to use \(provider.company). Until then Apple's model on this iPhone is used."))
                        .font(.footnote).foregroundStyle(Theme.warning)
                } else if !hasAgreed {
                    Button("Allow sending to \(provider.company)") { asking = provider }
                    Text(here("Until you allow it, Apple's model on this iPhone is used.")).font(.footnote).foregroundStyle(Theme.warning)
                } else {
                    Button("Stop sending to \(provider.company)", role: .destructive) { setAgreed(false, to: provider); engine = appleEngine }
                }
                modelPicker(provider)
                keyRow(provider)
            }
            Toggle("Summarize when a recording ends", isOn: $autoSummary).tint(Theme.accentStrong)
        } header: {
            Text("Summaries and Ask")
        } footer: {
            // A reason it cannot run is a warning, so it is never folded away
            Text(footer)
        }
        .onAppear(perform: refresh)
        .onChange(of: engine) { refresh(); askIfNeeded() }
        .onChange(of: allowed) { askIfNeeded() }
    }

    private var footer: String {
        if let reason = assistUnavailableReason() { return reason }
        if let provider = activeProvider() {
            return "Each summary, answer and name sends the transcript and your notes to \(provider.company)."
        }
        if localModel() is BuiltInModel { return here("Made by the built-in model on this iPhone; nothing is sent anywhere.") }
        return here("Made by Apple's model on this iPhone; nothing is sent anywhere.")
    }

    private func refresh() {
        keyProblem = nil
        keyText = ""
        guard let provider else { return }
        hasKey = SavedKeys.shared.has(provider)
        hasAgreed = agreed(to: provider)
        modelChoice = chosenModel(provider)
    }

    @ViewBuilder private func modelPicker(_ provider: CloudProvider) -> some View {
        let models = cloudPrices?.prices(provider)?.models ?? []
        let cheapest = cloudPrices?.cheapest(provider)?.id
        Picker("\(provider.company) model", selection: Binding(
            get: { modelChoice },
            set: { modelChoice = $0; UserDefaults.standard.set($0, forKey: cloudModelKey(provider)) }
        )) {
            ForEach(models, id: \.id) { m in
                Text(m.id == cheapest ? "\(m.id), cheapest" : m.id).tag(m.id)
            }
            if !modelChoice.isEmpty, !models.contains(where: { $0.id == modelChoice }) { Text(modelChoice).tag(modelChoice) }
        }
        .pickerStyle(.navigationLink)
        // Hundreds of models: any other by the name OpenRouter shows for it
        if provider == .openrouter {
            HStack {
                TextField("Another model, such as maker/model", text: $otherModel)
                    .autocorrectionDisabled().textInputAutocapitalization(.never).focused($typing)
                    .accessibilityLabel("Another OpenRouter model")
                Button("Use") {
                    typing = false
                    modelChoice = otherModel.trimmingCharacters(in: .whitespacesAndNewlines)
                    UserDefaults.standard.set(modelChoice, forKey: cloudModelKey(provider))
                    otherModel = ""
                }
                .buttonStyle(.borderless)
                .disabled(otherModel.range(of: #"^\s*[A-Za-z0-9._-]+/[A-Za-z0-9._:-]+\s*$"#, options: .regularExpression) == nil)
            }
        }
        if let prices = cloudPrices, let line = prices.costLine(provider, model: modelChoice) {
            Text(line).font(.footnote).foregroundStyle(Theme.ink)
                .accessibilityIdentifier("cloud-cost-line")
            if let note = prices.prices(provider)?.freeTierNote {
                Text(note).font(.footnote).foregroundStyle(Theme.inkMuted)
            }
        }
    }

    @ViewBuilder private func keyRow(_ provider: CloudProvider) -> some View {
        SecureField(hasKey ? "A key is saved. Type a new one to replace it" : "Paste your \(provider.company) API key", text: $keyText)
            // Not a password: no AutoFill offer to save it in iCloud Keychain (PIQ3)
            .textContentType(nil)
            .autocorrectionDisabled().textInputAutocapitalization(.never)
            .focused($typing)
            .accessibilityLabel("\(provider.company) API key")
            .disabled(!allowed)
        HStack {
            Button("Save key") {
                typing = false
                do {
                    try SavedKeys.shared.save(keyText, for: provider)
                    keyText = ""
                    hasKey = true
                    keyProblem = nil
                } catch {
                    keyProblem = error.localizedDescription
                }
            }
            .disabled(!allowed || keyText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .buttonStyle(.borderless)
            Spacer()
            if hasKey {
                Button("Remove key", role: .destructive) {
                    SavedKeys.shared.remove(provider)
                    hasKey = false
                }
                .buttonStyle(.borderless)
            } else {
                Button("Get a key") { openURL(provider.keyURL) }.buttonStyle(.borderless)
            }
        }
        if let keyProblem { Text(keyProblem).font(.footnote).foregroundStyle(Theme.warning) }
        Text(here("This key is for summaries and Ask only. Kept in this iPhone's Keychain only, never shown again. Billing is with \(provider.company), separate from any chat subscription."))
            .font(.footnote).foregroundStyle(Theme.inkMuted)
    }
}
