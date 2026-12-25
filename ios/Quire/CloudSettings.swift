// Cloud summaries and Ask in the app (plan IQ, F-IOS-AI-4, F-IOS-PRIV-4 and 5): the cloud switch,
// off by default; the provider and model chosen in Settings; keys in the Keychain; and the one place that decides which model a summary, answer or name uses. With the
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

/// Turns cloud services on with nothing chosen and nothing agreed to: a company allowed some time
/// ago, before they were turned off, is asked for again by name and never comes back by itself.
func turnCloudOn() {
    guard !cloudAllowed() else { return }
    let defaults = UserDefaults.standard
    for provider in CloudProvider.allCases { setAgreed(false, to: provider) }
    defaults.set(false, forKey: sonioxAgreedKey)
    if chosenProvider() != nil { defaults.set(appleEngine, forKey: summaryEngineKey) }
    if defaults.string(forKey: transcriptionEngineKey) == sonioxEngine { defaults.set("", forKey: transcriptionEngineKey) }
    defaults.set(true, forKey: cloudAllowedKey)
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
    private(set) var providers: Set<CloudProvider> = []
    private(set) var soniox = false

    private init() { refresh() }

    /// Looks again: a key may have come from another device, or gone from one
    func refresh() {
        let now = Set(CloudProvider.allCases.filter { Keychain.read($0) != nil })
        if now != providers { providers = now }
        let speech = Keychain.read(account: sonioxAccount) != nil
        if speech != soniox { soniox = speech }
    }

    func saveSoniox(_ key: String) throws {
        try Keychain.save(key, account: sonioxAccount)
        refresh()
    }

    func removeSoniox() {
        Keychain.remove(account: sonioxAccount)
        // Asked for again by name: a key arriving from another device must not start sending
        UserDefaults.standard.set(false, forKey: sonioxAgreedKey)
        refresh()
    }

    func has(_ provider: CloudProvider) -> Bool { providers.contains(provider) }

    func save(_ key: String, for provider: CloudProvider) throws {
        try Keychain.save(key, for: provider)
        providers.insert(provider)
    }

    func remove(_ provider: CloudProvider) {
        Keychain.remove(provider)
        setAgreed(false, to: provider)
        providers.remove(provider)
    }
}

/// The model for summaries, Ask, names and prompts now.
func currentModel() -> any TextModel {
    guard let provider = activeProvider(), let key = Keychain.read(provider) else { return AppleModel() }
    return CloudModel(provider: provider, model: chosenModel(provider), key: key, send: cloudSend)
}

/// Why summaries and Ask cannot run now, in plain words, or nil when they can.
@MainActor func assistUnavailableReason() -> String? {
    guard let provider = activeProvider() else { return AppleModel.unavailableReason }
    if !SavedKeys.shared.has(provider) { return "Add your \(provider.company) key in Settings, Summaries." }
    if chosenModel(provider).isEmpty { return "Choose a \(provider.company) model in Settings, Summaries." }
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
        : sent.contains("Write in German,")
        ? "# Teich\\n\\n## Summary\\nDer Ausschuss kauft zwei Teichbaenke."
        : "# Pond benches\\n\\n## Summary\\nThe committee agreed to buy two benches.\\n\\n## Action Items\\n- Sam orders the benches by Friday."
    let body = request.url?.host == CloudProvider.claude.endpoint.host
        ? #"{"content":[{"type":"text","text":"\#(text)"}],"stop_reason":"end_turn"}"#
        : #"{"choices":[{"message":{"role":"assistant","content":"\#(text)"},"finish_reason":"stop"}]}"#
    return (Data(body.utf8), 200)
}
#endif

// ===== Keys =====

/// API keys in the Keychain: on this device only, or, with Sync with iCloud on, in iCloud Keychain,
/// which Apple cannot read. Never in the vault or the settings file (F-IOS-PRIV-5).
enum Keychain {
    private static let service = "com.openedtools.notes.cloud-keys"
    static let accounts = CloudProvider.allCases.map(\.rawValue) + [sonioxAccount]

    private static func query(_ account: String, synced: Bool) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: account,
         kSecAttrSynchronizable as String: synced]
    }

    /// Replaces a key in place: the old one goes only when the new one is there
    static func write(_ key: String, account: String, synced: Bool) throws {
        let data = Data(key.utf8)
        var status = SecItemUpdate(query(account, synced: synced) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var add = query(account, synced: synced)
            add[kSecValueData as String] = data
            add[kSecAttrAccessible as String] = synced ? kSecAttrAccessibleAfterFirstUnlock : kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(add as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    static func read(account: String, synced: Bool) -> String? {
        value(account: account, synced: synced).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Empty for a synced key that was removed: the other devices see that it is gone, which is not
    /// the same as iCloud Keychain being off
    private static func value(account: String, synced: Bool) -> String? {
        var find = query(account, synced: synced)
        find[kSecReturnData as String] = true
        find[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(find as CFDictionary, &item) == errSecSuccess, let data = item as? Data,
              let key = String(data: data, encoding: .utf8) else { return nil }
        return key
    }

    static func save(_ key: String, account: String) throws {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        try write(trimmed, account: account, synced: ICloud.isOn)
    }

    static func read(account: String) -> String? { read(account: account, synced: ICloud.isOn) }

    /// While keys sync, removing one removes it from every device: the person is asked first
    static func remove(account: String) {
        SecItemDelete(query(account, synced: false) as CFDictionary)
        if ICloud.isOn, (try? write("", account: account, synced: true)) == nil { SecItemDelete(query(account, synced: true) as CFDictionary) }
    }

    #if DEBUG
    /// Tests start and end with no keys at all
    static func wipe() {
        for account in accounts { for synced in [true, false] { SecItemDelete(query(account, synced: synced) as CFDictionary) } }
    }
    #endif

    /// Puts this device's keys in iCloud Keychain. One that is already there, from another device,
    /// is used instead. This device's own copies stay until syncing stops, and are not read.
    /// All or none: when one cannot be written, those written before it are taken back.
    static func startSyncing() throws {
        var written: [(account: String, before: String?)] = []
        do {
            for account in accounts where read(account: account, synced: true) == nil {
                guard let key = read(account: account, synced: false) else { continue }
                let before = value(account: account, synced: true)
                try write(key, account: account, synced: true)
                written.append((account, before))
            }
        } catch {
            for (account, before) in written {
                if let before { try? write(before, account: account, synced: true) } else { SecItemDelete(query(account, synced: true) as CFDictionary) }
            }
            throw error
        }
    }

    /// Keeps the synced keys on this device. Those in iCloud Keychain stay for the other devices:
    /// deleting one here would delete it everywhere. One removed on another device goes here too.
    static func stopSyncing() throws {
        for account in accounts {
            guard let key = value(account: account, synced: true) else { continue }
            if key.isEmpty { SecItemDelete(query(account, synced: false) as CFDictionary) } else { try write(key, account: account, synced: false) }
        }
    }

    static func save(_ key: String, for provider: CloudProvider) throws { try save(key, account: provider.rawValue) }
    static func read(_ provider: CloudProvider) -> String? { read(account: provider.rawValue) }
    static func remove(_ provider: CloudProvider) { remove(account: provider.rawValue) }
}

struct KeychainError: LocalizedError {
    let status: OSStatus
    var errorDescription: String? { "The key could not be saved in the Keychain (\(status))." }
}
