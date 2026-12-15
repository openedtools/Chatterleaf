// My notes on iPad, and meetings typed before (or without) a recording (spec-ipad.md F-PAD-7 to
// 10). All content is made up.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private let device = "dev-0a1b2c3d"
private let start = Date(timeIntervalSince1970: 1_790_000_000)
private func folder() -> URL { FileManager.default.temporaryDirectory.appendingPathComponent("typed-\(UUID().uuidString)") }
private func saved(_ session: RecordingSession) throws -> Note { try parseNote(try Data(contentsOf: session.noteURL)) }

@Test func typedNotesAreReadBackAsTyped() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    #expect(setNotes(&note, text: "Ask Sam.\n\n- gate\n- tap", now: start, deviceID: device))
    #expect(bodySections(note.body).notes == "Ask Sam.\n\n- gate\n- tap")
    #expect(note.body == "\n## Notes\n\nAsk Sam.\n\n- gate\n- tap\n")
}

@Test func theSummaryKeepsEveryByteWhenNotesChange() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    note.body = "\n## Summary\n\n**Decided:**  two benches\n\n## Notes\n\nOld.\n"
    #expect(setNotes(&note, text: "New.", now: start, deviceID: device))
    #expect(note.body == "\n## Summary\n\n**Decided:**  two benches\n\n## Notes\n\nNew.\n")
}

@Test func notesAreAddedUnderASummaryThatHadNone() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    note.body = "\n## Summary\n\nTwo benches.\n"
    setNotes(&note, text: "Mine.", now: start, deviceID: device)
    #expect(bodySections(note.body).summary == "Two benches.")
    #expect(bodySections(note.body).notes == "Mine.")
}

@Test func clearingTheNotesLeavesTheSummary() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    note.body = "\n## Summary\n\nTwo benches.\n\n## Notes\n\nOld.\n"
    setNotes(&note, text: "  \n", now: start, deviceID: device)
    #expect(bodySections(note.body).notes == nil)
    #expect(bodySections(note.body).summary == "Two benches.")
}

@Test func aHeadingTypedInTheNotesNeverBecomesTheSummary() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    setNotes(&note, text: "## Summary\nnot the real one", now: start, deviceID: device)
    #expect(bodySections(note.body).summary == nil)
    #expect(bodySections(note.body).notes?.contains("not the real one") == true)
}

@Test func anEditChangesTheRevisionAndNoEditDoesNot() {
    var note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    setNotes(&note, text: "One.", now: start, deviceID: device)
    let rev = note.rev
    #expect(!setNotes(&note, text: "One.\n", now: start, deviceID: device), "only a line break at the end: nothing to save")
    #expect(note.rev == rev)
    #expect(setNotes(&note, text: "Two.", now: start.addingTimeInterval(5), deviceID: device))
    #expect(note.rev == rev + 1)
    #expect(note.updated == "2026-09-21T14:13:25.000Z")
}

@Test func aTypedMeetingIsAValidNoteWithNoRecording() throws {
    let note = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    let back = try parseNote(Data(renderNote(note).utf8))
    #expect(back.source == "typed" && back.started == nil && back.ended == nil && back.durationS == nil)
    #expect(back.mode == "transcript_only" && back.audio.state == "none")
    #expect(back.transcript == nil && back.created == "2026-09-21T14:13:20.000Z")
}

@Test func recordingFromATypedMeetingFillsThatSameMeeting() throws {
    var typed = typedMeeting(title: "Garden walk", now: start, deviceID: device)
    setNotes(&typed, text: "Ask Sam.", now: start, deviceID: device)
    let later = start.addingTimeInterval(600)
    var session = RecordingSession(recordingInto: typed, folder: folder(), deviceID: device, transcriptOnly: false, retention: .d7, now: later)
    #expect(session.id == typed.id)
    try session.add(text: "We need more benches.", start: 1, end: 3)
    try session.finish(at: later.addingTimeInterval(60), duration: 60)

    let note = try saved(session)
    #expect(note.id == typed.id && note.title == "Garden walk" && note.created == typed.created)
    #expect(note.source == "recorded" && note.mode == "audio" && note.audio.state == "present")
    #expect(note.started == "2026-09-21T14:23:20.000Z" && note.durationS == 60)
    #expect(note.audio.expires == "2026-09-28T14:24:20.000Z", "kept seven days from the end")
    #expect(note.transcript?.segments == 1)
    #expect(bodySections(note.body).notes == "Ask Sam.")
    #expect(note.rev > typed.rev)
    #expect(RecordingSession.continuedParts(of: note).isEmpty, "a first recording is not a continued one")
}

@Test func notesTypedDuringARecordingAreSavedWithItAndBookmarksFollowThem() throws {
    var session = RecordingSession(folder: folder(), title: "Walk", started: start, deviceID: device, transcriptOnly: true)
    try session.bookmark(at: 5)
    try session.setNotes("Ask Sam.")
    try session.add(text: "We need more benches.", start: 6, end: 8)
    #expect(try saved(session).body == "\n## Notes\n\nAsk Sam.\n\n- Bookmark at 00:05\n")
    try session.setNotes("Ask Sam about the gate.")
    #expect(try saved(session).body == "\n## Notes\n\nAsk Sam about the gate.\n\n- Bookmark at 00:05\n", "replaced, not added twice")
}

@Test func notesTypedWhileContinuingReplaceTheOldOnesAndKeepTheSummary() throws {
    var first = RecordingSession(folder: folder(), title: "Walk", started: start, deviceID: device, transcriptOnly: true)
    try first.add(text: "One.", start: 0, end: 2)
    try first.finish(at: start.addingTimeInterval(10), duration: 10)
    var note = try saved(first)
    setSummary(&note, markdown: "Two benches.", model: "test", now: start, deviceID: device)
    setNotes(&note, text: "Old.", now: start, deviceID: device)
    var again = RecordingSession(resuming: note, segments: first.segments, folder: folder(), deviceID: device, now: start.addingTimeInterval(100))
    try again.setNotes("Old.\nAnd new.")
    let back = try saved(again)
    #expect(bodySections(back.body).notes == "Old.\nAnd new.")
    #expect(bodySections(back.body).summary == "Two benches.")
}
