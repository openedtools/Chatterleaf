// Phase AC: every audio file on this iPhone can be found and transcribed again, also one whose
// meeting is gone or whose recording iOS ended, and nothing already there is changed.

import AVFoundation
import Foundation
import RecordingKit
import Synchronization
import Testing
import VaultKit
@testable import Quire

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("quire-saved-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func choices() -> PendingFolders { PendingFolders(defaults: UserDefaults(suiteName: "quire-saved-\(UUID().uuidString)")!) }

/// Sound that stops and starts like speech: two seconds on, one second off
private func writeSpeech(_ seconds: Int, to url: URL) throws {
    let file = try RecordingAudio.makeFile(at: url)
    for s in 0..<seconds {
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 16_000)!
        buffer.frameLength = 16_000
        for i in 0..<16_000 { buffer.floatChannelData![0][i] = s % 3 < 2 ? Float(sin(Double(i) * 0.17)) * 0.2 : 0 }
        try file.write(from: buffer)
    }
}

private func note(_ id: String, in folder: URL) throws -> Note { try parseNote(Data(contentsOf: folder.appendingPathComponent("\(id).md"))) }

@Test func everyAudioFileIsListedAlsoOnesNoMeetingKnows() throws {
    let local = scratch()
    let older = newULID(at: Date(timeIntervalSince1970: 1_800_000_000)), newer = newULID(at: Date(timeIntervalSince1970: 1_800_009_000))
    try writeSpeech(6, to: local.appendingPathComponent("\(older).aac"))
    // A continued part iOS ended before it was joined to its meeting's audio
    try writeSpeech(9, to: local.appendingPathComponent("\(newer).part.aac"))
    try Data("x".utf8).write(to: local.appendingPathComponent("\(newer).md"))
    try Data("x".utf8).write(to: local.appendingPathComponent("holiday.aac"))
    let found = savedAudio(in: local)
    #expect(found.count == 2)
    let whole = try #require(found.first { !$0.isPart }), part = try #require(found.first { $0.isPart })
    #expect(whole.meetingID == older && part.meetingID == newer)
    #expect(abs(whole.seconds - 6) < 0.5 && abs(part.seconds - 9) < 0.5)
    #expect(abs(whole.began.timeIntervalSince1970 - 1_800_000_000) < 1, "a recording's ID holds when it began")
}

@Test func aLongFileIsTranscribedToItsEndIntoANewMeeting() async throws {
    let local = scratch()
    let id = newULID(at: Date(timeIntervalSince1970: 1_800_000_000))
    let url = local.appendingPathComponent("\(id).aac")
    try writeSpeech(90, to: url)
    let before = try Data(contentsOf: url)
    try Data("the note already there".utf8).write(to: local.appendingPathComponent("\(id).md"))
    let audio = try #require(savedAudio(in: local).first)
    let seen = Mutex<[Double]>([])
    let folders = choices()
    let result = try await transcribeSaved(audio, title: "Pond plan", folderID: "folder", local: local, folders: folders, deviceID: "dev-0a1b2c3d", transcribe: { _ in "words" }, progress: { p in seen.withLock { $0.append(p) } })
    #expect(result.id != id)
    #expect(result.missed == 0)
    let meeting = try note(result.id, in: local)
    #expect(meeting.title == "Pond plan" && meeting.mode == "transcript_only")
    #expect(abs((meeting.durationS ?? 0) - 90) <= 1)
    #expect((meeting.transcript?.segments ?? 0) > 20, "a line for each stretch of speech, to the end")
    #expect(folders.get(result.id) == "folder")
    #expect(!InProgress.contains(result.id))
    #expect(seen.withLock { $0.last ?? 0 } > 0.9)
    #expect(try Data(contentsOf: url) == before, "the audio is only read")
    #expect(try String(contentsOf: local.appendingPathComponent("\(id).md"), encoding: .utf8) == "the note already there")
}

@Test func aFileCutOffInTheMiddleGivesWhatItHolds() async throws {
    let local = scratch()
    let url = local.appendingPathComponent("\(newULID(at: Date())).aac")
    try writeSpeech(60, to: url)
    let data = try Data(contentsOf: url)
    try data.prefix(data.count / 2 + 7).write(to: url)
    let audio = try #require(savedAudio(in: local).first)
    let result = try await transcribeSaved(audio, title: "Cut", folderID: nil, local: local, folders: choices(), deviceID: "dev-0a1b2c3d", transcribe: { _ in "words" }, progress: { _ in })
    let meeting = try note(result.id, in: local)
    #expect((meeting.durationS ?? 0) > 20)
    #expect((meeting.transcript?.segments ?? 0) > 6)
}

@Test func soundAfterADamagedSpotIsStillFound() async throws {
    let local = scratch()
    let whole = local.appendingPathComponent("whole.aac"), url = local.appendingPathComponent("\(newULID(at: Date())).aac")
    try writeSpeech(60, to: whole)
    let good = try Data(contentsOf: whole)
    // Cut off inside a frame when iOS ended the app, then a later part joined on
    try (good.prefix(good.count / 2 + 7) + good).write(to: url)
    let joined = try #require(savedAudio(in: local).first)
    let expected = AdtsScan(good.prefix(good.count / 2 + 7)).seconds + AdtsScan(good).seconds
    #expect(expected > 80 && abs(joined.seconds - expected) < 0.2)
    let again = try await transcribeSaved(joined, title: "Joined", folderID: nil, local: local, folders: choices(), deviceID: "dev-0a1b2c3d", transcribe: { _ in "words" }, progress: { _ in })
    #expect(abs(Double(try note(again.id, in: local).durationS ?? 0) - expected) < 1.5)
    // Rubbish in the middle
    var hurt = good
    for i in 0..<4096 { hurt[good.count / 2 + i] = UInt8(truncatingIfNeeded: i &* 73) }
    try hurt.write(to: url)
    #expect(audioLength(url) > 50)
}

@Test func aPartIsSetAsideRatherThanWrittenOver() throws {
    let local = scratch()
    let id = newULID(at: Date())
    let part = local.appendingPathComponent("\(id).part.aac")
    for _ in 0..<2 {
        try writeSpeech(6, to: part)
        try Recorder.setAside(part)
    }
    #expect(!FileManager.default.fileExists(atPath: part.path))
    let found = savedAudio(in: local)
    #expect(found.count == 2 && found.allSatisfy { $0.isPart && $0.meetingID == id && $0.seconds > 5 })
    try Recorder.setAside(part)
}

private struct Refused: Error {}

@Test func piecesThatFailAreCountedAndAFileWithNoWordsLeavesNoMeeting() async throws {
    let local = scratch()
    try writeSpeech(30, to: local.appendingPathComponent("\(newULID(at: Date())).aac"))
    let audio = try #require(savedAudio(in: local).first)
    let calls = Mutex(0)
    // The second piece and its retry are refused
    let some = try await transcribeSaved(audio, title: "Some", folderID: nil, local: local, folders: choices(), deviceID: "dev-0a1b2c3d", transcribe: { _ in
        let n = calls.withLock { $0 += 1; return $0 }
        if n == 2 || n == 3 { throw Refused() }
        return "words"
    }, progress: { _ in })
    #expect(some.missed > 1 && some.missed < 5)
    let notes = { try FileManager.default.contentsOfDirectory(atPath: local.path).filter { $0.hasSuffix(".md") }.count }
    let count = try notes()
    await #expect(throws: SavedAudioError.self) {
        _ = try await transcribeSaved(audio, title: "None", folderID: nil, local: local, folders: choices(), deviceID: "dev-0a1b2c3d", transcribe: { _ in throw Refused() }, progress: { _ in })
    }
    #expect(try notes() == count, "nothing empty is left behind")
}

@Test func theReportSaysWhatIsSavedAndNoWords() throws {
    let local = scratch()
    var session = RecordingSession(folder: local, title: "Secret pond", started: Date(), deviceID: "dev-0a1b2c3d", transcriptOnly: false)
    try session.add(text: "Hidden words", start: 1, end: 4)
    try writeSpeech(12, to: session.audioURL!)
    let meeting = VaultMeeting(note: try note(session.id, in: local), folderID: nil, segments: session.segments)
    let text = storageReport(local: local, meetings: [meeting])
    #expect(text.contains("audio length=00:1") && text.contains("lines=1"))
    #expect(!text.contains("Secret") && !text.contains("Hidden"))
}
