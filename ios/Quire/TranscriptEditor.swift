// Correcting a transcript by hand, and find and replace (the desktop's plan PL5 and PW2), on the
// device that recorded it. Nothing is written until Save, then everything at once.

import RecordingKit
import SwiftUI
import VaultKit

struct EditTranscriptButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "pencil").font(.subheadline.weight(.medium))
                .padding(.horizontal, 10).padding(.vertical, 7)
                .background(Theme.surface, in: Capsule()).foregroundStyle(Theme.ink)
        }
        .accessibilityLabel("Edit the transcript")
    }
}

/// Corrections not saved yet, by meeting: a window that changes size can close the editor, and
/// opening it again goes on where it was
@MainActor
final class TranscriptDrafts {
    static let shared = TranscriptDrafts()
    var kept: [String: TranscriptDraft] = [:]
}

/// The corrections made so far and not saved yet
struct TranscriptDraft {
    let saved: [Segment]
    /// What lines corrected earlier first said
    let firsts: [String: String]
    private(set) var changes: [String: String] = [:]
    /// The changes as they were before the last replace
    private(set) var beforeReplace: [String: String]?

    init(saved: [Segment], firsts: [String: String], changes: [String: String] = [:]) {
        self.saved = saved
        self.firsts = firsts
        self.changes = changes
    }

    func text(_ line: Segment) -> String { changes[line.id] ?? line.text }

    /// What the line first said, when it says something else now
    func first(_ line: Segment) -> String? {
        let first = firsts[line.id] ?? line.text
        return first == text(line) ? nil : first
    }

    mutating func set(_ line: Segment, _ text: String) {
        let text = text.replacingOccurrences(of: "\n", with: " ")
        changes[line.id] = text == line.text ? nil : text
        beforeReplace = nil
    }

    /// The lines a replace would change, with their new text
    func replaced(_ find: String, with: String, _ options: ReplaceOptions) -> [String: String] {
        var out: [String: String] = [:]
        for line in saved {
            let now = text(line), new = replaceWords(in: now, find: find, with: with, options: options)
            if new != now { out[line.id] = new }
        }
        return out
    }

    mutating func replace(_ find: String, with: String, _ options: ReplaceOptions) {
        let new = replaced(find, with: with, options)
        guard !new.isEmpty else { return }
        let before = changes
        for line in saved { if let text = new[line.id] { set(line, text) } }
        beforeReplace = before
    }

    mutating func undoReplace() {
        guard let before = beforeReplace else { return }
        changes = before
        beforeReplace = nil
    }

    /// Puts a suggestion into its line as it is now. False when its words are no longer there.
    @discardableResult
    mutating func apply(_ s: Suggestion) -> Bool {
        guard let line = saved.first(where: { $0.id == s.lineID }), let range = text(line).range(of: s.find) else { return false }
        set(line, text(line).replacingCharacters(in: range, with: s.replace.trimmingCharacters(in: .whitespacesAndNewlines)))
        return true
    }

    /// The lines as they read now
    var lines: [Segment] {
        saved.map { line in
            var line = line
            line.text = text(line)
            return line
        }
    }

    /// A line cannot be emptied: it stays as it was
    var toSave: [String: String] { changes.filter { !$0.value.trimmingCharacters(in: .whitespaces).isEmpty } }
}

struct TranscriptEditor: View {
    let meeting: VaultMeeting
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.dismiss) private var dismiss
    @State private var draft: TranscriptDraft
    @State private var editing: String?
    @State private var finding = false
    @State private var find = ""
    @State private var with = ""
    @State private var options = ReplaceOptions()
    @State private var saving = false
    @State private var leaving = false
    @State private var problem: String?
    @State private var checking: Task<Void, Never>?
    @State private var progress = ""
    @State private var found: [Suggestion]?
    @State private var checkProblem: String?
    // Observed so the reason follows a change in Settings
    @AppStorage(cloudAllowedKey) private var cloudOn = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @FocusState private var focused: String?

    init(meeting: VaultMeeting) {
        self.meeting = meeting
        _draft = State(initialValue: TranscriptDraft(
            saved: meeting.segments ?? [], firsts: FirstTexts().of(meeting.id), changes: TranscriptDrafts.shared.kept[meeting.id]?.changes ?? [:]))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    if finding { replaceBar }
                    if let problem {
                        Text(problem).font(.footnote).foregroundStyle(Theme.warning)
                    }
                    checkSection
                    Text("Tap a line to correct it.").font(.footnote).foregroundStyle(Theme.inkMuted).padding(.bottom, 6)
                    ForEach(draft.saved, id: \.id) { row($0) }
                }
                .disabled(saving)
                .frame(maxWidth: 720, alignment: .leading).padding(20).frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Theme.paper)
            .navigationTitle("Edit transcript").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { if draft.toSave.isEmpty { leave() } else { leaving = true } }.disabled(saving) }
                ToolbarItem(placement: .primaryAction) {
                    Button { finding.toggle() } label: { Image(systemName: "text.magnifyingglass") }.accessibilityLabel("Find and replace")
                }
                ToolbarItem(placement: .confirmationAction) { Button("Save") { save() }.disabled(saving) }
            }
            .onDisappear { checking?.cancel() }
            .onChange(of: draft.changes) { TranscriptDrafts.shared.kept[meeting.id] = draft }
            .confirmationDialog("Discard your corrections?", isPresented: $leaving, titleVisibility: .visible) {
                Button("Discard", role: .destructive, action: leave)
                Button("Keep editing", role: .cancel) {}
            }
        }
        .interactiveDismissDisabled(!draft.toSave.isEmpty || saving)
    }

    private func row(_ line: Segment) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text(clock(line.start)).font(.caption.monospacedDigit())
                if line.speaker != nil { Text(vault.speakerName(line.speaker, in: meeting.note)).font(.caption.weight(.semibold)) }
                if draft.first(line) != nil { Text("Edited").font(.caption.italic()) }
            }
            .foregroundStyle(Theme.inkMuted)
            if editing == line.id {
                TextField("Line", text: Binding(get: { draft.text(line) }, set: { draft.set(line, $0) }), axis: .vertical)
                    .focused($focused, equals: line.id).foregroundStyle(Theme.ink).padding(10)
                    .background(Theme.surface, in: .rect(cornerRadius: 8))
                    .accessibilityLabel("Line at \(clock(line.start))")
                if draft.text(line).trimmingCharacters(in: .whitespaces).isEmpty {
                    Text("A line cannot be empty, so it stays as it was.").font(.footnote).foregroundStyle(Theme.warning)
                }
                if let first = draft.first(line) {
                    Text("It first said: \(first)").font(.footnote).foregroundStyle(Theme.inkMuted)
                    Button("Put back the first text") { draft.set(line, first) }.font(.footnote)
                }
            } else {
                Button {
                    editing = line.id
                    focused = line.id
                } label: {
                    Text(draft.text(line)).foregroundStyle(Theme.ink).multilineTextAlignment(.leading).lineSpacing(3)
                        .frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect)
                }
                .buttonStyle(.plain).accessibilityHint("Corrects this line")
            }
        }
        .padding(.vertical, 8)
    }

    /// Check transcript: suggestions to go through one by one, put into the lines above Save
    @ViewBuilder private var checkSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            if checking != nil {
                HStack {
                    ProgressView()
                    Text("Checking\(activeProvider().map { " with \($0.company)" } ?? "")\(progress)").font(.footnote).foregroundStyle(Theme.inkMuted)
                    Spacer()
                    Button("Stop") { checking?.cancel() }
                }
            } else if let reason = assistUnavailableReason() {
                Text("Checking for misheard words is not available. \(reason)").font(.footnote).foregroundStyle(Theme.inkMuted)
            } else {
                Button("Check for misheard words", systemImage: "text.badge.checkmark", action: check).buttonStyle(.bordered).tint(Theme.ink)
                Text(activeProvider().map { "Sends this transcript to \($0.company). Nothing changes until you accept it." }
                     ?? here("Done on this iPhone. Nothing changes until you accept it.")).font(.footnote).foregroundStyle(Theme.inkMuted)
            }
            if let checkProblem { Text(checkProblem).font(.footnote).foregroundStyle(Theme.warning) }
            if let found {
                if found.isEmpty { Text("Nothing left to check.").font(.footnote).foregroundStyle(Theme.inkMuted) }
                if found.count > 1 {
                    // Into the lines above, like every other: Save keeps them, Cancel leaves them out
                    let ready = found.filter { !$0.replace.trimmingCharacters(in: .whitespaces).isEmpty }
                    HStack {
                        Text("Skip any that look wrong, then accept the rest.").font(.footnote).foregroundStyle(Theme.inkMuted)
                        Spacer()
                        Button("Accept all \(ready.count) changes") { accept(ready) }
                            .buttonStyle(.borderedProminent).tint(Theme.accentStrong).foregroundStyle(Theme.onAccent).font(.subheadline).disabled(ready.isEmpty)
                    }
                }
                ForEach(found) { card($0) }
            }
        }
        .padding(.bottom, 14)
    }

    private func card(_ s: Suggestion) -> some View {
        let same = (found ?? []).filter { $0.find == s.find && $0.replace == s.replace }
        return VStack(alignment: .leading, spacing: 8) {
            Text("\(clock(s.start))  \(s.lineText)").font(.footnote).foregroundStyle(Theme.inkMuted)
            HStack(spacing: 6) {
                Text(s.find).strikethrough().foregroundStyle(Theme.inkMuted)
                Image(systemName: "arrow.right").font(.caption).foregroundStyle(Theme.inkMuted).accessibilityLabel("to")
                // Edited in place before it is accepted
                TextField("Correction", text: Binding(
                    get: { found?.first { $0.id == s.id }?.replace ?? s.replace },
                    set: { new in if let i = found?.firstIndex(where: { $0.id == s.id }) { found?[i].replace = new } }))
                    .textFieldStyle(.roundedBorder).accessibilityLabel("Correction for \(s.find)")
            }
            if !s.reason.isEmpty { Text(s.reason).font(.footnote).foregroundStyle(Theme.inkMuted) }
            HStack {
                Button("Accept") { accept([s]) }.buttonStyle(.borderedProminent).tint(Theme.accentStrong).foregroundStyle(Theme.onAccent)
                    .disabled(s.replace.trimmingCharacters(in: .whitespaces).isEmpty)
                Button("Skip") { found?.removeAll { $0.id == s.id } }.buttonStyle(.bordered)
                if same.count > 1 { Button("Accept all \(same.count)") { accept(same) }.buttonStyle(.bordered).accessibilityHint("Makes this same change in every line it was suggested for") }
            }
            .font(.subheadline)
        }
        .padding(14).frame(maxWidth: .infinity, alignment: .leading).background(Theme.surface, in: .rect(cornerRadius: 12))
    }

    private func accept(_ accepted: [Suggestion]) {
        editing = nil
        // The longest first: "Kris Lee" before "Kris", which would take its words away. What could not
        // be changed stays in the list.
        let failed = Set(accepted.sorted { $0.find.count > $1.find.count }.filter { !draft.apply($0) }.map(\.id))
        checkProblem = failed.isEmpty ? nil : accepted.count == 1 ? "Those words are no longer in the line." : "\(failed.count) could not be changed: their words are no longer in the line. They are still below."
        found?.removeAll { s in accepted.contains { $0.id == s.id } && !failed.contains(s.id) }
    }

    private func check() {
        (found, checkProblem, progress, editing) = (nil, nil, "", nil)
        let lines = draft.lines, model = currentModel()
        let names = namesInMeeting(lines, notes: bodySections(meeting.note.body).notes, speakers: meeting.note.speakers.map(\.name), people: vault.contents.people.map(\.name))
        checking = Task {
            defer { checking = nil }
            do {
                let result = try await checkTranscript(lines, names: names, model: model) { done, total in
                    await MainActor.run { progress = total > 1 ? " (\(done) of \(total))" : "" }
                }
                try Task.checkCancellation()
                found = result
            } catch {
                checkProblem = error is CancellationError ? nil : assistProblem(error)
            }
        }
    }

    private var replaceBar: some View {
        let count = draft.replaced(find, with: with, options).count
        let removes = with.trimmingCharacters(in: .whitespaces).isEmpty
        return VStack(alignment: .leading, spacing: 10) {
            TextField("Find", text: $find).textFieldStyle(.roundedBorder).autocorrectionDisabled().textInputAutocapitalization(.never)
            TextField("Replace with", text: $with).textFieldStyle(.roundedBorder).autocorrectionDisabled().textInputAutocapitalization(.never)
            Toggle("Match case", isOn: $options.matchCase)
            Toggle("Whole word", isOn: $options.wholeWord)
            Text(find.isEmpty ? "Leave the second box empty to take the words out." : "\(count) line\(count == 1 ? "" : "s") would change.")
                .font(.footnote).foregroundStyle(Theme.inkMuted)
            HStack {
                Button(removes ? "Remove all" : "Replace all") {
                    editing = nil
                    draft.replace(find, with: with, options)
                }
                .buttonStyle(.borderedProminent).tint(Theme.accentStrong).foregroundStyle(Theme.onAccent).disabled(count == 0)
                if draft.beforeReplace != nil { Button("Undo replace") { draft.undoReplace() }.buttonStyle(.bordered) }
            }
        }
        .tint(Theme.accentStrong)
        .padding(14).background(Theme.surface, in: .rect(cornerRadius: 12)).padding(.bottom, 12)
    }

    private func leave() {
        TranscriptDrafts.shared.kept[meeting.id] = nil
        dismiss()
    }

    private func save() {
        let lines = draft.toSave
        guard !lines.isEmpty else { return leave() }
        checking?.cancel()
        focused = nil
        saving = true
        Task {
            problem = await housekeeper.correct(meeting.id, lines: lines, vault: vault)
            saving = false
            if problem == nil { leave() }
        }
    }
}
