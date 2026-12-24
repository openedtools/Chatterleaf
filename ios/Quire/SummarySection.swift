// A meeting's summary, shared by the iPhone's Summary tab and the iPad's Summary pane. A summary
// always has a way in (the owner's request, 2026-12-23): made by the AI chosen in Settings, pasted
// back from any AI of the person's own, or written by hand. Whatever made it, it can be changed.

import RecordingKit
import SwiftUI
import UIKit
import VaultKit

/// Whether this meeting's summary is the person's own words, which nothing replaces unasked
@MainActor func hasOwnSummary(_ id: String, vault: VaultStore) -> Bool {
    vault.meeting(id).map { isOwnSummary($0.note) } ?? false
}

/// What to paste into an AI chat: the prompt, the notes and the transcript
@MainActor func textForAI(_ meeting: VaultMeeting, notes: String?, vault: VaultStore) -> String {
    let segments = meeting.segments ?? []
    let said = transcriptText(segments, breaks: RecordingSession.continuedParts(of: meeting.note).map(\.offset)) { $0 == nil ? nil : vault.speakerName($0, in: meeting.note) }
    var names: [String] = []
    for line in segments where line.speaker != nil {
        let name = vault.speakerName(line.speaker, in: meeting.note)
        if !names.contains(name) { names.append(name) }
    }
    let date = parseTimestamp(meeting.note.started ?? meeting.note.created)
    return copyForAI(title: meeting.note.title, date: date?.formatted(date: .long, time: .shortened) ?? "", speakers: names,
                     notes: notes ?? bodySections(meeting.note.body).notes ?? "", transcript: said)
}

struct SummarySection: View {
    let meeting: VaultMeeting
    /// The iPad's pane has no Copy of its own above
    var copies = false
    /// Notes still being typed, for what is copied to an AI
    var unsavedNotes: String?
    // Observed so the model's name and reasons follow a change in Settings
    @AppStorage(cloudAllowedKey) private var cloudOn = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    @AppStorage(summaryLanguageKey) private var usualLanguage = ""
    @State private var languages = SummaryLanguages.shared
    @State private var editing: Words?
    @State private var replacing: Replacing?
    @State private var drafts = SummaryDrafts.shared
    /// What "Copy for your AI" copied: pasted straight back, it is not an answer
    @State private var copiedForAI: String?
    @State private var pastedItBack = false

    private struct Words: Identifiable {
        let id = UUID()
        let text: String
        let pasted: Bool
    }

    /// What would take the place of the person's own words, asked first
    private enum Replacing: Equatable { case made, pasted(String) }

    private var mine: Bool { housekeeper.isPhoneMeeting(meeting.note) }
    private var thoughts: Bool { isThoughts(meeting.note) }
    private var what: String { thoughts ? "prompt" : "summary" }
    private var summary: String? { bodySections(meeting.note.body).summary }
    private var hasContent: Bool { !(meeting.segments ?? []).isEmpty || !(unsavedNotes ?? bodySections(meeting.note.body).notes ?? "").isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let summary {
                if mine || copies {
                    HStack {
                        if mine { Button("Edit \(what)", systemImage: "square.and.pencil") { write(summary) }.font(.subheadline.weight(.medium)).frame(minHeight: 44) }
                        Spacer()
                        if copies { CopyButton(text: summary, what: what) }
                    }
                }
                MarkdownBlocks(text: summary)
                if let madeBy { Text(madeBy).font(.caption).foregroundStyle(Theme.inkMuted) }
            } else if !mine {
                Text(thoughts ? "No prompt yet." : "No summary yet.").foregroundStyle(Theme.inkMuted)
            }
            if mine, editing == nil, let draft = drafts.kept[meeting.id] {
                VStack(alignment: .leading, spacing: 8) {
                    Text("You have a \(what) you did not save yet.").font(.subheadline).foregroundStyle(Theme.warning)
                    FlowRow(spacing: 10) {
                        Button("Go on with it") { write(draft.text) }.buttonStyle(.bordered)
                        Button("Discard it", role: .destructive) { drafts.drop(meeting.id) }.buttonStyle(.bordered)
                    }
                }
            }
            if mine {
                switch assistant.work[meeting.id] {
                case .summarizing?:
                    HStack {
                        ProgressView()
                        Text("Making the \(what) " + (activeProvider().map { "with \($0.company)" } ?? here("on this iPhone"))).font(.footnote).foregroundStyle(Theme.inkMuted)
                        Spacer()
                        Button("Stop") { assistant.cancel(meeting.id) }
                    }
                case .waitingToCool?:
                    HStack {
                        Label(here(heatSummaryWait), systemImage: "thermometer.medium").font(.footnote).foregroundStyle(Theme.warning)
                        Spacer()
                        Button("Cancel") { assistant.cancel(meeting.id) }
                    }
                case let .failed(message)?:
                    Text(message).font(.footnote).foregroundStyle(Theme.warning)
                    ways
                case nil:
                    ways
                }
            }
        }
        .sheet(item: $editing) { words in SummaryEditor(meeting: meeting, text: words.text, pasted: words.pasted) }
        .alert("Replace your \(what)?", isPresented: Binding(get: { replacing != nil }, set: { if !$0 { replacing = nil } }), presenting: replacing) { by in
            Button("Cancel", role: .cancel) {}
            Button("Replace it", role: .destructive) {
                switch by {
                case .made: make(replacingOwn: true)
                case let .pasted(text): editing = Words(text: text, pasted: true)
                }
            }
        } message: { by in
            Text("You wrote or changed this \(what). " + (by == .made ? "A new one takes its place." : "The pasted one takes its place once you save it."))
        }
    }

    /// Opens the editor, with the words not saved yet if there are any
    private func write(_ text: String) {
        let draft = drafts.kept[meeting.id]
        editing = Words(text: draft?.text ?? text, pasted: draft?.pasted ?? false)
    }

    /// Who made it, said only when a model did
    private var madeBy: String? {
        guard let meta = meeting.note.summary, meta.status == "done" else { return nil }
        let own = isOwnSummary(meeting.note)
        guard let model = meta.model, !model.isEmpty else { return own ? nil : "AI generated." }
        let by = mine && model == AppleModel().name ? here("AI generated on this iPhone") : "AI generated by \(model)"
        return by + (own ? ", changed by you." : ".")
    }

    private func make(replacingOwn: Bool = false) { assistant.summarize(meeting.id, replacingOwn: replacingOwn, vault: vault, housekeeper: housekeeper) }

    // ===== The ways to get one =====

    @ViewBuilder private var ways: some View {
        if summary == nil {
            VStack(alignment: .leading, spacing: 6) {
                Text(thoughts ? "No prompt yet" : "No summary yet").font(.serif(.title2)).foregroundStyle(Theme.ink)
                Text("Three ways to get one. You can change it afterwards.").font(.subheadline).foregroundStyle(Theme.inkMuted)
            }
            VStack(spacing: 0) {
                way("sparkles", thoughts ? "Make it a prompt here" : "Summarize here", makerLine) {
                    maker
                    languageChoice
                }
                Divider().overlay(Theme.line)
                way("doc.on.clipboard", "Use your own AI", "Copy the meeting into Claude, ChatGPT or any other chat, then paste its answer back here.") { ownAI }
                Divider().overlay(Theme.line)
                way("square.and.pencil", "Write it yourself", nil) {
                    Button("Write the \(what)") { write("") }.buttonStyle(.bordered)
                }
            }
            .background(Theme.surface, in: .rect(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.line))
        } else {
            FlowRow(spacing: 10) {
                if assistUnavailableReason() == nil { maker }
                ownAI
            }
            languageChoice
        }
    }

    /// The language of this summary alone. A prompt made from thoughts keeps to the words spoken.
    @ViewBuilder private var languageChoice: some View {
        if !thoughts, assistUnavailableReason() == nil {
            let own = languages.chosen[meeting.id] ?? ""
            let usual = summaryLanguageName(usualLanguage)
            let now = summaryLanguageName(own.isEmpty ? usualLanguage : own) ?? "Auto"
            Menu {
                Picker("Language of this summary", selection: Binding(get: { own }, set: { languages.choose($0, for: meeting.id) })) {
                    Text(usual.map { "As in Settings: \($0)" } ?? "Auto: as the meeting").tag("")
                    if usual != nil || own == SummaryLanguages.auto { Text("Auto: as the meeting").tag(SummaryLanguages.auto) }
                    ForEach(summaryLanguages, id: \.code) { Text($0.name).tag($0.code) }
                }
            } label: {
                Label("Language: \(now)", systemImage: "globe").font(.subheadline.weight(.medium)).foregroundStyle(Theme.accentStrong)
                    .frame(minHeight: 44).contentShape(.rect)
            }
            .accessibilityLabel("Language of this summary").accessibilityValue(now)
            .accessibilityHint(summary == nil ? "" : "Used the next time this summary is made")
            if let problem = summaryLanguageProblem(languages.language(for: meeting.id), elsewhere: "in Settings") {
                Text(problem).font(.footnote).foregroundStyle(Theme.warning).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var makerLine: String {
        if let reason = assistUnavailableReason() { return reason + " You can connect Claude or another AI with your own key." }
        return activeProvider().map { "With \($0.company). Your transcript and notes are sent there." } ?? here("On this iPhone. Nothing is sent anywhere.")
    }

    @ViewBuilder private var maker: some View {
        if assistUnavailableReason() == nil {
            Button(thoughts ? (summary == nil ? "Make it a prompt" : "Make the prompt again") : (summary == nil ? "Summarize" : "Summarize again")) {
                if isOwnSummary(meeting.note) { replacing = .made } else { make() }
            }
            .buttonStyle(.bordered)
            .disabled(!hasContent)
        } else {
            Button("Connect an AI") { SettingsRequest.shared.open(.summaries, row: "summary-model") }.buttonStyle(.bordered)
        }
    }

    private var ownAI: some View {
        VStack(alignment: .leading, spacing: 8) {
            ownAIButtons
            // Beside the button, since on the iPhone the app's notices show on Home
            if pastedItBack {
                Text("That is the meeting you copied, not an answer yet. Paste it into your AI first, then copy its answer.")
                    .font(.footnote).foregroundStyle(Theme.warning).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var ownAIButtons: some View {
        FlowRow(spacing: 10) {
            Button("Copy for your AI", systemImage: "doc.on.doc") {
                let text = textForAI(meeting, notes: unsavedNotes, vault: vault)
                UIPasteboard.general.string = text
                copiedForAI = text
                pastedItBack = false
                housekeeper.copied = "Copied. Paste it into your AI, then come back with its answer."
            }
            .buttonStyle(.bordered).disabled(!hasContent)
            // Apple's own button, so iOS does not ask about the clipboard
            PasteButton(payloadType: String.self) { words in
                guard let text = words.first(where: { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) else { return }
                Task { @MainActor in
                    pastedItBack = text == copiedForAI
                    if pastedItBack { return }
                    // Words of the person's own, saved or not, are not lost to a paste unasked
                    if isOwnSummary(meeting.note) || drafts.kept[meeting.id] != nil { replacing = .pasted(text) } else { editing = Words(text: text, pasted: true) }
                }
            }
            .labelStyle(.titleAndIcon).buttonBorderShape(.capsule).tint(Theme.accentStrong)
            .accessibilityHint("Shows the answer so you can check it before it is saved")
        }
    }

    private func way(_ symbol: String, _ title: String, _ line: String?, @ViewBuilder _ buttons: () -> some View) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: symbol).font(.title3).foregroundStyle(Theme.accentStrong).frame(width: 28).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 8) {
                Text(title).font(.body.weight(.semibold)).foregroundStyle(Theme.ink)
                if let line { Text(line).font(.subheadline).foregroundStyle(Theme.inkMuted).fixedSize(horizontal: false, vertical: true) }
                buttons()
            }
            Spacer(minLength: 0)
        }
        .padding(16)
    }
}

/// Buttons side by side, going onto the next line where they do not fit
struct FlowRow: Layout {
    var spacing: CGFloat = 8

    private func rows(_ width: CGFloat, _ views: Subviews) -> (places: [CGPoint], size: CGSize) {
        var (x, y, line, widest) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        var places: [CGPoint] = []
        for view in views {
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0, x + size.width > width { (x, y, line) = (0, y + line + spacing, 0) }
            places.append(CGPoint(x: x, y: y))
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return (places, CGSize(width: widest, height: y + line))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize { rows(proposal.width ?? .infinity, subviews).size }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, at) in zip(subviews, rows(bounds.width, subviews).places) {
            view.place(at: CGPoint(x: bounds.minX + at.x, y: bounds.minY + at.y), proposal: ProposedViewSize(width: bounds.width, height: nil))
        }
    }
}

/// Summaries being written and not saved yet, by meeting. A window that changes size can close the
/// editor, and iOS can end the app: the words are offered again either way.
@MainActor
@Observable
final class SummaryDrafts {
    static let shared = SummaryDrafts()
    struct Draft: Codable, Equatable { var text: String; var pasted: Bool }
    private(set) var kept: [String: Draft]
    @ObservationIgnored private let file: URL

    init(file: URL = URL.applicationSupportDirectory.appendingPathComponent("unsaved-summaries.json")) {
        self.file = file
        kept = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: Draft].self, from: $0) } ?? [:]
    }

    /// In memory with every letter, and in the file when the app leaves the screen (`write`)
    func keep(_ id: String, _ draft: Draft) { kept[id] = draft }

    func drop(_ id: String) {
        guard kept.removeValue(forKey: id) != nil else { return }
        write()
    }

    func write() {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(kept).write(to: file, options: .atomic)
    }
}

/// Writing, pasting or changing the summary. Saved only on Save, and the sheet stays until it is.
struct SummaryEditor: View {
    let meeting: VaultMeeting
    let pasted: Bool
    private let first: String
    @State private var text: String
    @State private var saving = false
    @State private var problem: String?
    @State private var leaving = false
    @FocusState private var typing: Bool
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase

    init(meeting: VaultMeeting, text: String, pasted: Bool) {
        self.meeting = meeting
        self.pasted = pasted
        // What is saved now, so a draft taken up again counts as changed
        first = pasted ? text : bodySections(meeting.note.body).summary ?? ""
        _text = State(initialValue: text)
    }

    private var what: String { isThoughts(meeting.note) ? "prompt" : "summary" }
    private var changed: Bool { pasted || text != first }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 8) {
                Text(problem ?? (pasted ? "Check the answer, change what you like, then save." : "Start a line with # for a heading or - for a list."))
                    .font(.footnote).foregroundStyle(problem == nil ? Theme.inkMuted : Theme.warning)
                TextEditor(text: $text)
                    .scrollContentBackground(.hidden).foregroundStyle(Theme.ink).lineSpacing(4).tint(Theme.accentStrong)
                    .focused($typing).accessibilityLabel(what.capitalized)
            }
            .frame(maxWidth: 760).frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.horizontal, 20).padding(.top, 12)
            .background(Theme.paper)
            .navigationTitle(pasted ? "Pasted \(what)" : what.capitalized)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { if changed { leaving = true } else { dismiss() } } }
                ToolbarItem(placement: .confirmationAction) { Button("Save", action: save).disabled(saving || !changed) }
            }
        }
        .interactiveDismissDisabled(changed)
        .onAppear {
            if text.isEmpty { typing = true }
            if changed { keep() }
        }
        .onChange(of: text) { if changed { keep() } else { SummaryDrafts.shared.drop(meeting.id) } }
        .onChange(of: phase) { if phase != .active { SummaryDrafts.shared.write() } }
        .onDisappear { SummaryDrafts.shared.write() }
        .alert("Leave without saving?", isPresented: $leaving) {
            Button("Keep editing", role: .cancel) {}
            Button("Leave", role: .destructive) {
                SummaryDrafts.shared.drop(meeting.id)
                dismiss()
            }
        } message: { Text("What you changed here is not kept.") }
    }

    private func keep() { SummaryDrafts.shared.keep(meeting.id, .init(text: text, pasted: pasted)) }

    private func save() {
        saving = true
        let (id, words, device) = (meeting.id, text, phoneDeviceID())
        // A summary still being made would land on top of this one
        assistant.cancel(id)
        Task {
            let after = await housekeeper.edit(id, vault: vault) { setOwnSummary(&$0, text: words, now: Date(), deviceID: device) }
            saving = false
            if after == nil { problem = "Not saved. Your words are still here; try again." } else {
                SummaryDrafts.shared.drop(id)
                dismiss()
            }
        }
    }
}
