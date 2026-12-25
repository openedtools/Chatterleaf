// Editing a meeting on this device (spec-ipad.md F-PAD-7, 8): the write itself, and the draft
// behind the notes editor, which saves as you type and never loses words on the way.

import Foundation
import Observation
import RecordingKit
import VaultKit

/// Changes one of this device's meetings where it is now: in the app's own folder, in the vault,
/// or, for a new meeting not written yet (`draft`), by writing it for the first time, and only
/// if the edit put something in it. Returns the meeting as it is after, or why it was not changed.
func applyEdit(
    _ id: String, draft: Note?, local: URL, vaultRoot: URL?, deviceID: String, basesFile: URL = baseStoreURL(), _ change: @escaping (inout Note) -> Void
) -> (note: Note?, problem: String?) {
    let file = local.appendingPathComponent("\(id).md")
    let filed = vaultRoot.flatMap { VaultWriter(root: $0).filing(of: id) }
    // A title set from any device decides (section 9a): the edit starts from it, and a new one is
    // written there too, or the older one would win
    var shown: Note?
    let edit: (inout Note) -> Void = { note in
        let raw = note
        if let filed { note.title = filed.title }
        let start = note
        change(&note)
        shown = note
        if note == start { note = raw }
    }
    func fileTitle() {
        guard let vaultRoot, let filed, let title = shown?.title, title != filed.title else { return }
        try? VaultWriter(root: vaultRoot).file(id, title: title, folder: filed.folder, deviceID: deviceID, now: Date())
    }
    defer { fileTitle() }
    func writeLocal(_ note: Note) -> (Note?, String?) {
        do {
            try Data(renderNote(note).utf8).write(to: file, options: .atomic)
            return (shown ?? note, nil)
        } catch {
            shown = nil
            return (nil, "The change could not be saved.")
        }
    }
    if let data = try? Data(contentsOf: file), var note = try? parseNote(data) {
        let before = note
        edit(&note)
        return note == before ? (shown, nil) : writeLocal(note)
    }
    if let vaultRoot {
        var bases = BaseStore(file: basesFile)
        let writer = VaultWriter(root: vaultRoot)
        if let base = bases.records[id] ?? writer.recoverBase(id, deviceID: deviceID) {
            do {
                do {
                    try bases.set(try writer.update(base, record: { try bases.set($0) }, change: edit))
                } catch VaultWriteError.missing {
                    // The file moved since (a folder renamed elsewhere): find it again
                    guard let found = writer.recoverBase(id, deviceID: deviceID) else { throw VaultWriteError.missing }
                    try bases.set(try writer.update(found, record: { try bases.set($0) }, change: edit))
                }
                return (shown, nil)
            } catch VaultWriteError.changedElsewhere {
                shown = nil
                return (nil, "This meeting was changed on another device, so it was not changed here.")
            } catch {
                shown = nil
                return (nil, "The Chatterleaf folder could not be written. Try again in a moment.")
            }
        }
    }
    if var note = draft {
        let before = note
        edit(&note)
        return note == before ? (note, nil) : writeLocal(note)
    }
    return (nil, vaultRoot == nil ? "The Chatterleaf folder cannot be reached right now. Try again in a moment." : "This meeting was recorded on another device. Edit it there.")
}

/// Corrects lines of one of this device's transcripts where the meeting is now, as `applyEdit`
/// does for its note. Both nil when there was nothing to change.
func applyCorrection(
    _ id: String, lines: [String: String], local: URL, vaultRoot: URL?, deviceID: String, basesFile: URL = baseStoreURL(), firsts: FirstTexts = FirstTexts()
) -> (note: Note?, segments: [Segment]?, problem: String?) {
    changeTranscript(id, local: local, vaultRoot: vaultRoot, deviceID: deviceID, basesFile: basesFile, firsts: firsts) { segments, _ in applyLineTexts(lines, to: &segments) }
}

/// Writes who said each line, and the meeting's people with it, the same safe way. The lines are
/// matched with the voices as they are now, so a word corrected meanwhile stays corrected.
func applySpeakers(
    _ id: String, turns: [VoiceTurn], local: URL, vaultRoot: URL?, deviceID: String, basesFile: URL = baseStoreURL(), firsts: FirstTexts = FirstTexts()
) -> (note: Note?, segments: [Segment]?, problem: String?) {
    changeTranscript(id, local: local, vaultRoot: vaultRoot, deviceID: deviceID, basesFile: basesFile, firsts: firsts) { segments, people in
        let before = segments
        let said = whoSaid(before, turns: turns)
        // Voices that fit no line say nothing about who spoke
        guard !said.isEmpty else { return }
        for i in segments.indices { segments[i].speaker = said[segments[i].id] }
        people = speakersAfter(people, before: before, after: segments)
    }
}

/// One change to a transcript and the people in it, where the meeting is now
private func changeTranscript(
    _ id: String, local: URL, vaultRoot: URL?, deviceID: String, basesFile: URL, firsts: FirstTexts, edit: @escaping (inout [Segment], inout [Speaker]) -> Void
) -> (note: Note?, segments: [Segment]?, problem: String?) {
    var (before, after): ([Segment], [Segment]) = ([], [])
    // The lines come first and the people after, in one change; this holds the lines between them
    let change: (inout [Segment]) -> Void = {
        before = $0
        var nobody: [Speaker] = []
        edit(&$0, &nobody)
        after = $0
    }
    let people: (inout [Speaker], [Segment]) -> Void = { speakers, _ in
        var lines = before
        edit(&lines, &speakers)
    }
    func done(_ note: Note, _ segments: [Segment]) -> (Note?, [Segment]?, String?) {
        firsts.remember(id, before: before, after: segments)
        var note = note
        if let title = vaultRoot.flatMap({ VaultWriter(root: $0).filing(of: id) })?.title { note.title = title }
        return (note, segments, nil)
    }
    do {
        let file = local.appendingPathComponent("\(id).md")
        if FileManager.default.fileExists(atPath: file.path) {
            guard let new = try updateLocalTranscript(note: file, now: Date(), deviceID: deviceID, change: change, people: people) else { return (nil, nil, nil) }
            return done(new.note, new.segments)
        }
        guard let vaultRoot else { return (nil, nil, "The Chatterleaf folder cannot be reached right now. Try again in a moment.") }
        var bases = BaseStore(file: basesFile)
        let writer = VaultWriter(root: vaultRoot)
        guard let base = bases.records[id] ?? writer.recoverBase(id, deviceID: deviceID) else {
            return (nil, nil, "This meeting was recorded on another device. Edit it there.")
        }
        let write = { (base: BaseRecord) in
            try writer.updateTranscript(base, now: Date(), deviceID: deviceID, record: {
                // Before the note is written, so being ended in the middle loses no first text
                if $0.next != nil { firsts.remember(id, before: before, after: after, forget: false) }
                try bases.set($0)
            }, change: change, people: people)
        }
        let new: (base: BaseRecord, note: Note, segments: [Segment], old: String?)?
        do { new = try write(base) } catch VaultWriteError.missing {
            // The file moved since (a folder renamed elsewhere): find it again
            guard let found = writer.recoverBase(id, deviceID: deviceID) else { throw VaultWriteError.missing }
            new = try write(found)
        }
        guard let new else { return (nil, nil, nil) }
        if let old = new.old { ReplacedTranscripts(beside: basesFile).add(old, at: Date()) }
        return done(new.note, new.segments)
    } catch VaultWriteError.changedElsewhere {
        return (nil, nil, "This meeting was changed on another device, so it was not changed here.")
    } catch VaultWriteError.transcriptTooLong {
        return (nil, nil, "The transcript would be too long to save.")
    } catch VaultWriteError.sidecarMissing {
        return (nil, nil, "The transcript is still syncing. Try again in a moment.")
    } catch {
        return (nil, nil, "The change could not be saved. Try again in a moment.")
    }
}

/// Transcript files a correction replaced, and when. They stay in the synced folder for 7 days, for
/// devices the new file has not reached yet (sync-format.md section 7).
struct ReplacedTranscripts {
    private let file: URL
    init(beside bases: URL) { file = bases.deletingPathExtension().appendingPathExtension("replaced.json") }

    private var all: [String: Date] {
        get { (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: Date].self, from: $0) } ?? [:] }
        nonmutating set { try? JSONEncoder().encode(newValue).write(to: file, options: .atomic) }
    }

    func add(_ name: String, at now: Date) { all[name] = now }

    func sweep(_ writer: VaultWriter, now: Date) {
        let before = all
        let left = before.filter { now.timeIntervalSince($0.value) < 7 * 86_400 || !writer.removeUnused(transcript: $0.key) }
        if left.count != before.count { all = left }
    }
}

/// What corrected lines first said, so a correction can be undone later. Kept on this device
/// only, as the desktop keeps its own, and dropped with the meeting.
struct FirstTexts: Sendable {
    var file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("first-texts.json")

    private func all() -> [String: [String: String]] {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: [String: String]].self, from: $0) } ?? [:]
    }

    private func write(_ kept: [String: [String: String]]) {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(kept).write(to: file, options: .atomic)
    }

    func of(_ meeting: String) -> [String: String] { all()[meeting] ?? [:] }

    /// Keeps each changed line's first text; a line back at its first text is no longer marked
    /// (unless not to `forget` yet)
    func remember(_ meeting: String, before: [Segment], after: [Segment], forget: Bool = true) {
        var kept = all()
        var lines = kept[meeting] ?? [:]
        let old = Dictionary(before.map { ($0.id, $0.text) }, uniquingKeysWith: { a, _ in a })
        for line in after {
            guard let was = old[line.id], was != line.text else { continue }
            let first = lines[line.id] ?? was
            lines[line.id] = first == line.text && forget ? nil : first
        }
        kept[meeting] = lines.isEmpty ? nil : lines
        write(kept)
    }

    func drop(_ meeting: String) {
        var kept = all()
        if kept.removeValue(forKey: meeting) != nil { write(kept) }
    }
}

/// Notes that could not be written into their meeting (changed on another device, the vault out of
/// reach), kept on this device until they can be, also when the app is closed.
struct UnsavedNotes {
    private struct Kept: Codable { var text: String; var over: String }
    var file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("unsaved-notes.json")

    private func all() -> [String: Kept] {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([String: Kept].self, from: $0) } ?? [:]
    }

    private func write(_ kept: [String: Kept]) {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? JSONEncoder().encode(kept).write(to: file, options: .atomic)
    }

    /// `over`: the meeting's own notes when these were typed
    func keep(_ id: String, text: String, over: String) {
        var kept = all()
        kept[id] = Kept(text: text, over: over)
        write(kept)
    }

    func drop(_ id: String) {
        var kept = all()
        if kept.removeValue(forKey: id) != nil { write(kept) }
    }

    /// What the editor should show: the kept text, after the meeting's notes if those have changed since
    func text(_ id: String, now notes: String) -> String? {
        guard let kept = all()[id], kept.text != notes else { return nil }
        return kept.over == notes || notes.isEmpty ? kept.text : notes + "\n\n" + kept.text
    }
}

/// The drafts still being saved. A save can wait behind housekeeping; coming back to the meeting
/// before it lands must go on with the same words, not start again from the older notes.
@MainActor
final class OpenDrafts {
    static let shared = OpenDrafts()
    private struct Held { weak var draft: NotesDraft? }
    private var held: [String: Held] = [:]

    /// The meeting's draft with words not saved yet, if there is one
    func unsettled(_ id: String) -> NotesDraft? {
        held = held.filter { $0.value.draft != nil }
        guard let draft = held[id]?.draft, !draft.settled else { return nil }
        return draft
    }

    /// The meeting was deleted
    func discard(_ id: String) { held.removeValue(forKey: id)?.draft?.discard() }

    func draft(_ id: String, make: () -> NotesDraft) -> NotesDraft {
        if let draft = unsettled(id) { return draft }
        let draft = make()
        held[id] = Held(draft: draft)
        return draft
    }
}

/// What is in the notes editor, and how much of it is saved.
@MainActor
@Observable
final class NotesDraft {
    var text: String {
        // Also when a refused edit is undone: that must settle too
        didSet { if text != oldValue, text != saved || notSaved { schedule() } }
    }
    private(set) var notSaved = false
    private var discarded = false
    private var saved: String
    /// Every word is in the meeting's file
    var settled: Bool { text == saved && saving == nil && !notSaved }
    private var rev: Int64
    @ObservationIgnored private let pause: Duration
    @ObservationIgnored private let save: (String) async -> Int64?
    /// What could not be saved, and the meeting's own notes at that moment; nil once nothing is left
    @ObservationIgnored private let keep: ((text: String, over: String)?) -> Void
    @ObservationIgnored private var waiting: Task<Void, Never>?
    @ObservationIgnored private var saving: Task<Void, Never>?

    /// `save` writes the text and returns the meeting's new revision, or nil when it could not.
    init(text: String, rev: Int64, pause: Duration = .seconds(1), keep: @escaping ((text: String, over: String)?) -> Void = { _ in }, save: @escaping (String) async -> Int64?) {
        self.text = text
        saved = text
        self.rev = rev
        self.pause = pause
        self.save = save
        self.keep = keep
    }

    /// The meeting was deleted: nothing more is saved or kept
    func discard() {
        discarded = true
        waiting?.cancel()
    }

    private func schedule() {
        guard !discarded else { return }
        waiting?.cancel()
        waiting = Task { [weak self, pause] in
            try? await Task.sleep(for: pause)
            guard !Task.isCancelled else { return }
            await self?.flush()
        }
    }

    /// Saves now whatever is not saved yet. Saves never overlap.
    func flush() async {
        // Cleared by the save itself, so nobody waiting can find a finished one still standing
        while let running = saving { await running.value }
        guard !discarded else { return }
        guard text != saved else {
            if notSaved {
                notSaved = false
                keep(nil)
            }
            return
        }
        let task = Task {
            while text != saved {
                let now = text
                guard let rev = await save(now) else {
                    guard !discarded else { break }
                    notSaved = true
                    keep((now, saved))
                    break
                }
                self.rev = max(self.rev, rev)
                saved = now
                notSaved = false
                keep(nil)
            }
            saving = nil
        }
        saving = task
        await task.value
    }

    /// The meeting's file has newer notes (an answer added, another edit). Shown unless the person
    /// has typed something not saved yet; a late read of an older copy is ignored.
    func take(_ fromFile: String, rev: Int64) {
        guard rev > self.rev, text == saved, saving == nil else { return }
        self.rev = rev
        saved = fromFile
        text = fromFile
    }
}

/// The draft behind a meeting's notes editor, on the iPhone and the iPad. `unwritten` is a new
/// meeting that has no file yet; `saved` runs after each save.
@MainActor
func notesDraft(
    of meeting: VaultMeeting, unwritten: VaultMeeting? = nil, vault: VaultStore, housekeeper: Housekeeper, saved: @escaping () -> Void = {}
) -> NotesDraft {
    let (id, notes, unsaved) = (meeting.id, bodySections(meeting.note.body).notes ?? "", UnsavedNotes())
    let draft = NotesDraft(text: notes, rev: meeting.note.rev, keep: { left in
        if let left { unsaved.keep(id, text: left.text, over: left.over) } else { unsaved.drop(id) }
    }) { text in
        let new = vault.meeting(id) == nil ? unwritten : nil
        let note = await housekeeper.edit(id, draft: new?.note, folderID: new?.folderID, vault: vault) {
            setNotes(&$0, text: text, now: Date(), deviceID: phoneDeviceID())
        }
        saved()
        return note?.rev
    }
    // Typed before and refused: shown again, and tried again
    if let kept = unsaved.text(id, now: notes) { draft.text = kept }
    return draft
}
