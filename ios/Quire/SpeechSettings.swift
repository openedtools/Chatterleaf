// Choosing what turns speech into text, always with the name of what is in use: Parakeet or
// Apple's model on this device, or Soniox with the person's own key. In Settings, and in
// Recording options before the first recording.

import RecordingKit
import SwiftUI

struct SpeechChoices: View {
    @Environment(ModelStore.self) private var models
    @AppStorage(cloudAllowedKey) private var allowed = false
    @AppStorage(transcriptionEngineKey) private var engine = ""
    @AppStorage(sonioxAgreedKey) private var agreed = false
    @State private var asking = false
    @State private var askDownload = false
    @State private var askCellular = false

    private var recording: Bool { Recorder.current.map { ![.done, .idle].contains($0.phase) } ?? false }
    private var soniox: Bool { engine == sonioxEngine }
    private var hasKey: Bool { SavedKeys.shared.soniox }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("In use: \(inUse)", systemImage: "checkmark.seal").font(.subheadline.weight(.medium)).foregroundStyle(Theme.sage)
                .accessibilityIdentifier("speech-in-use")
            if recording { Text("You can change this when the recording ends.").font(.footnote).foregroundStyle(Theme.warning) }
            else if models.files > 0 { Text("You can change this when the audio being transcribed now is done.").font(.footnote).foregroundStyle(Theme.warning) }
            else if let waiting { Text(waiting).font(.footnote).foregroundStyle(Theme.warning).accessibilityIdentifier("speech-waiting") }
            Group {
                ChoiceCard(on: !soniox && models.speech == .parakeet, title: "Parakeet v3",
                           line: here("By NVIDIA, on this iPhone. English and 24 other European languages, found by itself. \(models.sizeText).")) {
                    engine = ""
                    models.speech = .parakeet
                } detail: { parakeet }
                ChoiceCard(on: !soniox && models.speech == .apple, title: "Apple",
                           line: appleLine, available: models.appleExists || !models.languages.isEmpty) {
                    engine = ""
                    models.speech = .apple
                } detail: { apple }
                ChoiceCard(on: soniox, title: "Soniox, sends audio",
                           line: "A service on the internet, with your own key, about $0.12 an hour. Many languages, and it tells speakers apart.") {
                    engine = sonioxEngine
                    if !(allowed && agreed) { asking = true }
                } detail: { sonioxDetail }
            }
            .disabled(recording || models.files > 0)
        }
        .task { await models.checkApple() }
        .alert("Send audio to Soniox?", isPresented: $asking) {
            Button("Don't allow", role: .cancel) { if !(allowed && agreed) { engine = "" } }
            Button("Allow") {
                turnCloudOn()
                (engine, agreed) = (sonioxEngine, true)
            }
        } message: { Text(sonioxConfirmation + (allowed ? "" : " This also turns on cloud services under Privacy.")) }
        .alert("Download the speech model?", isPresented: $askDownload) {
            Button("Cancel", role: .cancel) {}
            Button("Download") {
                Task { if await ModelStore.onExpensiveNetwork() { askCellular = true } else { fetch() } }
            }
        } message: {
            Text(models.speech == .apple ? "iOS fetches it from Apple and keeps it for every app. Nothing about your meetings is sent."
                 : "\(models.sizeText) from Hugging Face, checked file by file before use. Nothing else is sent.")
        }
        .alert("You are on mobile data", isPresented: $askCellular) {
            Button("Wait for Wi-Fi", role: .cancel) {}
            Button("Download anyway") { fetch() }
        } message: { Text("Downloading the model may use your data plan.") }
    }

    private func fetch() { if models.speech == .apple { models.installApple() } else { models.download() } }

    private var inUse: String {
        if soniox, allowed, agreed, hasKey { return "Soniox, over the internet" }
        if let now = models.inUse { return speechHere(now.speech.name) }
        return models.chosenState == .checking ? "checking what is here" : "nothing yet, \(models.speech.name) is not downloaded"
    }

    /// The model that works in the meantime, on this device
    private var standIn: String { (models.inUse?.speech ?? models.speech).name }

    /// The chosen model is not here yet, so another one goes on working
    private var waiting: String? {
        guard !soniox, models.inUse != nil, models.chosenState != .ready, models.chosenState != .checking else { return nil }
        return "\(models.speech.name)" + (models.speech == .apple && models.inUse?.speech == .apple ? " in the new language" : "") + " takes over once it is downloaded."
    }

    private var appleLine: String {
        !models.appleChecked ? "Apple's own model. Checking whether it is here." : models.languages.isEmpty ? here("Not available on this iPhone.")
            : here("Apple's own model, on this iPhone. \(models.languages.count) languages and regions, one at a time. Kept by iOS, so it takes little or no room here.")
    }

    @ViewBuilder private var parakeet: some View { status(models.parakeet, ready: "Downloaded and checked", missing: "Download (\(models.sizeText))") }

    @ViewBuilder private var apple: some View {
        @Bindable var models = models
        HStack {
            Text("Language").font(.subheadline).foregroundStyle(Theme.ink)
            Picker("Language of your meetings", selection: $models.language) {
                ForEach(models.languages, id: \.id) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.menu).tint(Theme.ink).settingBox()
        }
        status(models.apple, ready: "Ready", missing: "Get this language from Apple")
    }

    @ViewBuilder private func status(_ state: ModelStore.State, ready: String, missing: String) -> some View {
        switch state {
        case .checking: Text(here("Checking this iPhone")).font(.footnote).foregroundStyle(Theme.inkMuted)
        case .ready: Label(ready, systemImage: "checkmark").font(.footnote).foregroundStyle(Theme.sage)
        case let .downloading(done):
            ProgressView(value: done) { Text("Downloading, \(Int(done * 100))%. Keep Chatterleaf open.").font(.footnote) }.tint(Theme.accentStrong)
            if models.speech == .parakeet { Button("Cancel download") { models.cancelDownload() }.settingLink() }
        case let .failed(message):
            Text(message).font(.footnote).foregroundStyle(Theme.warning)
            Button("Try again") { askDownload = true }.settingLink()
        case .missing: Button(missing) { askDownload = true }.settingLink()
        }
    }

    @ViewBuilder private var sonioxDetail: some View {
        if !(allowed && agreed) {
            Text(here("Until you allow it, \(standIn) on this iPhone transcribes.")).font(.footnote).foregroundStyle(Theme.warning)
            Button("Allow sending audio to Soniox") { asking = true }.settingLink()
            if hasKey { RemoveKey { SavedKeys.shared.removeSoniox() } }
        } else {
            if !hasKey { Text(here("Add your Soniox key. Until then \(standIn) on this iPhone transcribes.")).font(.footnote).foregroundStyle(Theme.warning) }
            KeyField(company: "Soniox", hasKey: hasKey, getKey: URL(string: "https://console.soniox.com")!) {
                try SavedKeys.shared.saveSoniox($0)
            } remove: { SavedKeys.shared.removeSoniox() }
            Text(here("If the connection stops, this iPhone carries on. Recordings you import are transcribed on this iPhone.")).font(.footnote).foregroundStyle(Theme.inkMuted)
            Button("Stop sending audio to Soniox", role: .destructive) { (agreed, engine) = (false, "") }.settingLink(danger: true)
        }
        Link("Soniox's privacy policy", destination: URL(string: "https://soniox.com/policies/privacy-policy")!).font(.footnote).tint(Theme.accentStrong)
    }
}

/// A page with only that choice, from Recording options
struct SpeechModelPage: View {
    var body: some View {
        ScrollView { SpeechChoices().padding(20).frame(maxWidth: 700).frame(maxWidth: .infinity) }
            .background(Theme.paper).navigationTitle("Speech model").navigationBarTitleDisplayMode(.inline)
    }
}

/// "Remove key", asking first when the key is on the person's other devices too
struct RemoveKeyButton: View {
    let remove: () -> Void
    @State private var asking = false
    var body: some View {
        Button("Remove key", role: .destructive) { if ICloudSwitch.shared.isOn { asking = true } else { remove() } }.settingLink(danger: true)
            .alert("Remove this key from all your devices that sync?", isPresented: $asking) {
                Button("Cancel", role: .cancel) {}
                Button("Remove everywhere", role: .destructive, action: remove)
            } message: { Text("It is in iCloud Keychain, so your other devices with Sync with iCloud on lose it too.") }
    }
}

/// A key saved earlier can go also while nothing may be sent
struct RemoveKey: View {
    let remove: () -> Void
    var body: some View {
        HStack {
            Text(ICloudSwitch.shared.isOn ? "Your key is still saved in iCloud Keychain." : here("Your key is still saved on this iPhone.")).font(.footnote).foregroundStyle(Theme.inkMuted)
            RemoveKeyButton(remove: remove)
        }
    }
}

/// An API key: pasted once, kept in the Keychain, never shown again
struct KeyField: View {
    let company: String
    let hasKey: Bool
    let getKey: URL
    let save: (String) throws -> Void
    let remove: () -> Void
    @State private var text = ""
    @State private var problem: String?
    @FocusState private var typing: Bool
    @Environment(\.openURL) private var openURL

    private var empty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        // Not a password: no AutoFill offer to save it as one
        SecureField(hasKey ? "A key is saved. Type a new one to replace it" : "Paste your \(company) API key", text: $text)
            .textContentType(nil).autocorrectionDisabled().textInputAutocapitalization(.never)
            .focused($typing).accessibilityLabel("\(company) API key").settingBox()
        FlowRow(spacing: 20) {
            Button("Save key") {
                typing = false
                do { try save(text); (text, problem) = ("", nil) } catch { problem = error.localizedDescription }
            }
            .disabled(empty).settingLink()
            if hasKey { RemoveKeyButton(remove: remove) }
            else { Button("Get a key") { openURL(getKey) }.settingLink() }
        }
        if let problem { Text(problem).font(.footnote).foregroundStyle(Theme.warning) }
        Text((ICloudSwitch.shared.isOn ? "Kept in iCloud Keychain, for your devices with Sync with iCloud on, and never shown again." : here("Kept in this iPhone's Keychain only, never shown again."))
            + " Billing is with \(company), separate from any chat subscription.")
            .font(.footnote).foregroundStyle(Theme.inkMuted)
    }
}
