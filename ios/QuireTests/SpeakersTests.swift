// Detect speakers on the phone: what is written, what stays, and how a try can end. The model itself
// is not here; a stand-in says who spoke. All content is made up.

import AVFoundation
import Foundation
import RecordingKit
import Synchronization
import Testing
import VaultKit
@testable import Quire

private let device = "dev-0a1b2c3d"
private func temp(_ name: String) -> URL { FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)") }
private func folder(vault: Bool = false) throws -> URL {
    let url = temp("who-test")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    if vault {
        let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: device)
        try Data(renderMarker(marker).utf8).write(to: url.appendingPathComponent("quire-format.json"))
    }
    return url
}
private func record(in local: URL) throws -> String {
    var session = RecordingSession(folder: local, title: "Benches", started: Date(), deviceID: device, transcriptOnly: true, retention: .d7)
    try session.add(text: "Two benches by the pond.", start: 0, end: 4)
    try session.add(text: "They need paint.", start: 4, end: 8)
    try session.finish(at: Date(), duration: 8)
    return session.id
}
private let turns = [VoiceTurn(voice: "A", start: 0, end: 4), VoiceTurn(voice: "B", start: 4, end: 8)]

@Test func speakersFollowTheMeetingIntoTheVaultAndKeepCorrectionsAndNames() throws {
    let local = try folder(vault: true), vault = try folder(vault: true), bases = temp("bases"), firsts = FirstTexts(file: temp("firsts"))
    let id = try record(in: local)
    func detect(_ turns: [VoiceTurn]) -> (note: Note?, segments: [Segment]?, problem: String?) {
        applySpeakers(id, turns: turns, local: local, vaultRoot: vault, deviceID: device, basesFile: bases, firsts: firsts)
    }
    let here = detect(turns)
    #expect(here.problem == nil && here.segments?.map(\.speaker) == [1, 2])
    #expect(here.note?.speakers.map(\.name) == ["Speaker 1", "Speaker 2"])
    _ = housekeep(local: local, vaultRoot: vault, vaultChosen: true, now: Date(), latestSeen: nil, confirmed: [], deviceID: device, basesFile: bases,
                  folders: PendingFolders(defaults: UserDefaults(suiteName: "speakers-\(UUID().uuidString)")!))
    #expect(try VaultReader(root: local).read().meetings.isEmpty, "it has moved")
    let line = try #require(here.segments?.first)
    #expect(applyCorrection(id, lines: [line.id: "Three benches by the pond."], local: local, vaultRoot: vault, deviceID: device, basesFile: bases, firsts: firsts).problem == nil)
    #expect(applyEdit(id, draft: nil, local: local, vaultRoot: vault, deviceID: device, basesFile: bases) { $0.speakers[1].name = "Mara" }.problem == nil)
    // Now a third voice is heard first, so the numbers move
    #expect(detect([VoiceTurn(voice: "Z", start: 0, end: 8)]).problem == nil)
    let one = try #require(try VaultReader(root: vault).read().meetings.first)
    #expect(one.segments?.map(\.speaker) == [1, 1])
    #expect(one.segments?.first?.text == "Three benches by the pond.", "a corrected word stays")
    #expect(one.note.speakers.contains { $0.name == "Mara" }, "a name is never lost")
    #expect(firsts.of(id).count == 1, "still marked as corrected")
    // Voices that fit no line change nothing
    #expect(detect([VoiceTurn(voice: "Q", start: 500, end: 510)]).segments == nil)
    #expect(try VaultReader(root: vault).read().meetings.first?.segments?.map(\.speaker) == [1, 1])
}

@Test func anotherDevicesMeetingKeepsItsSpeakers() throws {
    let local = try folder(), vault = try folder(vault: true)
    let id = try record(in: local)
    let theirs = try VaultWriter(root: vault).moveIn(note: local.appendingPathComponent("\(id).md"), folderID: nil)
    let before = try Data(contentsOf: vault.appendingPathComponent(theirs.path))
    let result = applySpeakers(id, turns: turns, local: local, vaultRoot: vault, deviceID: "dev-99999999", basesFile: temp("bases"), firsts: FirstTexts(file: temp("firsts")))
    #expect(result.note == nil && result.problem != nil)
    #expect(try Data(contentsOf: vault.appendingPathComponent(theirs.path)) == before)
}

@Test func soundIsReadWholeAndLeavesNoFileBehind() throws {
    let url = try folder().appendingPathComponent("a.aac")
    do {
        let file = try RecordingAudio.makeFile(at: url)
        for _ in 0..<25 {
            let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 16_000)!
            buffer.frameLength = 16_000
            for i in 0..<16_000 { buffer.floatChannelData![0][i] = Float(sin(Double(i) * 0.17)) * 0.5 }
            try file.write(from: buffer)
        }
    }
    let sound = try SpokenSound(reading: url)
    #expect(abs(Double(sound.sampleCount) / 16_000 - 25) < 0.5)
    var some = [Float](repeating: 0, count: 16_000)
    try sound.copySamples(into: &some, offset: sound.sampleCount - 32_000, count: 16_000)
    let loudest = some.map(abs).max() ?? 0
    #expect(loudest > 0.4 && loudest < 0.65, "the last seconds are there, as loud as they were")
    // The model asks past the end for its last windows: it gets what there is, and no error
    some = [Float](repeating: 9, count: 16_000)
    try sound.copySamples(into: &some, offset: sound.sampleCount - 10, count: 100)
    #expect(some[9] != 9 && some[10] == 9)
    try sound.copySamples(into: &some, offset: sound.sampleCount + 10, count: 100)
    let left = try FileManager.default.contentsOfDirectory(atPath: FileManager.default.temporaryDirectory.path)
    #expect(!left.contains { $0.hasPrefix("speakers-") })
}

@Test func theScalesAreReadAsTheModelWroteThem() throws {
    let file = temp("plda")
    let bytes = [Float(1.5), 0.25, 3].withUnsafeBytes { Data($0) }
    try Data("{\"tensors\":{\"psi\":{\"data_base64\":\"\(bytes.base64EncodedString())\",\"shape\":[3]}}}".utf8).write(to: file)
    #expect(try pldaScales(file) == [1.5, 0.25, 3])
    try Data("{\"tensors\":{}}".utf8).write(to: file)
    #expect(throws: (any Error).self) { _ = try pldaScales(file) }
}

@Test func whatWasFoundIsSaidInPlainWords() {
    func line(_ n: Int, _ speaker: Int64?) -> Segment { Segment(id: "\(n)", start: 0, end: 1, speaker: speaker, text: "x") }
    #expect(foundText([line(1, 1), line(2, 2)]) == "Found 2 speakers across 2 lines.")
    #expect(foundText([line(1, 1), line(2, nil)]) == "Found one speaker across one line. Nobody could be heard in one line.")
}

@MainActor @Test func aTryThatCannotWorkSaysWhyAndChangesNothing() async throws {
    let local = try folder(vault: true)
    let id = try record(in: local)
    let meeting = try #require(try VaultReader(root: local).read().meetings.first)
    let (vault, housekeeper) = (VaultStore(), Housekeeper())
    func audio(_ seconds: Double) -> SavedAudio { SavedAudio(url: local.appendingPathComponent("\(id).aac"), meetingID: id, isPart: false, seconds: seconds, bytes: 1, began: Date()) }
    let fine = SpeakerFinder { _, _, _ in [] }
    await fine.detect(meeting, audio: audio(1), people: nil, vault: vault, housekeeper: housekeeper)
    #expect(fine.outcome[id]?.hasPrefix("Part of this meeting's audio") == true)
    await fine.detect(meeting, audio: audio(8), people: nil, vault: vault, housekeeper: housekeeper)
    #expect(fine.outcome[id] == "No voices could be told apart in this audio. Nothing was changed.")
    let broken = SpeakerFinder { _, _, _ in throw SpeakerProblem.unreadable }
    await broken.detect(meeting, audio: audio(8), people: nil, vault: vault, housekeeper: housekeeper)
    #expect(broken.outcome[id] == "This audio has been deleted.")
    let slow = SpeakerFinder { _, _, _ in try await Task.sleep(for: .seconds(30)); return turns }
    let work = Task { await slow.detect(meeting, audio: audio(8), people: 2, vault: vault, housekeeper: housekeeper) }
    while slow.running == nil { await Task.yield() }
    slow.stop()
    await work.value
    #expect(slow.outcome[id] == "Stopped. Nothing was changed." && slow.running == nil)
}

@Test func everyFileOfTheModelHasItsChecksum() {
    let manifest = ModelManifest.speakers
    #expect(manifest.files.count == 21 && manifest.totalBytes == 21_599_417)
    #expect(manifest.files.allSatisfy { $0.sha256.count == 64 && $0.bytes > 0 })
}

// ===== With the real model: TEST_RUNNER_QUIRE_SPEAKER_MODEL_DIR=<folder> xcodebuild test ... =====

private var realModel: URL? { ProcessInfo.processInfo.environment["QUIRE_SPEAKER_MODEL_DIR"].map { URL(fileURLWithPath: $0) } }
private struct Said: Decodable { let text: String, start: Double, end: Double, voice: String }

/// The desktop's made-up chats, read out by macOS's own voices
private func chat(_ name: String) throws -> (audio: URL, said: [Said]) {
    let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../desktop/src-tauri/tests/speakers")
    return (folder.appendingPathComponent("\(name).m4a"), try JSONDecoder().decode([Said].self, from: Data(contentsOf: folder.appendingPathComponent("\(name).lines.json"))))
}

@Test(.enabled(if: realModel != nil, "set TEST_RUNNER_QUIRE_SPEAKER_MODEL_DIR to the model folder"), arguments: ["two-voices", "three-voices"], [true, false])
func theRealModelTellsMadeUpVoicesApart(name: String, told: Bool) async throws {
    let (audio, said) = try chat(name)
    let lines = said.enumerated().map { Segment(id: "\($0.offset)", start: $0.element.start, end: $0.element.end, speaker: nil, text: $0.element.text) }
    let voices = said.map(\.voice).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
    for file in ModelManifest.speakers.files { #expect(try sha256(of: realModel!.appendingPathComponent(file.path)) == file.sha256) }
    let began = Date()
    let turns = try await findVoices(models: realModel!)(audio, told ? voices.count : nil) { _ in }
    let found = whoSaid(lines, turns: turns)
    print("SPEAKERS \(name) told=\(told) took=\(Date().timeIntervalSince(began)) found=\(lines.map { found[$0.id].map(String.init) ?? "-" }.joined())")
    for (i, one) in said.enumerated() { #expect(found["\(i)"] == Int64(voices.firstIndex(of: one.voice)! + 1), "\(one.voice): \(one.text)") }
}

/// Half an hour of the same chat: how long it takes, and how much memory
@Test(.enabled(if: realModel != nil && ProcessInfo.processInfo.environment["QUIRE_LONG"] != nil, "set TEST_RUNNER_QUIRE_LONG too"))
func aLongMeetingIsReadInOnePiece() async throws {
    let (audio, said) = try chat("three-voices")
    let long = try folder().appendingPathComponent("long.aac")
    var length = 0.0
    do {
        let out = try RecordingAudio.makeFile(at: long)
        while length < 1800 {
            let file = try AVAudioFile(forReading: audio)
            let converter = try #require(TapConverter(from: file.processingFormat, to: out.processingFormat))
            while let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 48_000), (try? file.read(into: buffer, frameCount: 48_000)) != nil, buffer.frameLength > 0 {
                let samples = file.processingFormat == out.processingFormat ? Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength))) : converter.convert(buffer)?.samples ?? []
                guard !samples.isEmpty else { continue }
                let piece = try #require(AVAudioPCMBuffer(pcmFormat: out.processingFormat, frameCapacity: AVAudioFrameCount(samples.count)))
                piece.frameLength = AVAudioFrameCount(samples.count)
                for (i, v) in samples.enumerated() { piece.floatChannelData![0][i] = v }
                try out.write(from: piece)
                length += Double(samples.count) / 16_000
            }
        }
    }
    func memory() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        _ = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) } }
        return Double(info.phys_footprint) / 1_048_576
    }
    let before = memory()
    let peak = Mutex(before)
    let watch = Task { while !Task.isCancelled { let now = memory(); peak.withLock { $0 = max($0, now) }; try await Task.sleep(for: .milliseconds(200)) } }
    let began = Date()
    let turns = try await findVoices(models: realModel!)(long, nil) { _ in }
    watch.cancel()
    print("SPEAKERS long=\(length) took=\(Date().timeIntervalSince(began)) memory=\(before)->\(peak.withLock { $0 }) voices=\(Set(turns.map(\.voice)).count) turns=\(turns.count)")
    #expect(Set(turns.map(\.voice)).count == Set(said.map(\.voice)).count)
}
