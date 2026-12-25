// Settings, laid out as on the desktop: the sections on the left, the open one on a torn sheet of
// paper on the right, a search over all of them. On an iPhone, and in a narrow window, the sections
// come first and each opens as its own page.

import RecordingKit
import SwiftUI
import VaultKit

let appearanceKey = "appearance"

func chosenAppearance(_ saved: String) -> ColorScheme? { saved == "light" ? .light : saved == "dark" ? .dark : nil }

struct SettingsView: View {
    @State private var request = SettingsRequest.shared
    @State private var path = NavigationPath()
    @State private var wide: Bool?
    @State private var query = ""
    @FocusState private var searching: Bool
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let wide { if wide { columns } else { list } } else { Color.clear }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .navigationDestination(for: SettingsPart.self) { part in
                SettingsPartPage(part: part, padding: 20).paperPage(strip: false)
                    .navigationTitle(part.title).navigationBarTitleDisplayMode(.inline)
            }
        }
        .onGeometryChange(for: Bool.self) { $0.size.width >= 680 && !textSize.isAccessibilitySize } action: { now in
            guard now != wide else { return }
            // The open section stays open when the window changes shape
            if now, !path.isEmpty { path = NavigationPath() }
            wide = now
        }
        .onChange(of: request.asked, initial: true) { old, now in
            guard now > 0, old != now || request.row != nil else { return }
            searching = false
            query = ""
            path = NavigationPath()
            if wide != true { path.append(request.part) }
        }
        .environment(\.openURL, OpenURLAction { url in
            guard url.scheme == "chatterleaf-setting", let id = url.host(), let info = allSettings.first(where: { $0.id == id }) else { return .systemAction }
            request.open(info.part, row: info.id)
            return .handled
        })
    }

    // ===== Wide =====

    private var columns: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack(spacing: 24) {
                Text("Settings").font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                Spacer()
                search.frame(maxWidth: 300)
            }
            HStack(alignment: .top, spacing: 26) {
                ScrollView {
                    VStack(spacing: 2) { ForEach(SettingsPart.allCases) { tab($0) } }
                }
                .scrollBounceBehavior(.basedOnSize).frame(width: 208)
                if query.isEmpty {
                    SettingsPartPage(part: request.part, padding: 32).id(request.part).environment(\.settingsWide, true)
                } else {
                    ScrollView { SettingsSheet { found.padding(.horizontal, 32).padding(.vertical, 24) }.padding(.vertical, 10).padding(.trailing, 14) }
                }
            }
        }
        .padding(.leading, 28).padding(.trailing, 14).padding(.top, 20)
        .frame(maxWidth: 1080).frame(maxWidth: .infinity)
        .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
        .background(Theme.paper.ignoresSafeArea())
        .toolbarVisibility(.hidden, for: .navigationBar)
        .navigationTitle("Settings")
    }

    private func tab(_ part: SettingsPart) -> some View {
        let on = query.isEmpty && part == request.part
        return Button {
            searching = false
            query = ""
            request.row = nil
            request.part = part
        } label: {
            HStack(spacing: 12) {
                Image(systemName: part.symbol).font(.callout).foregroundStyle(on ? Theme.accentStrong : Theme.inkMuted).frame(width: 22).accessibilityHidden(true)
                Text(part.title).font(.serif(.body)).lineLimit(1).minimumScaleFactor(0.7).foregroundStyle(on ? Theme.accentStrong : Theme.ink)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12).frame(minHeight: 44)
            .background(on ? Theme.accentTint : .clear, in: .rect(cornerRadius: 7)).contentShape(.rect)
        }
        .buttonStyle(.plain).accessibilityLabel(part.title).accessibilityAddTraits(on ? .isSelected : [])
    }

    private var search: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
            TextField("Search settings", text: $query).autocorrectionDisabled().textInputAutocapitalization(.never).foregroundStyle(Theme.ink).focused($searching).accessibilityLabel("Search settings")
            if !query.isEmpty {
                Button("Clear the search", systemImage: "xmark.circle.fill") { query = "" }.labelStyle(.iconOnly).foregroundStyle(Theme.inkMuted).buttonStyle(.plain)
            }
        }
        .settingBox()
    }

    // ===== Narrow =====

    private var list: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                search
                SettingsSheet {
                    Group {
                        if query.isEmpty {
                            ForEach(SettingsPart.allCases) { part in
                                Button { request.row = nil; request.part = part; path.append(part) } label: {
                                    lineOf(part.symbol, part.title, here(part.lede))
                                }
                                .buttonStyle(.plain).accessibilityElement(children: .ignore)
                                .accessibilityLabel(part.title).accessibilityHint(here(part.lede)).accessibilityAddTraits(.isButton)
                                .accessibilityAction { request.row = nil; request.part = part; path.append(part) }
                                .overlay(alignment: .top) { if part != .recording { Theme.line.frame(height: 1) } }
                            }
                        } else { found }
                    }
                    .padding(.horizontal, 20)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 14).frame(maxWidth: 700).frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.immediately)
        .paperPage().paperTitle("Settings")
    }

    private func lineOf(_ symbol: String, _ title: String, _ line: String) -> some View {
        HStack(spacing: 14) {
            Image(systemName: symbol).font(.title3).foregroundStyle(Theme.accentStrong).frame(width: 28).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.serif(.title3)).foregroundStyle(Theme.ink)
                Text(line).font(.subheadline).foregroundStyle(Theme.inkMuted).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.lineStrong).accessibilityHidden(true)
        }
        .padding(.vertical, 14).contentShape(.rect)
    }

    // ===== Search =====

    @ViewBuilder private var found: some View {
        let matches = searchSettings(query)
        if matches.isEmpty {
            Text("No setting matches \u{201C}\(query)\u{201D}.").foregroundStyle(Theme.inkMuted).padding(.vertical, 18)
        }
        ForEach(matches) { info in
            Button { request.open(info.part, row: info.id) } label: {
                lineOf(info.part.symbol, here(info.label), "\(info.part.title). \(here(info.hint))")
            }
            .buttonStyle(.plain)
            .overlay(alignment: .top) { if info != matches.first { Theme.line.frame(height: 1) } }
        }
    }
}

/// One section on its sheet
struct SettingsPartPage: View {
    let part: SettingsPart
    let padding: CGFloat
    @State private var request = SettingsRequest.shared

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                SettingsSheet {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(part.title).font(.serif(.title)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                        Text(here(part.lede)).font(.subheadline).foregroundStyle(Theme.inkMuted).padding(.top, 4).padding(.bottom, 16)
                        rows
                    }
                    .padding(.horizontal, padding).padding(.top, 24).padding(.bottom, 20)
                }
                .padding(.top, 10).padding(.bottom, 40).padding(.horizontal, 14).frame(maxWidth: 820).frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.immediately)
            .task(id: request.asked) {
                guard let row = request.row else { return }
                try? await Task.sleep(for: .milliseconds(250))
                withAnimation { proxy.scrollTo(row, anchor: .center) }
                try? await Task.sleep(for: .seconds(2))
                withAnimation(.easeOut(duration: 0.4)) { if request.row == row { request.row = nil } }
            }
        }
    }

    @ViewBuilder private var rows: some View {
        switch part {
        case .recording: RecordingSettings()
        case .transcription: TranscriptionSettings()
        case .summaries: SummarySettings()
        case .library: LibrarySettings()
        case .privacy: PrivacySettings()
        case .general: GeneralSettings()
        case .about: AboutSettings()
        }
    }
}

private struct RecordingSettings: View {
    @AppStorage("transcriptOnly") private var transcriptOnly = false
    var body: some View {
        SettingRow("microphone", more: "AirPods and other headsets record at full quality where they can. Record my thoughts uses them whenever they are connected.") {
            MicrophoneChoice(boxed: true)
        }
        SettingRow("voice-isolation", hint: "Apple's setting that lifts voices out of a noisy room. Worth turning on for most meetings.",
                   more: "Apple lets only you turn this on, not an app. It opens Apple's panel, with the microphone on only while the panel is open and nothing kept; iOS then remembers the choice for Chatterleaf. Choose it here and not in Apple's microphone menu, where it does not always stay.", small: true) { VoiceIsolation() }
        SettingRow("transcript-only", more: "Whether you need people's consent depends on where you and they are, and it does not change with this setting.", small: true) {
            SettingSwitch(id: "transcript-only", on: $transcriptOnly)
        }
        SettingRow("report", small: true) { NavigationLink("Open the recording report") { RecordingReportView() }.settingLink() }
    }
}

private struct TranscriptionSettings: View {
    @AppStorage(showUnsureKey) private var showUnsure = true
    @AppStorage(detectOnSaveKey) private var detectOnSave = false
    @Environment(SpeakerFinder.self) private var speakers
    var body: some View {
        SettingRow("speech-model", hint: "What turns speech into text. The ones on this iPhone send your recordings nowhere.") { EmptyView() } below: { SpeechChoices() }
        SettingRow("confidence-dots", more: "The mark is the model's own estimate: outlined when it was a little unsure of a line, filled when it was very unsure. Apple's model does not say. A line with no mark can still be wrong, so check names and numbers.", small: true) {
            SettingSwitch(id: "confidence-dots", on: $showUnsure)
        }
        SettingRow("speaker-model", more: "Detect speakers is on every meeting whose audio is still here. It compares the voices in the recording, on this iPhone. It does not remember a voice from one meeting to the next, so you name the speakers in each.") { SpeakerModelStatus() }
        SettingRow("detect-on-save", hint: speakers.model == .ready ? nil : "Needs the speaker model above, and a recording that keeps its audio.", small: true) {
            SettingSwitch(id: "detect-on-save", on: $detectOnSave).disabled(speakers.model != .ready)
        }
    }
}

private struct SummarySettings: View {
    @AppStorage(autoSummaryKey) private var autoSummary = true
    @AppStorage(autoNameKey) private var autoName = true
    @AppStorage(titleFormatKey) private var nameFormat = defaultTitleFormat
    @AppStorage(summaryLanguageKey) private var language = ""
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @AppStorage(cloudAllowedKey) private var cloudAllowed = false

    /// Apple's model writes fewer languages than are listed here
    private var tooFew: String? {
        _ = (engine, cloudAllowed)
        return summaryLanguageProblem(language, elsewhere: "above")
    }

    var body: some View {
        SettingRow("summary-model") { EmptyView() } below: { SummaryChoices() }
        SettingRow("auto-summary", small: true) { SettingSwitch(id: "auto-summary", on: $autoSummary) }
        SettingRow("summary-language") {
            Picker("Language of summaries", selection: $language) {
                Text("Auto: as the meeting").tag("")
                ForEach(summaryLanguages, id: \.code) { Text($0.name).tag($0.code) }
            }
            .pickerStyle(.menu).tint(Theme.ink).settingBox()
        } below: {
            if let tooFew { Text(tooFew).font(.footnote).foregroundStyle(Theme.warning) }
        }
        SettingRow("auto-name", small: true) { SettingSwitch(id: "auto-name", on: $autoName) }
        SettingRow("name-format", hint: "Example: " + formatTitle(nameFormat, TitleFields(
            start: Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: Date()), topic: "Budget review", folder: "Garden Club")),
            more: "{date} is the day (2026-11-03), {short date} a shorter one (11.03.26), {time} the start time (14.05), {topic} what the meeting was about and {folder} its folder. A name you typed is never replaced.") {
            TextField("Name format", text: $nameFormat).autocorrectionDisabled().textInputAutocapitalization(.never).accessibilityLabel("Name format").settingBox()
        }
    }
}

private struct PrivacySettings: View {
    @AppStorage(cloudAllowedKey) private var allowed = false
    @AppStorage("audioRetention") private var retention = Retention.standard.rawValue
    @AppStorage(transcriptionEngineKey) private var engine = ""
    @AppStorage(summaryEngineKey) private var summaryEngine = appleEngine
    @AppStorage(reminderKey) private var reminder = true
    @State private var confirming = false

    /// The sentence, each part of it leading to its setting
    private var sentence: AttributedString {
        _ = (engine, summaryEngine)
        let provider = activeProvider().flatMap { SavedKeys.shared.has($0) ? $0 : nil }
        return privacySentence(
            soundTo: activeSonioxKey() == nil ? nil : "Soniox", textTo: provider?.company, summaries: assistUnavailableReason() == nil,
            retention: Retention(rawValue: retention) ?? .standard, cloudAllowed: allowed
        ).reduce(into: AttributedString()) { whole, part in
            var piece = AttributedString(here(part.text))
            if let id = part.setting {
                piece.link = URL(string: "chatterleaf-setting://\(id)")
                piece.underlineStyle = .single
            }
            whole += piece
        }
    }

    var body: some View {
        Text(sentence).font(.serif(.body)).lineSpacing(4).foregroundStyle(Theme.ink).tint(Theme.accentStrong)
            .padding(16).frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.sageTint.opacity(0.7), in: .rect(cornerRadius: 8)).padding(.bottom, 18)
            .accessibilityIdentifier("privacy-sentence")
        SettingRow("cloud", hint: allowed ? "On. Only the services you choose are used, each after you allow it." : "Off. Everything is done on this iPhone.", small: true) {
            SettingSwitch(id: "cloud", on: Binding(get: { allowed }, set: { on in if on { confirming = true } else { allowed = false } }))
                .alert("Allow cloud services?", isPresented: $confirming) {
                    Button("Cancel", role: .cancel) {}
                    Button("Allow") { turnCloudOn() }
                } message: { Text(cloudConfirmation) }
        }
        SettingRow("retention", more: "Changes apply to new recordings. Audio stays on this iPhone and is never put in the Chatterleaf folder. Deleting removes it from this iPhone and from that folder, checked file by file. Deletion runs when Chatterleaf opens, when you return to it and when iOS allows a background check, so an iPhone that is not used cannot delete anything.") {
            EmptyView()
        } below: {
            ChoiceList(chosen: Binding(get: { Retention(rawValue: retention) ?? .standard }, set: { retention = $0.rawValue }),
                       choices: Retention.choices.map { ($0, $0.choice, $0.explanation) })
            // What deletion cannot reach stays in view (Phase N review)
            Text("iCloud's Recently Deleted, backups and low-level storage recovery are outside Chatterleaf's control.").font(.footnote).foregroundStyle(Theme.inkMuted)
        }
        SettingRow("saved-audio", small: true) { NavigationLink("Show the audio") { SavedAudioView() }.settingLink() }
        SettingRow("reminder", small: true) { SettingSwitch(id: "reminder", on: $reminder) }
        SettingRow("telling-people", small: true) { NavigationLink("Read the guidance") { ConsentGuideView() }.settingLink() }
        SettingRow("privacy-page", small: true) { NavigationLink("Read it") { PrivacyView() }.settingLink() }
    }
}

private struct GeneralSettings: View {
    @AppStorage(appearanceKey) private var appearance = ""
    @AppStorage(copyTimestampsKey) private var timestamps = true
    @AppStorage(copySpeakersKey) private var speakers = true
    @AppStorage(copyParagraphsKey) private var paragraphs = true
    var body: some View {
        SettingRow("appearance") { EmptyView() } below: {
            ChoiceList(chosen: $appearance, choices: [
                ("", here("As the iPhone is"), here("Light by day and dark by night, if the iPhone switches.")),
                ("light", "Light", "Cream paper."),
                ("dark", "Dark", "Warm dark paper."),
            ])
        }
        SettingRow("copy-choices") {
            VStack(alignment: .leading, spacing: 10) {
                Toggle("Timestamps", isOn: $timestamps)
                Toggle("Speaker names", isOn: $speakers)
                Toggle("Join into paragraphs", isOn: $paragraphs)
            }
            .tint(Theme.sage).foregroundStyle(Theme.ink)
        }
    }
}

private struct AboutSettings: View {
    var body: some View {
        SettingRow("version", small: true) { Text(versionAndBuild).foregroundStyle(Theme.ink).textSelection(.enabled) }
        SettingRow("help", small: true) { Link("Open on GitHub", destination: supportURL).settingLink() }
        SettingRow("licences", small: true) { NavigationLink("Read the licences") { LicencesView() }.settingLink() }
    }
}
