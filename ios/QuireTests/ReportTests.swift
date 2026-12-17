// Phase W, W8: the recording report, the microphone watchdog, and a recording the app never got
// to finish taking its length from the saved audio. The report holds times and the phone's
// health, never meeting text.

import AVFoundation
import Foundation
import RecordingKit
import Testing
import VaultKit
@testable import Quire

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("quire-report-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

@Test @MainActor func theReportKeepsTimesAndEventsAndNoMeetingText() throws {
    let dir = scratch()
    let diary = RecordingDiary(directory: dir, started: Date(timeIntervalSince1970: 1_800_000_000))
    diary.note("start", "sample-rate=48000 mode=audio", elapsed: 0)
    diary.note("heartbeat", "timeline=30s mem=120MB headroom=900MB heat=nominal app=background", elapsed: 30.2)
    diary.note("stop", "The recording stopped because the microphone changed", elapsed: 2130)
    let text = try String(contentsOf: RecordingDiary.reports(in: dir)[0], encoding: .utf8)
    #expect(text.contains("+00:00 ") && text.contains("+00:30 ") && text.contains("+35:30 "))
    #expect(text.contains("heartbeat timeline=30s mem=120MB headroom=900MB heat=nominal app=background"))
    #expect(text.split(separator: "\n").count == 4, "a header and three lines")
    #expect(RecordingDiary.line(elapsed: 3725, now: Date(), kind: "end", detail: "").hasPrefix("+1:02:05 ["))
}

@Test @MainActor func onlyTheLastFewReportsAreKept() {
    let dir = scratch()
    for i in 0..<9 {
        _ = RecordingDiary(directory: dir, started: Date(timeIntervalSince1970: 1_800_000_000 + Double(i) * 3600), keeping: 4)
    }
    #expect(RecordingDiary.reports(in: dir).count == 4)
    #expect(RecordingDiary.reports(in: dir).first?.lastPathComponent.hasPrefix("recording-") == true)
}

@Test @MainActor func aReportWithNoEndLineIsClosedOnTheNextLaunchOnce() throws {
    let dir = scratch()
    let diary = RecordingDiary(directory: dir, started: Date(timeIntervalSince1970: 1_800_000_000))
    diary.note("heartbeat", "timeline=2400s", elapsed: 2400)
    RecordingDiary.closeStale(in: dir, now: Date())
    RecordingDiary.closeStale(in: dir, now: Date())
    let text = try String(contentsOf: RecordingDiary.reports(in: dir)[0], encoding: .utf8)
    #expect(text.components(separatedBy: RecordingDiary.lostKind).count == 2, "said once, not each launch")
    #expect(text.contains("the last line above is the last thing it knew"))
}

@Test @MainActor func aReportThatEndedItsOwnWayIsLeftAlone() throws {
    let dir = scratch()
    let diary = RecordingDiary(directory: dir, started: Date(timeIntervalSince1970: 1_800_000_000))
    diary.note(RecordingDiary.endKind, "length=2700s", elapsed: 2700)
    RecordingDiary.closeStale(in: dir)
    let text = try String(contentsOf: RecordingDiary.reports(in: dir)[0], encoding: .utf8)
    #expect(!text.contains(RecordingDiary.lostKind))
    #expect(RecordingDiary.fullReport(in: dir).contains("never meeting text"))
}

@Test func sixSecondsWithNoSoundMeansTheMicrophoneStopped() {
    #expect(!Recorder.microphoneIsSilent(for: 5.9), "a busy moment is not a stopped microphone")
    #expect(Recorder.microphoneIsSilent(for: 6))
    #expect(Recorder.silentMicNote.contains("microphone stopped sending sound"))
}

@Test func theMemoryReadingIsReal() {
    let memory = RecordingDiary.memory()
    #expect(memory.used > 0)
    #expect(memory.headroom >= 0, "the simulator reports no limit as 0; an iPhone reports the real headroom")
}

// A recording the app never got to finish: housekeeping gives it the saved audio's length, even
// with "Keep" (which needs no deadline, so it was never looked at before).

private func localVault() throws -> URL {
    let url = scratch()
    let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: "dev-desktop1")
    try Data(renderMarker(marker).utf8).write(to: url.appendingPathComponent("quire-format.json"))
    return url
}

private func cutShortRecording(in local: URL, lastLineEnd: Double, audioSeconds: Double) throws -> String {
    var session = RecordingSession(folder: local, title: "Cut short", started: Date().addingTimeInterval(-7200), deviceID: "dev-0a1b2c3d", transcriptOnly: false, retention: .keep)
    try session.add(text: "One line", start: 1, end: lastLineEnd)
    do {
        let file = try RecordingAudio.makeFile(at: session.audioURL!)
        try RecordingAudio.writeSilence(audioSeconds, to: file)
    }
    return session.id
}

private func isolated() -> (bases: URL, folders: PendingFolders) {
    let name = "quire-test-\(UUID().uuidString)"
    return (FileManager.default.temporaryDirectory.appendingPathComponent("\(name).json"), PendingFolders(defaults: UserDefaults(suiteName: name)!))
}

@Test func aRecordingTheAppWasEndedInTakesItsLengthFromTheSavedAudio() throws {
    let local = try localVault()
    let id = try cutShortRecording(in: local, lastLineEnd: 5, audioSeconds: 20)
    let store = isolated()
    _ = housekeep(local: local, vaultRoot: nil, vaultChosen: false, now: Date(), latestSeen: nil, confirmed: [], deviceID: "dev-0a1b2c3d", basesFile: store.bases, folders: store.folders, cutShort: [id])
    let note = try parseNote(Data(contentsOf: local.appendingPathComponent("\(id).md")))
    #expect(note.durationS == 20, "the audio ran to 20 s; the last line ended at 5 s")
}

@Test func aFinishedRecordingIsNotLookedAt() throws {
    let local = try localVault()
    let id = try cutShortRecording(in: local, lastLineEnd: 5, audioSeconds: 20)
    let store = isolated()
    _ = housekeep(local: local, vaultRoot: nil, vaultChosen: false, now: Date(), latestSeen: nil, confirmed: [], deviceID: "dev-0a1b2c3d", basesFile: store.bases, folders: store.folders)
    let note = try parseNote(Data(contentsOf: local.appendingPathComponent("\(id).md")))
    #expect(note.durationS == 5, "with nothing marked unfinished, a Keep recording stays as it was saved")
}

@Test func theUnfinishedMarkIsKeptAndClearedByID() {
    let id = "01JTESTCUTSHORT0000000000X"
    CutShort.add(id)
    #expect(CutShort.ids.contains(id))
    CutShort.remove(id)
    #expect(!CutShort.ids.contains(id))
}
