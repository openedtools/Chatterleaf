// Titles and folders set from another device (spec F-SYNC-5), and where the folder is. All made up.

import Foundation
import Testing
@testable import Quire
import RecordingKit
import VaultKit

private let me = "dev-0000bbbb"
private let pc = "dev-0000aaaa"

private func library(_ name: String) throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    let now = timestampString(Date())
    try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: now, createdBy: pc)).utf8)
        .write(to: url.appendingPathComponent("quire-format.json"))
    return url
}

private struct Phone {
    let local: URL
    let vault: URL
    let bases = FileManager.default.temporaryDirectory.appendingPathComponent("bases-\(UUID().uuidString).json")
    let folders = PendingFolders(defaults: UserDefaults(suiteName: "sync-\(UUID().uuidString)")!)

    @discardableResult func run() -> HousekeepingResult {
        housekeep(local: local, vaultRoot: vault, vaultChosen: true, now: Date(), latestSeen: nil, confirmed: [], deviceID: me, basesFile: bases, folders: folders)
    }
    func edit(_ id: String, _ change: @escaping (inout Note) -> Void) -> (note: Note?, problem: String?) {
        applyEdit(id, draft: nil, local: local, vaultRoot: vault, deviceID: me, basesFile: bases, change)
    }
    func read(_ id: String) throws -> VaultMeeting { try #require(try VaultReader(root: vault).read().meetings.first { $0.id == id }) }
}

private func phoneWithAMeeting() throws -> (Phone, String) {
    let phone = Phone(local: try library("local"), vault: try library("vault"))
    var s = RecordingSession(folder: phone.local, title: "Bench vote", started: Date().addingTimeInterval(-120), deviceID: me, transcriptOnly: true)
    try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
    try s.finish(at: Date().addingTimeInterval(-60), duration: 60)
    #expect(phone.run().moved == 1)
    return (phone, s.id)
}

@Test func thePhonesOwnFilesFollowARenameAndMoveMadeElsewhere() throws {
    let (phone, id) = try phoneWithAMeeting()
    let writer = VaultWriter(root: phone.vault)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: Date())
    try writer.file(id, title: "Benches, agreed", folder: folder.id, deviceID: pc, now: Date())
    phone.run()
    let file = phone.vault.appendingPathComponent("Garden Club/\(id).md")
    #expect(try parseNote(try Data(contentsOf: file)).title == "Benches, agreed")
    #expect(!FileManager.default.fileExists(atPath: phone.vault.appendingPathComponent("\(id).md").path))
    // And then nothing more is written
    let settled = try Data(contentsOf: file)
    phone.run()
    #expect(try Data(contentsOf: file) == settled)
    #expect(try VaultReader(root: phone.vault).read().devices[me] == deviceName)
}

@Test func aNameGivenHereAfterOneGivenElsewhereWins() throws {
    let (phone, id) = try phoneWithAMeeting()
    try VaultWriter(root: phone.vault).file(id, title: "From the desk", folder: nil, deviceID: pc, now: Date())
    // Typing notes shows the name set elsewhere and does not undo it
    let typed = phone.edit(id) { setNotes(&$0, text: "Oak, not pine.", now: Date(), deviceID: me) }
    #expect(typed.problem == nil && typed.note?.title == "From the desk")
    #expect(try phone.read(id).note.title == "From the desk")
    // An automatic name never replaces it; a typed one does, for every device
    _ = phone.edit(id) { setTitle(&$0, title: "Guess", onlyIfDefault: true, now: Date(), deviceID: me) }
    #expect(try phone.read(id).note.title == "From the desk")
    _ = phone.edit(id) { setTitle(&$0, title: "From the phone", onlyIfDefault: false, now: Date(), deviceID: me) }
    #expect(VaultWriter(root: phone.vault).filing(of: id)?.title == "From the phone")
    #expect(try phone.read(id).note.title == "From the phone")
}

@Test func theFoldersPlaceIsSaidInPlainWords() {
    #expect(placeName("/private/var/mobile/Library/Mobile Documents/com~apple~CloudDocs/Chatterleaf", device: "iPhone") == "iCloud Drive › Chatterleaf")
    #expect(placeName("/private/var/mobile/Library/Mobile Documents/iCloud~md~obsidian/Documents/Notes/Chatterleaf", device: "iPhone") == "iCloud Drive › Obsidian › Notes › Chatterleaf")
    #expect(placeName("/private/var/mobile/Library/Mobile Documents/iCloud~com~openedtools~notes/Documents", device: "iPhone") == "iCloud Drive › Chatterleaf")
    #expect(placeName("/private/var/mobile/Containers/Data/Application/0A1B/Documents/Notes/Chatterleaf", device: "iPhone") == "On My iPhone › Notes › Chatterleaf")
    #expect(editThere("Mac") == "Recorded on your Mac. Edit it there.")
    #expect(editThere("another device") == "Recorded on another device. Edit it there.")
}

@Test @MainActor func anEmptyFolderCanBecomeALibraryAndNothingElseCan() throws {
    let empty = FileManager.default.temporaryDirectory.appendingPathComponent("empty-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: empty, withIntermediateDirectories: true)
    #expect(VaultStore.isEmptyFolder(empty) && VaultStore.startLibrary(in: empty))
    #expect(try VaultReader(root: empty).read().meetings.isEmpty, "it reads as a library")
    #expect(!VaultStore.isEmptyFolder(empty) && !VaultStore.startLibrary(in: empty), "never over an existing one")
    // A file iCloud has not brought down yet means the folder is in use
    let arriving = FileManager.default.temporaryDirectory.appendingPathComponent("arriving-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: arriving, withIntermediateDirectories: true)
    try Data().write(to: arriving.appendingPathComponent(".quire-format.json.icloud"))
    #expect(!VaultStore.isEmptyFolder(arriving) && !VaultStore.startLibrary(in: arriving))
}

/// Every file under `root` whose name holds `id`, but for the deletion mark
private func traces(of id: String, in root: URL) -> [String] {
    (FileManager.default.enumerator(atPath: root.path)?.compactMap { $0 as? String } ?? []).filter { $0.contains(id) && !$0.hasPrefix("_trash") }
}

@Test func deletingAMeetingLeavesOnlyTheMark() throws {
    let (phone, id) = try phoneWithAMeeting()
    try Data("audio".utf8).write(to: phone.local.appendingPathComponent("\(id).m4a"))
    try VaultWriter(root: phone.vault).file(id, title: "Benches", folder: nil, deviceID: pc, now: Date())
    var other = RecordingSession(folder: phone.local, title: "Tap", started: Date().addingTimeInterval(-120), deviceID: me, transcriptOnly: true)
    try other.add(text: "Fix the tap.", start: 0.5, end: 2.5)
    try other.finish(at: Date().addingTimeInterval(-60), duration: 60)
    phone.run()

    #expect(removeMeeting(id, local: phone.local, vaultRoot: phone.vault, vaultChosen: true, deviceID: me, basesFile: phone.bases, now: Date()) == nil)
    #expect(traces(of: id, in: phone.local).isEmpty && traces(of: id, in: phone.vault).isEmpty)
    #expect(FileManager.default.fileExists(atPath: phone.vault.appendingPathComponent("_trash/\(id)/_deleted.json").path))
    phone.run()
    #expect(try VaultReader(root: phone.vault).read().meetings.map(\.id) == [other.id], "the other meeting is untouched, and nothing comes back")
}

@Test func aMeetingIsNotDeletedWhenItsFolderIsAwayOrItIsAnothers() throws {
    let (phone, id) = try phoneWithAMeeting()
    #expect(removeMeeting(id, local: phone.local, vaultRoot: nil, vaultChosen: true, deviceID: me, basesFile: phone.bases, now: Date()) != nil)
    #expect(removeMeeting(id, local: phone.local, vaultRoot: phone.vault, vaultChosen: true, deviceID: pc, basesFile: phone.bases, now: Date()) != nil)
    #expect(try phone.read(id).note.title == "Bench vote")
}

@Test func aMeetingOnlyOnThisPhoneIsDeleted() throws {
    let local = try library("local")
    var s = RecordingSession(folder: local, title: "Bench vote", started: Date().addingTimeInterval(-120), deviceID: me, transcriptOnly: true)
    try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
    try s.finish(at: Date().addingTimeInterval(-60), duration: 60)
    let bases = FileManager.default.temporaryDirectory.appendingPathComponent("bases-\(UUID().uuidString).json")
    #expect(removeMeeting(s.id, local: local, vaultRoot: nil, vaultChosen: false, deviceID: me, basesFile: bases, now: Date()) == nil)
    #expect(traces(of: s.id, in: local).isEmpty)
}

@Test func aMeetingIsSharedAsTextWithOnlyWhatItHas() throws {
    var note = typedMeeting(title: "Bench vote", now: Date(), deviceID: me)
    #expect(shareText(note, date: "Today", transcript: "") == "Bench vote\nToday")
    setNotes(&note, text: "Ask about paint.", now: Date(), deviceID: me)
    #expect(shareText(note, date: "Today", transcript: "Two more benches.") == "Bench vote\nToday\n\nNOTES\nAsk about paint.\n\nTRANSCRIPT\nTwo more benches.")
}

@Test func aDeletionCutShortIsFinishedAndTheMeetingDoesNotComeBack() throws {
    let (phone, id) = try phoneWithAMeeting()
    let note = try Data(contentsOf: phone.vault.appendingPathComponent(try #require(VaultWriter(root: phone.vault).find(id))))
    // Ended right after the mark, with a copy and its audio still in the app's own folder
    let trash = phone.vault.appendingPathComponent("_trash/\(id)")
    try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
    try Data(renderTombstone(id: id, deviceID: me, at: "2026-12-15T10:00:00.000Z").utf8).write(to: trash.appendingPathComponent("_deleted.json"))
    try note.write(to: phone.local.appendingPathComponent("\(id).md"))
    try Data("audio".utf8).write(to: phone.local.appendingPathComponent("\(id).m4a"))
    #expect(try VaultReader(root: phone.vault).read().meetings.isEmpty, "hidden at once")
    phone.run()
    #expect(traces(of: id, in: phone.local).isEmpty && traces(of: id, in: phone.vault).isEmpty)
}

@MainActor @Test func notesOfADeletedMeetingAreNeitherSavedNorKept() async {
    var (saves, kept) = (0, 0)
    let draft = NotesDraft(text: "", rev: 1, pause: .milliseconds(1), keep: { if $0 != nil { kept += 1 } }) { _ in saves += 1; return nil }
    draft.discard()
    draft.text = "Still typing"
    await draft.flush()
    #expect(saves == 0 && kept == 0)
}
