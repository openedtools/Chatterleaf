// Typing My notes on iPad (spec-ipad.md F-PAD-7, 8, 10): where an edit is written, what is refused,
// and that nothing typed is lost on the way. All content is made up.

import Foundation
import RecordingKit
import Testing
import VaultKit
@testable import Quire

private let device = "dev-0a1b2c3d"

private func tempVault() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("edit-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: device)
    try Data(renderMarker(marker).utf8).write(to: url.appendingPathComponent("quire-format.json"))
    return url
}

private func bases() -> URL { FileManager.default.temporaryDirectory.appendingPathComponent("bases-\(UUID().uuidString).json") }
private func notes(_ note: Note?) -> String? { note.flatMap { bodySections($0.body).notes } }
private let type: @Sendable (inout Note) -> Void = { setNotes(&$0, text: "Ask Sam.", now: Date(), deviceID: device) }

@Test func aNewMeetingIsWrittenOnlyOnceItHoldsSomething() throws {
    let local = try tempVault()
    let draft = typedMeeting(title: "Walk", now: Date(), deviceID: device)
    let untouched = applyEdit(draft.id, draft: draft, local: local, vaultRoot: nil, deviceID: device, basesFile: bases()) { setNotes(&$0, text: " ", now: Date(), deviceID: device) }
    #expect(untouched.problem == nil)
    #expect(try VaultReader(root: local).read().meetings.isEmpty, "nothing typed, nothing written")

    let typed = applyEdit(draft.id, draft: draft, local: local, vaultRoot: nil, deviceID: device, basesFile: bases(), type)
    #expect(notes(typed.note) == "Ask Sam.")
    #expect(try notes(VaultReader(root: local).read().meetings.first?.note) == "Ask Sam.")
}

@Test func anEditFollowsTheMeetingIntoTheVault() throws {
    let local = try tempVault(), vault = try tempVault(), file = bases()
    let draft = typedMeeting(title: "Walk", now: Date(), deviceID: device)
    _ = applyEdit(draft.id, draft: draft, local: local, vaultRoot: vault, deviceID: device, basesFile: file, type)
    _ = housekeep(local: local, vaultRoot: vault, vaultChosen: true, now: Date(), latestSeen: nil, confirmed: [], deviceID: device, basesFile: file,
                  folders: PendingFolders(defaults: UserDefaults(suiteName: "edit-\(UUID().uuidString)")!))
    // The page still holds the draft it started with; the edit must land in the vault's copy
    let again = applyEdit(draft.id, draft: draft, local: local, vaultRoot: vault, deviceID: device, basesFile: file) { setNotes(&$0, text: "Ask Sam twice.", now: Date(), deviceID: device) }
    #expect(again.problem == nil)
    #expect(try VaultReader(root: local).read().meetings.isEmpty)
    #expect(try notes(VaultReader(root: vault).read().meetings.first?.note) == "Ask Sam twice.")
}

@Test func anotherDevicesMeetingIsNotChanged() throws {
    let vault = try tempVault()
    var theirs = typedMeeting(title: "Theirs", now: Date(), deviceID: "dev-99999999")
    setNotes(&theirs, text: "Hands off.", now: Date(), deviceID: "dev-99999999")
    try Data(renderNote(theirs).utf8).write(to: vault.appendingPathComponent("\(theirs.id).md"))
    let result = applyEdit(theirs.id, draft: nil, local: try tempVault(), vaultRoot: vault, deviceID: device, basesFile: bases(), type)
    #expect(result.note == nil && result.problem != nil)
    #expect(try notes(VaultReader(root: vault).read().meetings.first?.note) == "Hands off.")
}

// ===== The draft behind the editor =====

@MainActor private final class Saves {
    var texts: [String] = []
    var rev: Int64 = 1
    var fails = false
    func save(_ text: String) -> Int64? {
        guard !fails else { return nil }
        texts.append(text)
        rev += 1
        return rev
    }
}

@MainActor @Test func typingIsSavedOnceAfterAPause() async throws {
    let saves = Saves()
    let draft = NotesDraft(text: "", rev: 1, pause: .milliseconds(60)) { saves.save($0) }
    draft.text = "A"
    draft.text = "As"
    draft.text = "Ask"
    #expect(saves.texts.isEmpty)
    try await Task.sleep(for: .milliseconds(400))
    #expect(saves.texts == ["Ask"])
}

@MainActor @Test func leavingThePageSavesAtOnce() async {
    let saves = Saves()
    let draft = NotesDraft(text: "", rev: 1, pause: .seconds(60)) { saves.save($0) }
    draft.text = "Ask Sam."
    await draft.flush()
    #expect(saves.texts == ["Ask Sam."])
    await draft.flush()
    #expect(saves.texts == ["Ask Sam."], "nothing new, nothing saved")
}

@MainActor @Test func aFailedSaveKeepsTheWordsAndIsTriedAgain() async {
    let saves = Saves()
    let draft = NotesDraft(text: "", rev: 1, pause: .seconds(60)) { saves.save($0) }
    saves.fails = true
    draft.text = "Ask Sam."
    await draft.flush()
    #expect(draft.notSaved && draft.text == "Ask Sam.")
    saves.fails = false
    await draft.flush()
    #expect(!draft.notSaved && saves.texts == ["Ask Sam."])
}

@MainActor @Test(.timeLimit(.minutes(1))) func savesAskedForAtTheSameTimeAllEnd() async {
    let saves = Saves()
    let draft = NotesDraft(text: "", rev: 1, pause: .seconds(60)) { text in
        try? await Task.sleep(for: .milliseconds(50))
        return saves.save(text)
    }
    draft.text = "Ask Sam."
    async let one: Void = draft.flush()
    async let two: Void = draft.flush()
    async let three: Void = draft.flush()
    _ = await (one, two, three)
    #expect(saves.texts == ["Ask Sam."])
}

@Test func notesThatCouldNotBeSavedAreKeptForNextTime() {
    let store = UnsavedNotes(file: FileManager.default.temporaryDirectory.appendingPathComponent("unsaved-\(UUID().uuidString).json"))
    #expect(store.text("a", now: "Old.") == nil)
    store.keep("a", text: "Old. And new.", over: "Old.")
    #expect(store.text("a", now: "Old.") == "Old. And new.")
    #expect(store.text("a", now: "Theirs.") == "Theirs.\n\nOld. And new.", "changed elsewhere since: both are shown")
    store.drop("a")
    #expect(store.text("a", now: "Old.") == nil)
}

@MainActor @Test func whatIsKeptStandsOnTheLastSavedNotesAndGoesWhenUndone() async {
    let saves = Saves()
    var kept: [String] = []
    let draft = NotesDraft(text: "A", rev: 1, pause: .seconds(60), keep: { kept.append($0.map { "\($0.text) over \($0.over)" } ?? "nothing") }) { saves.save($0) }
    draft.text = "A B"
    await draft.flush()
    saves.fails = true
    draft.text = "A B C"
    await draft.flush()
    #expect(kept == ["nothing", "A B C over A B"])
    draft.text = "A B"
    await draft.flush()
    #expect(!draft.notSaved && kept.last == "nothing", "undoing the refused words settles it")
}

@MainActor @Test func comingBackBeforeTheSaveLandsGoesOnWithTheSameWords() async throws {
    let saves = Saves(), drafts = OpenDrafts()
    let make = { NotesDraft(text: "", rev: 1, pause: .seconds(60)) { text in
        try? await Task.sleep(for: .milliseconds(80))
        return saves.save(text)
    } }
    var page: NotesDraft? = drafts.draft("a", make: make)
    page?.text = "First."
    let leaving = Task { [page] in await page?.flush() }
    page = nil
    try await Task.sleep(for: .milliseconds(20))

    let back = drafts.draft("a", make: make)
    #expect(back.text == "First.", "not the older notes")
    #expect(drafts.draft("b", make: make).text.isEmpty, "another meeting is not touched")
    back.text += " Second."
    await back.flush()
    await leaving.value
    #expect(saves.texts.last == "First. Second.")
    #expect(back.settled && drafts.unsettled("a") == nil)
}

@Test func aMovedMeetingShowsItsNewWordsBeforeTheVaultIsReadAgain() {
    var old = typedMeeting(title: "Walk", now: Date(), deviceID: device)
    setNotes(&old, text: "Old.", now: Date(), deviceID: device)
    var new = old
    setNotes(&new, text: "New.", now: Date(), deviceID: device)
    let inVault = [VaultMeeting(note: old, folderID: "f", segments: [])], local = [VaultMeeting(note: new, folderID: nil, segments: [])]
    let shown = withNewer(inVault, from: local)
    #expect(notes(shown.first?.note) == "New." && shown.first?.folderID == "f", "the words are new, the folder stays")
    #expect(notes(withNewer(local, from: inVault).first?.note) == "New.", "an older copy never replaces a newer one")
}

@MainActor @Test func refusedNotesGoIntoTheRecordingThatContinuesTheMeeting() throws {
    let recorder = Recorder(testTranscribe: { _ in "We need benches." }, folder: try tempVault())
    recorder.carryOver("Bring the plan.", unsaved: "Bring the plan. And the map.")
    #expect(recorder.notes == "Bring the plan. And the map.")
    #expect(recorder.notesChanged, "so the recording, or closing it, saves them")
}

@MainActor @Test func aContinuedMeetingsNotesAreNotTyping() async throws {
    let recorder = Recorder(testTranscribe: { _ in "We need benches." }, folder: try tempVault())
    recorder.carryOver("Bring the plan.")
    #expect(!recorder.notesChanged)
    recorder.notes += " Also the map."
    #expect(recorder.notesChanged)
}

@MainActor @Test func aNewerCopyFromTheFileIsShownButNeverOverTypedWords() async {
    let saves = Saves()
    let draft = NotesDraft(text: "Old.", rev: 5, pause: .seconds(60)) { saves.save($0) }
    draft.take("Old.\n\nAn answer.", rev: 6)
    #expect(draft.text == "Old.\n\nAn answer.", "Add to note shows up")
    draft.take("Old.", rev: 5)
    #expect(draft.text == "Old.\n\nAn answer.", "a late read of an older copy is ignored")
    draft.text += " Mine."
    draft.take("From elsewhere.", rev: 9)
    #expect(draft.text == "Old.\n\nAn answer. Mine.", "words not saved yet are never replaced")
}

@MainActor @Test func notesTypedWhileRecordingAreSavedWithTheRecording() async throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("rec-\(UUID().uuidString)")
    let recorder = Recorder(testTranscribe: { _ in "We need benches." }, folder: folder)
    recorder.notes = "Ask Sam."
    recorder.testArrive([AudioPiece(start: 0, samples: [Float](repeating: 0, count: 16_000))])
    await recorder.stop()
    for _ in 0..<100 where recorder.phase != .done { try await Task.sleep(for: .milliseconds(20)) }
    #expect(recorder.phase == .done)
    let meeting = try #require(FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).first { $0.pathExtension == "md" })
    #expect(try notes(parseNote(Data(contentsOf: meeting))) == "Ask Sam.")
    #expect(recorder.notesText == "Ask Sam.")
}

// ===== Ticking a line of the notes =====

@MainActor @Test func aTickIsSavedInTheMeetingAndChangesOnlyThatBox() async throws {
    let local = try tempVault()
    var note = typedMeeting(title: "Walk", now: Date(), deviceID: device)
    note.body = "\n## Notes\n\n* [ ] me: call  \n* [ ] Lou: call\n"
    try Data(renderNote(note).utf8).write(to: local.appendingPathComponent("\(note.id).md"))
    let ok = await tickLine("Lou: call", 0, true, unsaved: { nil }) { change in
        applyEdit(note.id, draft: nil, local: local, vaultRoot: nil, deviceID: device, basesFile: bases(), change).note
    }
    #expect(ok)
    #expect(try VaultReader(root: local).read().meetings.first?.note.body == "\n## Notes\n\n* [ ] me: call  \n* [x] Lou: call\n")
}

@MainActor @Test func aTickNeverReplacesWordsStillBeingTyped() async {
    var saved: [String] = []
    let draft = NotesDraft(text: "- [ ] me: call", rev: 1, pause: .seconds(60)) { saved.append($0); return 2 }
    draft.text = "- [ ] me: call\nand more"
    let ok = await tickLine("me: call", 0, true, unsaved: { draft }) { _ in Issue.record("the file is older than what is typed"); return nil }
    #expect(ok && draft.text == "- [x] me: call\nand more" && saved == [draft.text])
    #expect(await !tickLine("gone", 0, true, unsaved: { draft }) { _ in nil })
}

@MainActor @Test func aTickThatCannotBeSavedSaysSo() async {
    #expect(await !tickLine("me: call", 0, true, unsaved: { nil }) { _ in nil })
    // Typing that began while the tick was being saved gets it too
    let draft = NotesDraft(text: "- [ ] me: call", rev: 1, pause: .seconds(60)) { _ in 3 }
    var typing: NotesDraft?
    let ok = await tickLine("me: call", 0, true, unsaved: { typing }) { change in
        var note = typedMeeting(title: "Walk", now: Date(), deviceID: device)
        setNotes(&note, text: "- [ ] me: call", now: Date(), deviceID: device)
        change(&note)
        draft.text += " Lou"
        draft.text = "- [ ] me: call\nnew"
        typing = draft
        return note
    }
    #expect(ok && draft.text == "- [x] me: call\nnew")
}
