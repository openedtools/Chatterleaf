// Who writes summaries and names and answers Ask: Apple's or Chatterleaf's own model on this device, or one of the
// services with the person's own key. Choosing one asks once, by name, before anything can go there.

import RecordingKit
import SwiftUI

struct SummaryChoices: View {
    @AppStorage(cloudAllowedKey) private var allowed = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @State private var asking: CloudProvider?
    /// Read again after each answer: whether a provider was agreed to is not observed
    @State private var agreedNow: Set<CloudProvider> = Set(CloudProvider.allCases.filter { agreed(to: $0) })
    @State private var modelChoice = ""
    @State private var otherModel = ""
    @FocusState private var typing: Bool

    private static let order: [CloudProvider] = [.claude, .openai, .gemini, .groq, .openrouter]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(standing.replacingOccurrences(of: " in Settings, Summaries.", with: " below.")).font(.subheadline.weight(.medium)).foregroundStyle(assistUnavailableReason() == nil ? Theme.sage : Theme.warning)
                .fixedSize(horizontal: false, vertical: true)
            ChoiceCard(on: engine == appleEngine, title: here("Apple, on this iPhone"),
                       line: AppleModel.unavailableReason ?? here("Apple Intelligence. Free, and nothing is sent anywhere.")) { engine = appleEngine } detail: { EmptyView() }
            BuiltInChoice(engine: $engine)
            ForEach(Self.order) { provider in
                ChoiceCard(on: engine == provider.rawValue, title: provider.label, line: line(provider)) {
                    engine = provider.rawValue
                    if !(allowed && agreedNow.contains(provider)) { asking = provider }
                } detail: { detail(provider) }
            }
            Text("No key? Every meeting's Summary has \u{201C}Copy for your AI\u{201D}: paste the meeting into any AI chat, then paste its answer back.")
                .font(.footnote).foregroundStyle(Theme.inkMuted).padding(.top, 4)
        }
        .onChange(of: engine, initial: true) { modelChoice = CloudProvider(rawValue: engine).map(chosenModel) ?? "" }
        .alert("Send meetings to \(asking?.company ?? "")?", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { provider in
            Button("Don't allow", role: .cancel) { if activeProvider() != provider { engine = appleEngine } }
            Button("Allow") {
                turnCloudOn()
                engine = provider.rawValue
                setAgreed(true, to: provider)
                agreedNow = Set(CloudProvider.allCases.filter { agreed(to: $0) })
            }
        } message: { Text(providerConfirmation($0) + (allowed ? "" : " This also turns on cloud services under Privacy.")) }
    }

    private func line(_ provider: CloudProvider) -> String {
        switch provider {
        case .openrouter: "Hundreds of models from many companies, with one key of yours."
        default: "With your own \(provider.company) key."
        }
    }

    private var standing: String {
        // Observed, so the line follows a switch turned here or under Privacy
        _ = (allowed, engine, agreedNow, modelChoice)
        if let reason = assistUnavailableReason() { return reason }
        if let provider = activeProvider() { return "Each summary, answer and name sends the transcript and your notes to \(provider.company)." }
        if localModel() is BuiltInModel { return here("Made by the built-in model on this iPhone; nothing is sent anywhere.") }
        return here("Made by Apple's model on this iPhone; nothing is sent anywhere.")
    }

    @ViewBuilder private func detail(_ provider: CloudProvider) -> some View {
        if !(allowed && agreedNow.contains(provider)) {
            Text(here("Until you allow it, nothing is sent to \(provider.company).")).font(.footnote).foregroundStyle(Theme.warning)
            Button("Allow sending to \(provider.company)") { asking = provider }.settingLink()
            if SavedKeys.shared.has(provider) { RemoveKey { SavedKeys.shared.remove(provider) } }
        } else {
            KeyField(company: provider.company, hasKey: SavedKeys.shared.has(provider), getKey: provider.keyURL) {
                try SavedKeys.shared.save($0, for: provider)
            } remove: { SavedKeys.shared.remove(provider) }
            models(provider)
            Button("Stop sending to \(provider.company)", role: .destructive) {
                setAgreed(false, to: provider)
                agreedNow.remove(provider)
                engine = appleEngine
            }
            .settingLink(danger: true)
        }
    }

    private func use(_ model: String, _ provider: CloudProvider) {
        modelChoice = model
        UserDefaults.standard.set(model, forKey: cloudModelKey(provider))
    }

    @ViewBuilder private func models(_ provider: CloudProvider) -> some View {
        let known = cloudPrices?.prices(provider)?.models ?? []
        let cheapest = cloudPrices?.cheapest(provider)?.id
        FlowRow(spacing: 10) {
            Text("Model").font(.subheadline).foregroundStyle(Theme.ink).frame(minHeight: 44)
            Picker("\(provider.company) model", selection: Binding(get: { modelChoice }, set: { use($0, provider) })) {
                ForEach(known, id: \.id) { Text($0.id == cheapest ? "\($0.id), cheapest" : $0.id).tag($0.id) }
                if !modelChoice.isEmpty, !known.contains(where: { $0.id == modelChoice }) { Text(modelChoice).tag(modelChoice) }
            }
            .pickerStyle(.menu).tint(Theme.ink).settingBox()
        }
        // Hundreds of models: any other by the name OpenRouter shows for it
        if provider == .openrouter {
            HStack {
                TextField("Another model, such as maker/model", text: $otherModel)
                    .autocorrectionDisabled().textInputAutocapitalization(.never).focused($typing)
                    .accessibilityLabel("Another OpenRouter model").settingBox()
                Button("Use") {
                    typing = false
                    use(otherModel.trimmingCharacters(in: .whitespacesAndNewlines), provider)
                    otherModel = ""
                }
                .settingLink()
                .disabled(otherModel.range(of: #"^\s*[A-Za-z0-9._-]+/[A-Za-z0-9._:-]+\s*$"#, options: .regularExpression) == nil)
            }
        }
        if let prices = cloudPrices, let line = prices.costLine(provider, model: modelChoice) {
            Text(line).font(.footnote).foregroundStyle(Theme.ink).accessibilityIdentifier("cloud-cost-line")
            if let note = prices.prices(provider)?.freeTierNote { Text(note).font(.footnote).foregroundStyle(Theme.inkMuted) }
        }
    }
}
