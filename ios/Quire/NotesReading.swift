// My notes as they read: what someone promised is a box to tick (the desktop's notes page), the
// rest as text. And the two marks a line can be given while it is written.

import RecordingKit
import SwiftUI
import VaultKit

func hasBoxes(_ notes: String) -> Bool { noteParts(notes).contains { if case .box = $0 { true } else { false } } }

/// Ticks a line of a meeting's notes. Words still being typed get the tick themselves and are saved
/// with it, so neither can replace the other; otherwise only that box in the file changes.
/// Returns false when nothing could be ticked or saved.
@MainActor
func tickLine(
    _ line: String, _ nth: Int, _ done: Bool, unsaved: () -> NotesDraft?, edit: (@escaping @Sendable (inout Note) -> Void) async -> Note?
) async -> Bool {
    func tick(_ draft: NotesDraft) async -> Bool {
        guard let text = ticked(draft.text, line: line, nth: nth, done: done) else { return false }
        draft.text = text
        await draft.flush()
        return !draft.notSaved
    }
    if let draft = unsaved() { return await tick(draft) }
    let after = await edit { _ = tickNote(&$0, line: line, nth: nth, done: done, now: Date(), deviceID: phoneDeviceID()) }
    // Typing that began meanwhile started from the notes without it
    if let draft = unsaved() { return await tick(draft) }
    return after.map { note in noteParts(bodySections(note.body).notes ?? "").contains { if case let .box(b) = $0 { b.line == line && b.nth == nth && b.done == done } else { false } } } ?? false
}

/// The same for a meeting on screen. Returns why when it could not be done, to say beside the box.
@MainActor
func tickLine(_ line: String, _ nth: Int, _ done: Bool, in meeting: VaultMeeting, vault: VaultStore, housekeeper: Housekeeper) async -> String? {
    guard !InProgress.contains(meeting.id) else {
        return "This meeting is being recorded. Stop the recording first."
    }
    let id = meeting.id
    // Notes that could not be saved before are put in by the draft that shows them again
    let kept = UnsavedNotes().text(id, now: bodySections(meeting.note.body).notes ?? "") != nil
    let held = kept ? OpenDrafts.shared.draft(id) { notesDraft(of: meeting, vault: vault, housekeeper: housekeeper) } : nil
    let before = housekeeper.notice
    housekeeper.notice = nil
    let ok = await tickLine(line, nth, done, unsaved: { OpenDrafts.shared.unsettled(id) ?? held.flatMap { $0.settled ? nil : $0 } }) { change in
        await housekeeper.edit(id, vault: vault, change)
    }
    let why = housekeeper.notice
    if why == nil { housekeeper.notice = before }
    return ok ? nil : why ?? "That line of the notes has changed. Edit the notes to tick it there."
}

struct NotesReading: View {
    let text: String
    /// Nil for another device's notes: they are changed there
    var tick: ((NoteBox, Bool) async -> String?)?
    /// Ticked here and on the way to the file
    @State private var going: [NoteBox: Bool] = [:]
    /// The one that could not be ticked, and why
    @State private var refused: (box: NoteBox, why: String)?
    @Environment(\.sought) private var sought

    var body: some View {
        let parts = noteParts(text)
        // One line only is tinted, the first with the words
        let marked = sought.flatMap { s in parts.firstIndex { part in switch part { case let .text(t): s.isIn(t); case let .box(b): s.isIn(b.words) } } }
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(parts.enumerated()), id: \.offset) { i, part in
                switch part {
                case let .text(text): MarkdownBlocks(text: text).environment(\.sought, i == marked ? sought : nil).padding(.vertical, 4)
                case let .box(box):
                    row(box).sought(i == marked)
                    if let refused, refused.box == box { Text(refused.why).font(.footnote).foregroundStyle(Theme.warning) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func row(_ box: NoteBox) -> some View {
        let done = going[box] ?? box.done
        let words = safeMarkdown(box.words)
        let line = HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: done ? "checkmark.square.fill" : "square").font(.title3)
                .foregroundStyle(tick == nil ? Theme.inkMuted : Theme.accentStrong)
            Text(words).strikethrough(done).foregroundStyle(done ? Theme.inkMuted : Theme.ink).multilineTextAlignment(.leading)
        }
        .padding(.leading, CGFloat(box.depth) * 18)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(.rect)
        Group {
            if let tick {
                Button {
                    guard going[box] == nil else { return }
                    going[box] = !done
                    Task {
                        let why = await tick(box, !done)
                        going[box] = nil
                        refused = why.map { (box, $0) }
                        if let why { AccessibilityNotification.Announcement(why).post() }
                    }
                } label: { line }
                .buttonStyle(.plain).hoverEffect()
            } else {
                line
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(String(words.characters))
        .accessibilityValue(done ? "Done" : "Not done")
        .accessibilityAddTraits(tick == nil ? [] : [.isButton, .isToggle])
    }
}

/// "Promise" and "Decision", for the line the cursor is on
struct MarkButtons: View {
    /// Who was there, to name in a promise
    let people: [String]
    let mark: (LineMark) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            row(icons: false)
            row(icons: true)
        }
    }

    private func row(icons: Bool) -> some View {
        HStack(spacing: 10) {
            Menu {
                Button("I promised") { mark(.promise("me")) }
                ForEach(people, id: \.self) { name in Button("\(name) promised") { mark(.promise(name)) } }
                Button("No name yet") { mark(.promise(nil)) }
            } label: { label("Promise", "checkmark.square", icons) }
            .accessibilityHint("Marks this line as something someone will do")
            Button { mark(.decision) } label: { label("Decision", "signpost.right", icons) }
                .accessibilityHint("Marks this line as decided")
            Spacer(minLength: 0)
        }
        .buttonStyle(.plain)
    }

    private func label(_ title: String, _ icon: String, _ alone: Bool) -> some View {
        HStack(spacing: 6) {
            Image(systemName: icon)
            if !alone { Text(title).fixedSize() }
        }
        .font(.subheadline.weight(.medium)).foregroundStyle(Theme.accentStrong)
        .padding(.horizontal, 14).frame(minWidth: 44, minHeight: 44)
        .background(Theme.surface, in: .capsule).overlay(Capsule().stroke(Theme.line)).contentShape(.capsule)
        .accessibilityElement(children: .ignore).accessibilityLabel(title)
    }
}
