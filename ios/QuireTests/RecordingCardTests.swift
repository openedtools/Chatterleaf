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

/// 2026-12-17, owner: the timer is the proof that it records; "Is it still recording?" only annoyed
@Test func aRecordingCardAlwaysShowsTheTimer() {
    let recording = CardState(stage: .recording, countsFrom: Date(), recorded: 0)
    for stale in [false, true] {
        #expect(recording.title(stale: stale) == "Recording")
        #expect(recording.detail(stale: stale) == nil)
    }
    #expect(recording.staysTrueFor == nil, "iOS never marks it out of date")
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
    await r.microphoneTaken("A call took the microphone.", wasAsleep: true)
    #expect(r.phase == .recording)
}

/// A call that comes right after the end of another one is paused for too, and goes on after it
@Test @MainActor func aSecondCallRightAfterTheFirstStillGoesOnAfter() async {
    let r = recorder()
    await r.microphoneTaken("A call took the microphone.")
    await r.callEnded(waits: [0])
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .paused)
    await r.callEnded(waits: [0])
    #expect(r.phase == .recording)
    await r.stop()
}

/// A new call while the tries after the first are still going: they stop, and no alert sounds in it
@Test @MainActor func triesFromAnEarlierCallStopWhenANewOneBegins() async {
    var refuses = true
    let r = recorder { if refuses { throw NoMicrophone() } }
    var alarms = 0
    r.sayItPaused = { alarms += 1 }
    await r.microphoneTaken("A call took the microphone.")
    let first = Task { await r.callEnded(waits: [0, 0.3]) }
    try? await Task.sleep(for: .milliseconds(100))
    await r.microphoneTaken("A call took the microphone.")
    await first.value
    #expect(r.phase == .paused && alarms == 0)
    refuses = false
    await r.callEnded(waits: [0])
    #expect(r.phase == .recording)
    await r.stop()
}

/// Another app gave the microphone back without saying it may be taken again
@Test @MainActor func withoutLeaveToResumeItWaitsForThePerson() async {
    var tries = 0
    let r = recorder { tries += 1 }
    var alarms = 0
    r.sayItPaused = { alarms += 1 }
    await r.microphoneTaken("A call took the microphone.")
    await r.callEnded(shouldResume: false, waits: [0])
    #expect(r.phase == .paused && tries == 0 && alarms == 1)
}

/// 2026-12-17, owner: a phone call must not end the meeting
@Test @MainActor func aCallPausesTheRecordingAndItGoesOnAfter() async {
    let r = recorder()
    await r.microphoneTaken("A call took the microphone.")
    #expect(r.phase == .paused)
    #expect(r.interruptionNote == Recorder.callPausedNote)
    await r.callEnded(waits: [0])
    #expect(r.phase == .recording)
    #expect(r.interruptionNote == nil)
    await r.stop()
}

@Test @MainActor func aMicrophoneStillTakenAfterTheCallLeavesItPausedAndSaysSo() async {
    var refuses = false
    let r = recorder { if refuses { throw NoMicrophone() } }
    var alarms = 0
    r.sayItPaused = { alarms += 1 }
    await r.microphoneTaken("A call took the microphone.")
    refuses = true
    await r.callEnded(waits: [0, 0.01])
    #expect(r.phase == .paused, "nothing is lost: it waits for Resume")
    #expect(alarms == 1, "the phone says so")
    refuses = false
    r.resume()
    #expect(r.phase == .recording)
    await r.stop()
}

/// The person paused it themselves before the call: it stays paused
@Test @MainActor func theEndOfACallDoesNotUndoAPersonsPause() async {
    let r = recorder()
    r.pause()
    await r.microphoneTaken("A call took the microphone.")
    await r.callEnded(waits: [0])
    #expect(r.phase == .paused)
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

/// 2026-12-17: a headset connected in the fifth minute and ended a long meeting
@Test @MainActor func aHeadsetThatConnectsDoesNotEndTheRecording() async {
    var tries = 0
    let r = recorder {
        tries += 1
        if tries < 3 { throw NoMicrophone() }
    }
    await r.microphoneChanged(waits: [0, 0.01, 0.01, 0.01])
    #expect(r.phase == .recording, "iOS needed a moment, then it went on")
    #expect(tries == 3)
    await r.stop()
}

@Test @MainActor func aMicrophoneThatNeverComesBackEndsItAndSaysWhy() async {
    let r = recorder { throw NoMicrophone() }
    var last: CardState?
    r.showCard = { last = $0 }
    await r.microphoneChanged(waits: [0, 0.01])
    #expect(r.phase == .done)
    #expect(r.interruptionNote == Recorder.changedMicNote)
    #expect(last?.stage == .stopped)
}

@Test @MainActor func aHeadsetDuringAPauseWaitsForResume() async {
    var tries = 0
    let r = recorder { tries += 1 }
    r.pause()
    await r.microphoneChanged(waits: [0])
    #expect(r.phase == .paused && tries == 0)
    r.resume()
    #expect(r.phase == .recording && tries == 1)
    await r.stop()
}

/// A start is no success until sound comes
@Test @MainActor func aMicrophoneThatStartsButSendsNothingIsTriedAgain() async {
    var tries = 0
    var silence: (Bool) -> Void = { _ in }
    let r = recorder {
        tries += 1
        silence(tries < 3)
    }
    silence = { [weak r] in r?.testSilent = $0 }
    await r.microphoneChanged(waits: [0, 0.01, 0.01, 0.01], listen: 0.1)
    #expect(r.phase == .recording && tries == 3)
    await r.stop()
}

/// Pause and Resume while iOS is settling: what they set up is left alone
@Test @MainActor func aResumeDuringAChangeIsNotUndone() async {
    var refuses = true
    var tries = 0
    let r = recorder {
        tries += 1
        if refuses { throw NoMicrophone() }
    }
    let change = Task { await r.microphoneChanged(waits: [0, 0.4, 0]) }
    while tries == 0 { try? await Task.sleep(for: .milliseconds(10)) }
    r.pause()
    refuses = false
    r.resume()
    await change.value
    #expect(r.phase == .recording && tries == 2)
    await r.stop()
}

@Test @MainActor func theTimeWithoutAMicrophoneIsNotCounted() async {
    var tries = 0
    let r = recorder {
        tries += 1
        if tries == 1 { throw NoMicrophone() }
    }
    await r.microphoneChanged(waits: [0, 1])
    await r.stop()
    #expect(r.elapsed < 0.6, "a second went by without sound; the recording is no longer for it")
}

@Test @MainActor func aRecordingThatEndsByItselfSoundsAtOnceAndOnlyThen() async {
    var said: [Recorder.Phase] = []
    let alone = recorder()
    alone.sayItStopped = { [weak alone] in if let alone { said.append(alone.phase) } }
    await alone.stop(note: "The phone got too hot.")
    #expect(said == [.finishing], "before the transcript is done")
    let asked = recorder()
    asked.sayItStopped = { said.append(.done) }
    await asked.stop()
    #expect(said.count == 1)
}
