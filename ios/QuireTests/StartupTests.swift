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
