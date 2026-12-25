// Phase W, W5: a start that is slow or fails says what is happening and why. The speech model is
// prepared once (loaded, then warmed up) before the microphone starts; speech that waits shows a
// quiet line; a failed start names its step and a short error label, never any meeting text.

import AVFoundation
import Foundation
import RecordingKit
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

private func block(for wait: Duration) {
    Thread.sleep(forTimeInterval: Double(wait.components.attoseconds) / 1e18 + Double(wait.components.seconds))
}

/// A stand-in for the two copies of the model: each says what it runs on, after its own wait
private actor StandIn {
    private(set) var opened: [SpeechHardware] = []
    func note(_ hardware: SpeechHardware) { opened.append(hardware) }
    nonisolated func opener(neuralEngine: Duration, processor: Duration, neuralEngineFails: Bool = false) -> Transcriber.Opener {
        { _, hardware in
            await self.note(hardware)
            // Blocks its thread, as loading a real model does
            let wait = hardware == .neuralEngine ? neuralEngine : processor
            block(for: wait)
            if hardware == .neuralEngine, neuralEngineFails { throw NSError(domain: "Test", code: 1) }
            return { _ in hardware == .neuralEngine ? "neural engine" : "processor" }
        }
    }
}

private let nowhere = URL(fileURLWithPath: "/nowhere")

@Test func theProcessorTranscribesUntilASlowNeuralEngineTakesOver() async throws {
    let standIn = StandIn()
    let transcriber = Transcriber(roomForTwo: { true }, open: standIn.opener(neuralEngine: .seconds(2), processor: .milliseconds(50)))
    let began = Date()
    try await transcriber.prepare(from: nowhere)
    #expect(Date().timeIntervalSince(began) < 1.5, "it does not wait for the Neural Engine")
    #expect(try await transcriber.transcribe([0]) == "processor")
    for _ in 0..<100 where try await transcriber.transcribe([0]) != "neural engine" { try await Task.sleep(for: .milliseconds(50)) }
    #expect(try await transcriber.transcribe([0]) == "neural engine")
    #expect(await transcriber.timings.contains("processor="))
    #expect(await transcriber.timings.contains("neural-engine="))
}

@Test func askingWhetherTheModelIsReadyNeverWaitsForTheLoad() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: StandIn().opener(neuralEngine: .seconds(2), processor: .zero))
    let preparing = Task { try await transcriber.prepare(from: nowhere) }
    try await Task.sleep(for: .milliseconds(200))
    let asked = Date()
    #expect(await transcriber.isReady == false)
    #expect(Date().timeIntervalSince(asked) < 1, "or the microphone would wait too")
    try await preparing.value
    #expect(await transcriber.isReady)
}

@Test func theProcessorComesFirstAndOnlyWhenThereIsRoomForTwo() async throws {
    for room in [true, false] {
        let standIn = StandIn()
        let transcriber = Transcriber(roomForTwo: { room }, open: standIn.opener(neuralEngine: .zero, processor: .zero))
        try await transcriber.prepare(from: nowhere)
        for _ in 0..<100 where await !transcriber.timings.contains("neural-engine=") { try await Task.sleep(for: .milliseconds(20)) }
        #expect(await standIn.opened == (room ? [.processor, .neuralEngine] : [.neuralEngine]))
    }
}

@Test func aNeuralEngineThatFailsLeavesTheProcessorTranscribing() async throws {
    let transcriber = Transcriber(roomForTwo: { true },
                                  open: StandIn().opener(neuralEngine: .milliseconds(20), processor: .zero, neuralEngineFails: true))
    try await transcriber.prepare(from: nowhere)
    for _ in 0..<100 where await !transcriber.timings.contains("failed") { try await Task.sleep(for: .milliseconds(20)) }
    #expect(await transcriber.timings.contains("neural-engine=failed"))
    #expect(try await transcriber.transcribe([0]) == "processor")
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

@Test func anotherModelTakesOverOnceItIsReadyAndTheOldOneWorksUntilThen() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in
        if place.path == "/second" { try await Task.sleep(for: .milliseconds(600)) }
        return { _ in Heard(text: place.path) }
    })
    let (first, second) = (URL(fileURLWithPath: "/first"), URL(fileURLWithPath: "/second"))
    try await transcriber.prepare(from: first)
    let switching = Task { try await transcriber.prepare(from: second) }
    try await Task.sleep(for: .milliseconds(150))
    #expect(try await transcriber.transcribe([0]) == "/first", "no words are lost while the other one loads")
    try await switching.value
    #expect(try await transcriber.transcribe([0]) == "/second")
}

@Test func changingBackWhileTheOtherModelLoadsKeepsTheOneAskedForLast() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in
        if place.path == "/second" { try await Task.sleep(for: .milliseconds(300)) }
        return { _ in Heard(text: place.path) }
    })
    let (first, second) = (URL(fileURLWithPath: "/first"), URL(fileURLWithPath: "/second"))
    try await transcriber.prepare(from: first)
    let switching = Task { try await transcriber.prepare(from: second) }
    try await Task.sleep(for: .milliseconds(100))
    try await transcriber.prepare(from: first)
    try await switching.value
    #expect(try await transcriber.transcribe([0]) == "/first", "the one that arrives late does not take over")
    // And another one asked for while one loads is loaded next
    let third = URL(fileURLWithPath: "/third")
    let late = Task { try await transcriber.prepare(from: second) }
    try await Task.sleep(for: .milliseconds(100))
    try await transcriber.prepare(from: third)
    try await late.value
    #expect(try await transcriber.transcribe([0]) == "/third")
}

@Test @MainActor func aModelNotHereYetNeverStopsTheOneThatIs() {
    #expect(ModelStore.usable(wanted: .apple, language: "en-US", parakeet: true, apple: nil) == .parakeet, "chosen but not downloaded")
    #expect(ModelStore.usable(wanted: .apple, language: "en-US", parakeet: false, apple: "en-US") == .apple("en-US"))
    #expect(ModelStore.usable(wanted: .apple, language: "de-DE", parakeet: true, apple: "en-US") == .parakeet, "a new language not downloaded yet")
    #expect(ModelStore.usable(wanted: .parakeet, language: "en-US", parakeet: false, apple: "en-US") == .apple("en-US"), "Parakeet still on its way")
    #expect(ModelStore.usable(wanted: .parakeet, language: "en-US", parakeet: false, apple: nil) == nil)
}

@Test func aFaintVoiceIsMadeLouderAndALoudOneLeftAlone() {
    #expect(abs((lifted([0.03, -0.015]).max() ?? 0) - 0.3) < 0.001)
    #expect(abs((lifted([0.002]).max() ?? 0) - 0.04) < 0.001, "never more than twenty times")
    #expect(lifted([0.5, -0.2]) == [0.5, -0.2])
    #expect(lifted([0.0001]) == [0.0001], "silence stays silence")
}

// The language of a recording going on (Apple's model listens for one at a time)
@Test @MainActor func theLanguageOfARecordingChangesFromTheNextWordsOn() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in { _ in Heard(text: AppleSpeech.language(of: place) ?? "none") } })
    try await transcriber.prepare(from: AppleSpeech.place("en-US"))
    let recorder = Recorder(testTranscriber: transcriber, language: "en-US", folder: .temporaryDirectory)
    #expect(recorder.choosesLanguage)
    await recorder.listen(for: "de-DE")
    #expect(recorder.language == "de-DE")
    #expect(try await transcriber.transcribe([0]) == "de-DE")
    #expect(recorder.languageNote == nil)
}

@Test @MainActor func aLanguageThatDoesNotWorkGivesBackTheOneBefore() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in
        if place == AppleSpeech.place("de-DE") { throw NSError(domain: "Test", code: 1) }
        return { _ in Heard(text: AppleSpeech.language(of: place) ?? "none") }
    })
    try await transcriber.prepare(from: AppleSpeech.place("en-US"))
    let recorder = Recorder(testTranscriber: transcriber, language: "en-US", folder: .temporaryDirectory)
    await recorder.listen(for: "de-DE")
    #expect(recorder.language == "en-US")
    #expect(recorder.languageNote != nil, "it says so")
    #expect(try await transcriber.transcribe([0]) == "en-US", "no words are lost")
    await recorder.listen(for: "fr-FR")
    #expect(try await transcriber.transcribe([0]) == "fr-FR")
    #expect(recorder.languageNote == nil)
}

@Test @MainActor func twoLanguagesChosenQuicklyEndInTheLastOne() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in
        if place == AppleSpeech.place("de-DE") {
            try await Task.sleep(for: .milliseconds(300))
            throw NSError(domain: "Test", code: 1)
        }
        return { _ in Heard(text: AppleSpeech.language(of: place) ?? "none") }
    })
    try await transcriber.prepare(from: AppleSpeech.place("en-US"))
    let recorder = Recorder(testTranscriber: transcriber, language: "en-US", folder: .temporaryDirectory)
    async let first: Void = recorder.listen(for: "de-DE")
    try await Task.sleep(for: .milliseconds(100))
    await recorder.listen(for: "fr-FR")
    await first
    #expect(recorder.language == "fr-FR")
    #expect(try await transcriber.transcribe([0]) == "fr-FR")
}

@Test @MainActor func wordsSaidBeforeAChangeOfLanguageKeepTheirOwn() async throws {
    let transcriber = Transcriber(roomForTwo: { false }, open: { place, _ in
        { _ in
            try await Task.sleep(for: .milliseconds(60))
            return Heard(text: AppleSpeech.language(of: place) ?? "none")
        }
    })
    try await transcriber.prepare(from: AppleSpeech.place("en-US"))
    let recorder = Recorder(testTranscriber: transcriber, language: "en-US", folder: .temporaryDirectory)
    func piece(_ at: Double) -> AudioPiece { AudioPiece(start: at, samples: [Float](repeating: 0.1, count: 16_000)) }
    // Three pieces are waiting when the language changes, and one comes after it
    recorder.testArrive([piece(0), piece(1), piece(2)])
    await recorder.listen(for: "de-DE")
    recorder.testArrive([piece(3)])
    for _ in 0..<200 where recorder.lines.count < 4 { try await Task.sleep(for: .milliseconds(20)) }
    #expect(recorder.lines.map(\.text) == ["en-US", "en-US", "en-US", "de-DE"])
}

@Test @MainActor func aModelThatDoesNotLoadAfterStopStillEndsTheSaving() async throws {
    let recorder = Recorder(testTranscribe: { _ in "words" }, folder: .temporaryDirectory)
    recorder.testModelLoads()
    recorder.testArrive([AudioPiece(start: 0, samples: [Float](repeating: 0.1, count: 16_000))])
    await recorder.stop()
    #expect(recorder.phase == .finishing, "it waits for the model")
    recorder.testModelFails()
    #expect(recorder.phase == .done, "and does not wait for ever")
    #expect(recorder.interruptionNote?.contains("could not be loaded") == true)
}

@Test func theMicrophoneWaitsForTheModelWhereNoSoundWouldBeLeft() {
    #expect(Recorder.keepsSound(transcriptOnly: false, retention: .d7, resume: nil))
    #expect(!Recorder.keepsSound(transcriptOnly: true, retention: .d7, resume: nil))
    #expect(!Recorder.keepsSound(transcriptOnly: false, retention: .off, resume: nil))
}

@Test func withoutAModelALineIsAProblemAndNotSilence() async {
    let transcriber = Transcriber(roomForTwo: { false }, open: { _, _ in throw URLError(.cannotOpenFile) })
    await #expect(throws: (any Error).self) { try await transcriber.hear([0]) }
}

@Test @MainActor func nothingIsPlayedOverARecording() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("over-\(UUID().uuidString).aac")
    defer { try? FileManager.default.removeItem(at: url) }
    try RecordingAudio.writeSilence(2, to: try RecordingAudio.makeFile(at: url))
    let playback = AudioPlayback(url: url)
    let recorder = Recorder(testTranscribe: { _ in "" }, folder: .temporaryDirectory)
    recorder.testIsCurrent()
    playback.toggle()
    #expect(!playback.playing && playback.refused)
}
