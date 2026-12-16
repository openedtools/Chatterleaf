// Correcting a saved transcript (the desktop's PL5 and PW2): what a replace changes, and that the
// files in the vault stay whole and only this device's own are written.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private let device = "dev-0a1b2c3d"

private func tempDir(_ name: String) throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func vault() throws -> URL {
    let root = try tempDir("vault"), now = timestampString(Date())
    let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: now, createdBy: "dev-desktop1")
    try Data(renderMarker(marker).utf8).write(to: root.appendingPathComponent("quire-format.json"))
    return root
}

private func recording() throws -> RecordingSession {
    var session = RecordingSession(folder: try tempDir("local"), title: "Bench vote", started: Date(timeIntervalSince1970: 1_790_000_000), deviceID: device, transcriptOnly: true, retention: .d7)
    try session.add(text: "We need two more benchs.", start: 0.2, end: 2)
    try session.add(text: "Benchs by the pond.", start: 3, end: 5)
    try session.finish(at: Date(timeIntervalSince1970: 1_790_000_060), duration: 60)
    return session
}

private func sidecars(_ dir: URL) throws -> [String] {
    try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasSuffix(".transcript.json") }
}

private func fix(_ segments: inout [Segment]) {
    for i in segments.indices { segments[i].text = replaceWords(in: segments[i].text, find: "benchs", with: "benches") }
}

@Test func aReplaceFollowsItsOptions() {
    #expect(replaceWords(in: "Ann told Anna, ann.", find: "Ann", with: "Beth") == "Beth told Anna, Beth.")
    #expect(replaceWords(in: "Ann told Anna, ann.", find: "Ann", with: "Beth", options: .init(matchCase: true)) == "Beth told Anna, ann.")
    #expect(replaceWords(in: "Ann told Anna", find: "Ann", with: "Beth", options: .init(wholeWord: false)) == "Beth told Betha")
    #expect(replaceWords(in: "We use C++ here", find: "C++", with: "$1\\") == "We use $1\\ here", "nothing typed is read as a pattern")
    #expect(replaceWords(in: "café au lait", find: "caf", with: "x") == "café au lait")
    #expect(replaceWords(in: "same", find: "  ", with: "x") == "same")
}

@Test func takingWordsOutLeavesNoGapAndNeverAnEmptyLine() {
    #expect(replaceWords(in: "So, um, we agreed um.", find: "um", with: "") == "So, we agreed.")
    #expect(replaceWords(in: "We um agreed", find: "um", with: "") == "We agreed")
    #expect(replaceWords(in: "Um, yes, um. Good", find: "um", with: "") == "yes. Good")
    // Only the place it leaves is tidied, never the rest of the line
    #expect(replaceWords(in: "Um it costs .50 each", find: "um", with: "") == "it costs .50 each")
    #expect(replaceWords(in: "We um use .NET  now", find: "um", with: "") == "We use .NET  now")
    #expect(replaceWords(in: "Well um, vraiment ? Oui !", find: "um", with: "") == "Well, vraiment ? Oui !")
    #expect(replaceWords(in: "...and um um then", find: "um", with: "") == "...and then")
    #expect(replaceWords(in: "Um.", find: "um", with: "") == "Um.")
}

@Test func lineTextsApplyByIDAndNeverEmptyALine() {
    var s = [Segment(id: "a", start: 0, end: 1, speaker: 1, text: "one"), Segment(id: "b", start: 1, end: 2, speaker: nil, text: "two")]
    applyLineTexts(["a": " first\nline ", "b": "  ", "gone": "x"], to: &s)
    #expect(s.map(\.text) == ["first line", "two"])
    #expect(s[0].speaker == 1)
}

@Test func aCorrectionInTheAppsOwnFolderReplacesTheTranscriptFile() throws {
    let session = try recording()
    let dir = session.noteURL.deletingLastPathComponent()
    let before = try parseNote(Data(contentsOf: session.noteURL))
    let done = try #require(try updateLocalTranscript(note: session.noteURL, now: Date(), deviceID: device, change: fix))
    #expect(done.segments.map(\.text) == ["We need two more benches.", "benches by the pond."])
    #expect(done.note.rev == before.rev + 1)
    #expect(try sidecars(dir) == [done.note.transcript?.file], "the old file is gone, the new one is there")
    #expect(try updateLocalTranscript(note: session.noteURL, now: Date(), deviceID: device, change: fix) == nil, "nothing left to change")
}

@Test func aCorrectionInTheVaultIsReadByEveryDevice() throws {
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    let base = try writer.moveIn(note: session.noteURL, folderID: nil)
    let done = try #require(try writer.updateTranscript(base, now: Date(), deviceID: device, change: fix))
    let meeting = try #require(try VaultReader(root: root).read().meetings.first)
    #expect(meeting.segments?.map(\.text) == ["We need two more benches.", "benches by the pond."])
    #expect(meeting.note == done.note)
    // The old file stays for devices the new one has not reached, and goes when asked later
    #expect(try sidecars(root).count == 2)
    let old = try #require(done.old)
    #expect(writer.removeUnused(transcript: old))
    #expect(try sidecars(root) == [done.note.transcript?.file])
    #expect(writer.removeUnused(transcript: try #require(done.note.transcript?.file)))
    #expect(try sidecars(root).count == 1, "one in use is never taken")
    // And again, over what it just wrote
    let again = try writer.updateTranscript(done.base, now: Date(), deviceID: device) { $0[0].text = "Once more." }
    #expect(again?.note.rev == done.note.rev + 1)
}

@Test func aMeetingChangedElsewhereIsLeftAlone() throws {
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    let base = try writer.moveIn(note: session.noteURL, folderID: nil)
    let url = root.appendingPathComponent(base.path)
    let theirs = try String(contentsOf: url, encoding: .utf8) + "\nTheirs\n"
    try Data(theirs.utf8).write(to: url)
    let files = try sidecars(root)
    #expect(throws: VaultWriteError.changedElsewhere) { try writer.updateTranscript(base, now: Date(), deviceID: device, change: fix) }
    #expect(try String(contentsOf: url, encoding: .utf8) == theirs)
    #expect(try sidecars(root) == files)
}

@Test func aTranscriptStillSyncingIsNotChanged() throws {
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    let base = try writer.moveIn(note: session.noteURL, folderID: nil)
    try FileManager.default.removeItem(at: root.appendingPathComponent(try sidecars(root)[0]))
    let note = try Data(contentsOf: root.appendingPathComponent(base.path))
    #expect(throws: VaultWriteError.sidecarMissing) { try writer.updateTranscript(base, now: Date(), deviceID: device, change: fix) }
    #expect(try Data(contentsOf: root.appendingPathComponent(base.path)) == note)
}

@Test func everyVersionFollowsAMoveOrADeletion() throws {
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    let base = try writer.moveIn(note: session.noteURL, folderID: nil)
    let done = try #require(try writer.updateTranscript(base, now: Date(), deviceID: device, change: fix))
    let folder = try writer.createFolder(named: "Garden Club", deviceID: device, now: Date())
    let moved = try writer.moveNote(done.base, toFolder: folder.id)
    #expect(try sidecars(root).isEmpty)
    _ = try writer.updateTranscript(moved, now: Date(), deviceID: device) { $0[0].text = "Again." }
    writer.finishDeletion(session.id, deviceID: device)
    #expect(try sidecars(root.appendingPathComponent("Garden Club")).isEmpty, "a deleted meeting leaves no transcript")
}

@Test func beingEndedInTheMiddleNeverLocksTheMeeting() throws {
    struct Crash: Error {}
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    var kept = try writer.moveIn(note: session.noteURL, folderID: nil)
    // Ended right after the note was written: only what was kept before it is known
    var calls = 0
    #expect(throws: Crash.self) {
        try writer.updateTranscript(kept, now: Date(), deviceID: device, record: {
            calls += 1
            if calls == 2 { throw Crash() }
            kept = $0
        }, change: fix)
    }
    let again = try #require(try writer.updateTranscript(kept, now: Date(), deviceID: device) { $0[0].text = "Still mine." })
    #expect(again.segments.map(\.text) == ["Still mine.", "benches by the pond."])
    // Ended before the note was written: the old one is still known
    var early = again.base
    #expect(throws: Crash.self) {
        try writer.update(early, record: { early = $0; throw Crash() }) { setNotes(&$0, text: "Ask Sam.", now: Date(), deviceID: device) }
    }
    #expect(try writer.update(early) { setNotes(&$0, text: "Ask Sam.", now: Date(), deviceID: device) }.rev == again.note.rev + 1)
}

@Test func aCrashBeforeTheBaseIsKeptLeavesAWholeMeeting() throws {
    struct Crash: Error {}
    let root = try vault(), session = try recording(), writer = VaultWriter(root: root)
    let base = try writer.moveIn(note: session.noteURL, folderID: nil)
    #expect(throws: Crash.self) { try writer.updateTranscript(base, now: Date(), deviceID: device, record: { if $0.next == nil { throw Crash() } }, change: fix) }
    let meeting = try #require(try VaultReader(root: root).read().meetings.first)
    #expect(meeting.segments?.last?.text == "benches by the pond.")
}
