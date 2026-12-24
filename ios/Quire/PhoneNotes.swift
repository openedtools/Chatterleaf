// Typing notes on the iPhone: the iPad's editor, on a sheet. And a meeting as text, for Share.

import RecordingKit
import SwiftUI
import VaultKit

struct PhoneNotesEditor: View {
    /// Stays the meeting it was opened for, like the page behind it
    @State private var meeting: VaultMeeting
    /// The meeting when it is new and has no file yet
    private let unwritten: VaultMeeting?
    init(meeting: VaultMeeting, unwritten: VaultMeeting? = nil) {
        _meeting = State(initialValue: meeting)
        self.unwritten = unwritten
    }
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @State private var draft: NotesDraft?

    var body: some View {
        NavigationStack {
            Group {
                if let draft { NotesEditor(text: Binding(get: { draft.text }, set: { draft.text = $0 }), problem: draft.notSaved, people: vault.peopleThere(vault.meeting(meeting.id)?.note ?? meeting.note)) }
            }
            .padding(.top, 12)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.paper)
            .navigationTitle("My notes")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .onAppear { if draft == nil { draft = OpenDrafts.shared.draft(meeting.id) { notesDraft(of: meeting, unwritten: unwritten, vault: vault, housekeeper: housekeeper) } } }
        .onChange(of: vault.meeting(meeting.id)?.note.rev) { _, rev in
            if let rev, let note = vault.meeting(meeting.id)?.note { draft?.take(bodySections(note.body).notes ?? "", rev: rev) }
        }
        .onChange(of: scenePhase) { _, phase in if phase != .active { save() } }
        .onDisappear(perform: save)
    }

    /// What is left is saved, with the moment that takes asked of iOS when the app is leaving
    private func save() {
        guard let draft else { return }
        let task = UIApplication.shared.beginBackgroundTask(withName: "Save the notes")
        Task {
            await draft.flush()
            if task != .invalid { UIApplication.shared.endBackgroundTask(task) }
        }
    }
}

/// Whether the people in a meeting are told apart at all
func hasSpeakers(_ meeting: VaultMeeting) -> Bool {
    // Not the list of speakers: someone added by hand has no line
    (meeting.segments ?? []).contains { $0.speaker != nil }
}

/// A meeting as plain text to send to someone: its name and date, then what there is of summary,
/// notes and transcript.
func shareText(_ note: Note, date: String, transcript: String) -> String {
    let (summary, notes) = bodySections(note.body)
    var parts = ["\(note.title)\n\(date)"]
    func add(_ heading: String, _ text: String?) {
        if let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty { parts.append("\(heading)\n\(text)") }
    }
    add(isThoughts(note) ? "PROMPT" : "SUMMARY", summary)
    add("NOTES", notes)
    add("TRANSCRIPT", transcript)
    return parts.joined(separator: "\n\n")
}
