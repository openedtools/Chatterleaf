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

/// The corrections made so far and not saved yet
struct TranscriptDraft {
    let saved: [Segment]
    /// What lines corrected earlier first said
    let firsts: [String: String]
    private(set) var changes: [String: String] = [:]
    /// The changes as they were before the last replace
    private(set) var beforeReplace: [String: String]?

    init(saved: [Segment], firsts: [String: String]) {
        self.saved = saved
        self.firsts = firsts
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
    @State private var problem = false
    @FocusState private var focused: String?

    init(meeting: VaultMeeting) {
        self.meeting = meeting
        _draft = State(initialValue: TranscriptDraft(saved: meeting.segments ?? [], firsts: FirstTexts().of(meeting.id)))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    if finding { replaceBar }
                    if problem {
                        Text(housekeeper.notice ?? "The change could not be saved. Try again in a moment.").font(.footnote).foregroundStyle(Theme.warning)
                    }
                    Text("Tap a line to correct it.").font(.footnote).foregroundStyle(Theme.inkMuted).padding(.bottom, 6)
                    ForEach(draft.saved, id: \.id) { row($0) }
                }
                .frame(maxWidth: 720, alignment: .leading).padding(20).frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Theme.paper)
            .navigationTitle("Edit transcript").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { if draft.toSave.isEmpty { dismiss() } else { leaving = true } } }
                ToolbarItem(placement: .primaryAction) {
                    Button { finding.toggle() } label: { Image(systemName: "text.magnifyingglass") }.accessibilityLabel("Find and replace")
                }
                ToolbarItem(placement: .confirmationAction) { Button("Save") { save() }.disabled(saving) }
            }
            .confirmationDialog("Discard your corrections?", isPresented: $leaving, titleVisibility: .visible) {
                Button("Discard", role: .destructive) { dismiss() }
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

    private func save() {
        let lines = draft.toSave
        guard !lines.isEmpty else { return dismiss() }
        saving = true
        Task {
            problem = !(await housekeeper.correct(meeting.id, lines: lines, vault: vault))
            saving = false
            if !problem { dismiss() }
        }
    }
}
