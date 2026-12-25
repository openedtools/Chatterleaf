// About in Settings: the version, what the app does with your data, help, and the licences of
// everything it is built with (App Review 1.5 and 5.1.1(i)).

import SwiftUI

let privacyPolicyURL = URL(string: "https://github.com/openedtools/Quire/blob/main/PRIVACY_POLICY.md")!
let supportURL = URL(string: "https://github.com/openedtools/Quire/issues")!

struct PrivacyView: View {
    private let points: [(String, String)] = [
        ("No account, no tracking", "Chatterleaf has no sign-in, no ads and no usage statistics. Its makers never receive your recordings, transcripts or notes."),
        ("Recording stays with you", "Sound is recorded and turned into text on this iPhone. Chatterleaf sends the audio nowhere, unless you turn on cloud services and choose Soniox to transcribe: then the sound goes to Soniox while you record, with your own key. Your own backups of this iPhone may include it."),
        ("Summaries", "Apple's model on this iPhone writes them, or the built-in model if you download it. If you turn on cloud services and allow a provider, the transcript, your notes and your questions go to that provider, with your own key. \u{201C}Copy for your AI\u{201D} only puts the meeting on the clipboard; what you paste it into is your choice."),
        ("Your folder", "If you choose a folder to sync, Chatterleaf writes meetings there as plain files. A folder in iCloud Drive is uploaded by Apple, under your Apple account."),
        ("The models", "Parakeet, the speaker model for Detect speakers and the built-in summary model are each downloaded once from Hugging Face, when you ask. Like any website, it sees your internet address. If you choose Apple's speech model instead, iOS fetches it from Apple when it is not here yet. Nothing about your meetings is sent."),
        ("Deleting", "Delete a meeting and its files go with it. Deleting the app removes what is only on this iPhone, and leaves your synced folder alone. Cloud keys stay in the Keychain until you tap Remove key."),
    ]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Text("Your privacy").font(.serifTitle(28)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                ForEach(points, id: \.0) { title, text in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(title).font(.headline).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                        Text(here(text)).foregroundStyle(Theme.ink)
                    }
                }
                Link("Read the full privacy policy", destination: privacyPolicyURL).tint(Theme.accentStrong)
            }
            .padding(20).frame(maxWidth: 640, alignment: .leading).frame(maxWidth: .infinity)
        }
        .background(Theme.paper)
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct LicencesView: View {
    private struct Item: Identifiable {
        let name: String
        let by: String
        let file: String?
        var id: String { name }
    }

    private let items = [
        Item(name: "Parakeet TDT 0.6B v3", by: "Speech model by NVIDIA, under the Creative Commons Attribution 4.0 licence (creativecommons.org/licenses/by/4.0). Converted to Core ML by FluidInference.", file: nil),
        Item(name: "Speaker model", by: "From Community-1 by pyannote, with voice prints by WeSpeaker, under the Creative Commons Attribution 4.0 licence (creativecommons.org/licenses/by/4.0). Changed: converted to Core ML by FluidInference.", file: nil),
        Item(name: "FluidAudio", by: "Runs the speech and speaker models. By FluidInference, Apache License 2.0.", file: "Apache-2.0"),
        Item(name: "fastcluster", by: "Part of FluidAudio. By Daniel Müllner and Google Inc., BSD licence.", file: "fastcluster"),
        Item(name: "NeMo text processing", by: "Part of FluidAudio. Apache License 2.0, with the works it lists.", file: "NemoTextProcessing"),
        Item(name: "llama.cpp", by: "Runs the built-in summary model. By the ggml authors, MIT licence.", file: "llama-cpp"),
        Item(name: "Qwen 3.5 2B", by: "The built-in summary model, if you download it. By the Qwen team at Alibaba Cloud, Apache License 2.0. Made smaller by Unsloth.", file: "Apache-2.0"),
        Item(name: "Source Sans 3", by: "Typeface by Adobe, SIL Open Font License 1.1.", file: "OFL-Source-Sans-3"),
        Item(name: "Source Serif 4", by: "Typeface by Adobe, SIL Open Font License 1.1.", file: "OFL-Source-Serif-4"),
    ]

    var body: some View {
        List(items) { item in
            if let file = item.file {
                NavigationLink { LicenceText(name: item.name, file: file) } label: { row(item) }
            } else {
                row(item)
            }
        }
        .navigationTitle("Licences").navigationBarTitleDisplayMode(.inline)
    }

    private func row(_ item: Item) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(item.name).foregroundStyle(Theme.ink)
            Text(item.by).font(.footnote).foregroundStyle(Theme.inkMuted)
        }
    }
}

func licenceText(_ file: String) -> String? {
    Bundle.main.url(forResource: file, withExtension: "txt").flatMap { try? String(contentsOf: $0, encoding: .utf8) }
}

private struct LicenceText: View {
    let name: String
    let file: String
    var body: some View {
        ScrollView {
            Text(licenceText(file) ?? "").font(.footnote).foregroundStyle(Theme.ink).textSelection(.enabled)
                .padding(20).frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Theme.paper)
        .navigationTitle(name).navigationBarTitleDisplayMode(.inline)
    }
}
