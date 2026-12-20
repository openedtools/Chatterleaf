// Phase W, W5: a start that is slow or fails says what is happening and why. The speech model is
// prepared once (loaded, then warmed up) before the microphone starts; speech that waits shows a
// quiet line; a failed start names its step and a short error label, never any meeting text.

import Foundation
import Testing
@testable import Quire

@Test func theCatchingUpLineStaysQuietForOneNormalPiece() {
    #expect(Recorder.catchingUpNote(backlogSeconds: 0) == nil)
    #expect(Recorder.catchingUpNote(backlogSeconds: 14) == nil, "one piece is cut at 14 s at the longest")
    #expect(Recorder.catchingUpNote(backlogSeconds: 19.9) == nil)
    let behind = Recorder.catchingUpNote(backlogSeconds: 25)
    #expect(behind?.contains("25 s") == true)
}

@Test func aFailedStartNamesTheStepAndAShortErrorLabel() {
    let error = NSError(domain: "FluidAudio.Test", code: 7, userInfo: [NSLocalizedDescriptionKey: "words from a meeting"])
    let message = Recorder.startFailureMessage(step: "speech model", error: error)
    #expect(message.contains("speech model"))
    #expect(message.contains("FluidAudio.Test 7"))
    #expect(!message.contains("words from a meeting"), "the label never carries the error's own text")
    #expect(failureKind(error) == "FluidAudio.Test 7")
}

@Test func aModelThatCannotBePreparedFailsAndCanBeTriedAgain() async {
    let empty = FileManager.default.temporaryDirectory.appendingPathComponent("quire-no-model-\(UUID().uuidString)")
    let transcriber = Transcriber()
    #expect(await transcriber.isReady == false)
    var failures = 0
    for _ in 0..<2 {
        do { try await transcriber.prepare(from: empty) } catch { failures += 1 }
    }
    #expect(failures == 2, "a failure does not stick: the next call tries again")
    #expect(await transcriber.isReady == false)
}

private var realModel: URL? {
    ProcessInfo.processInfo.environment["QUIRE_MODEL_DIR"].map { URL(fileURLWithPath: $0) }
}

/// With the real model: prepared once, safe to ask for at the same moment from several places, and
/// the first real transcription afterwards still works.
@Test(.enabled(if: realModel != nil, "set TEST_RUNNER_QUIRE_MODEL_DIR to the model folder"))
func theRealModelIsPreparedOnceAndStillTranscribes() async throws {
    let transcriber = Transcriber()
    let started = Date()
    try await withThrowingTaskGroup(of: Void.self) { group in
        for _ in 0..<3 { group.addTask { try await transcriber.prepare(from: realModel!) } }
        try await group.waitForAll()
    }
    print("prepare with the real model took \(Date().timeIntervalSince(started)) s")
    #expect(await transcriber.isReady)
    let clip = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures/garden-benches.m4a")
    let text = try await transcriber.transcribe(try readSamples(from: clip)).lowercased()
    #expect(text.contains("garden club"))
}

@Test @MainActor func aNewRecorderIsNotPreparingTheModel() {
    let recorder = Recorder(transcriber: Transcriber())
    #expect(recorder.preparingModel == false)
}

@Test func theEmptyTranscriptSaysWhyNothingIsThereYet() {
    #expect(Recorder.waitingForFirstLine(wordsWaiting: false).hasPrefix("Listening."))
    #expect(Recorder.waitingForFirstLine(wordsWaiting: true) != Recorder.waitingForFirstLine(wordsWaiting: false))
}

// PAD10, after testing on a phone: the recording screen's line moved all the time, room noise and
// all. It now waves only when someone speaks over the room's own noise.
@Test func theVoiceLineStaysFlatInARoomsOwnNoiseAndWavesForSpeech() {
    var gate = VoiceGate()
    // A steady hum or fan, a little louder than silence
    for _ in 0..<200 { gate.hear(peak: 0.03 + Float.random(in: -0.005...0.005)) }
    #expect(gate.voice < 0.05, "room noise alone leaves the line flat")
    // Someone talks
    for _ in 0..<4 { gate.hear(peak: 0.25) }
    #expect(gate.voice > 0.5, "speech makes it wave")
    // And stops
    for _ in 0..<8 { gate.hear(peak: 0.03) }
    #expect(gate.voice < 0.05, "it settles flat again soon after")
    // True silence too
    var quiet = VoiceGate()
    for _ in 0..<20 { quiet.hear(peak: 0) }
    #expect(quiet.voice == 0)
}

// PAD12: the microphone to start with
@Test func yourThoughtsUseAHeadsetAndMeetingsTheMicrophoneChosenLast() {
    let phoneOnly = [(uid: "built-in", headset: false)]
    let withAirPods = [(uid: "built-in", headset: false), (uid: "airpods", headset: true)]
    #expect(Microphone.preferred(among: withAirPods, thoughts: true, chosen: "built-in") == "airpods", "your thoughts: the headset, whatever was chosen")
    #expect(Microphone.preferred(among: phoneOnly, thoughts: true, chosen: nil) == nil, "no headset: iOS chooses")
    #expect(Microphone.preferred(among: withAirPods, thoughts: false, chosen: "built-in") == "built-in", "a meeting: the one chosen last")
    #expect(Microphone.preferred(among: withAirPods, thoughts: false, chosen: "airpods") == "airpods")
    #expect(Microphone.preferred(among: phoneOnly, thoughts: false, chosen: "airpods") == nil, "chosen but not here: iOS chooses")
}
