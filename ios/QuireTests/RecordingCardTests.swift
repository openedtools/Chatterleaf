// The Lock Screen card (plan AB): what it says, and that Pause and Resume from it are safe.

import Foundation
import RecordingKit
import Testing
@testable import Quire

private struct NoMicrophone: Error {}

@MainActor private func recorder(microphone: @escaping () throws -> Void = {}) -> Recorder {
    Recorder(testTranscribe: { _ in "x" }, folder: FileManager.default.temporaryDirectory.appendingPathComponent("quire-card-\(UUID().uuidString)"), microphone: microphone)
}

/// A locked phone, or a call, can refuse the microphone for a moment
@Test @MainActor func aResumeThatFailsOnceCanBeTriedAgain() {
    var refuses = true
    let r = recorder { if refuses { throw NoMicrophone() } }
    r.pause()
    r.resume()
    #expect(r.phase == .paused)
    #expect(r.interruptionNote != nil)
    refuses = false
    r.resume()
    #expect(r.phase == .recording, "the second try goes on")
    #expect(r.interruptionNote == nil, "the problem is over, so nothing says otherwise")
}

@Test @MainActor func theCardFollowsTheRecording() async {
    var shown: [CardState] = []
    var refuses = true
    let r = recorder { if refuses { throw NoMicrophone() } }
    r.showCard = { shown.append($0) }
    r.pause()
    r.resume()
    refuses = false
    r.resume()
    await r.stop()
    #expect(shown.map(\.stage) == [.paused, .refused, .recording, .saving, .over])
}

@Test @MainActor func aRecordingThatEndsByItselfSaysSoOnTheCard() async {
    var last: CardState?
    let r = recorder()
    r.showCard = { last = $0 }
    await r.stop(note: "Another app took the microphone.")
    #expect(last?.stage == .stopped)
    #expect(last?.detail(stale: false) == "Open Chatterleaf to see it")
}

@Test func aCardTheAppHasGoneQuietOnStopsClaimingToRecord() {
    let recording = CardState(stage: .recording, countsFrom: Date(), recorded: 0)
    #expect(recording.title(stale: false) == "Recording")
    #expect(recording.detail(stale: false) == nil)
    #expect(recording.title(stale: true) != "Recording")
    #expect(recording.detail(stale: true) == "Open Chatterleaf to check")
    // The app speaks every 30 s: one late word is no alarm
    #expect(recording.staysTrueFor! > 60)
    // A paused app may be put to sleep by iOS: that is normal for a good while
    #expect(CardState(stage: .paused, countsFrom: Date(), recorded: 5).staysTrueFor! >= 1800)
}

@Test func theCardCarriesNothingAboutTheMeeting() throws {
    let state = CardState(stage: .recording, countsFrom: Date(), recorded: 0)
    let keys = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(state)) as? [String: Any]).keys
    #expect(Set(keys) == ["stage", "countsFrom", "recorded"])
}

@Test @MainActor func theCardsButtonAsksForOneThingNotTheOpposite() async throws {
    var asked: [Bool] = []
    let before = RecordingControl.setPaused
    defer { RecordingControl.setPaused = before }
    RecordingControl.setPaused = { asked.append($0) }
    _ = try await SetRecordingPaused(paused: true).perform()
    _ = try await SetRecordingPaused(paused: true).perform()
    #expect(asked == [true, true])
}

/// People pause to take a call
@Test @MainActor func aCallDuringAPauseDoesNotEndTheRecording() async {
    let r = recorder()
    r.pause()
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .paused)
    r.resume()
    #expect(r.phase == .recording)
    // iOS may tell a woken app about that call only now
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .recording)
}

@Test @MainActor func lateNewsOfACallThatStillHasTheMicrophoneGoesBackToThePause() async {
    var refuses = false
    let r = recorder { if refuses { throw NoMicrophone() } }
    var last: CardState?
    r.showCard = { last = $0 }
    r.pause()
    r.resume()
    refuses = true
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .paused)
    #expect(last?.stage == .refused)
}

@Test @MainActor func aCallWhileRecordingStillEndsItWithWhatItHas() async {
    let r = recorder()
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .done)
    #expect(r.interruptionNote == "A call took the microphone.")
}

/// Pause on a locked phone: the words said just before it are still written
@Test @MainActor func wordsSaidJustBeforeAPauseAreWritten() async throws {
    let r = recorder()
    r.testArrive([AudioPiece(start: 0, samples: Array(repeating: 0.1, count: 32_000))])
    r.pause()
    for _ in 0..<50 where r.lines.isEmpty { try await Task.sleep(for: .milliseconds(20)) }
    #expect(r.lines.count == 1)
    #expect(r.phase == .paused)
}
