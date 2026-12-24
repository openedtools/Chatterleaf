// Soniox's words into lines, and its speakers into the note (desktop plan Q3, on the phone).

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private func reply(_ json: String) throws -> SonioxReply { try JSONDecoder().decode(SonioxReply.self, from: Data(json.utf8)) }

@Test func aLineSaysHowSureSonioxWas() throws {
    var t = SonioxTokens()
    let lines = t.apply(try reply(#"{"tokens":[{"text":"Two ","is_final":true,"confidence":0.9},{"text":"benches","is_final":true,"confidence":0.4},{"text":"<fin>","is_final":true}]}"#).tokens ?? [])
    #expect(abs((lines.first?.sure ?? 0) - 0.65) < 0.001)
}

@Test func wordsBecomeAPreviewAndThenALineWithItsMainSpeaker() throws {
    var t = SonioxTokens()
    #expect(t.apply(try reply(#"{"tokens":[{"text":"We ","is_final":true,"speaker":"2"},{"text":"agr","is_final":false}]}"#).tokens ?? []).isEmpty)
    #expect(t.preview == "We agr")
    let lines = t.apply(try reply(#"{"tokens":[{"text":"agreed on benches.","is_final":true,"speaker":"2"},{"text":" Yes.","is_final":true,"speaker":"1"},{"text":"<fin>","is_final":true}]}"#).tokens ?? [])
    #expect(lines == [SonioxLine(text: "We agreed on benches. Yes.", speaker: 2)])
    #expect(t.preview.isEmpty)
}

@Test func aQuietLineIsEmptyAndAnOddSpeakerIsNone() throws {
    var t = SonioxTokens()
    #expect(t.apply(try reply(#"{"tokens":[{"text":"<fin>","is_final":true}]}"#).tokens ?? []) == [SonioxLine(text: "", speaker: nil)])
    #expect(t.apply(try reply(#"{"tokens":[{"text":"Hi","is_final":true,"speaker":"x"},{"text":"<fin>","is_final":true}]}"#).tokens ?? []) == [SonioxLine(text: "Hi", speaker: nil)])
}

@Test func anErrorReplyIsKnown() throws {
    #expect(try reply(#"{"error_code":401,"error_message":"no"}"#).failed)
    #expect(try !reply(#"{"tokens":[]}"#).failed)
}

@Test func soundIsLittleEndianAndClamped() {
    #expect(Array(pcm16([0, 1, -1, 2])) == [0, 0, 0xff, 0x7f, 0x01, 0x80, 0xff, 0x7f])
}

@Test func theOpenLineHoldsOnlySpeechAndMatchesThePieceCutFromIt() {
    var seg = PauseSegmenter()
    let quiet = [Float](repeating: 0.0005, count: 16_000)
    let tone = (0..<32_000).map { 0.2 * sin(Float($0) * 0.08) }
    _ = seg.push(quiet)
    #expect(seg.openLine(from: 0).isEmpty, "silence is not sent")
    _ = seg.push(tone)
    let open = seg.openLine(from: 0)
    #expect(!open.isEmpty)
    let piece = seg.push(quiet).first
    #expect(piece.map { Array($0.samples.prefix(open.count)) == open } == true)
}

@Test func speakersAreInTheNoteAndAContinuedMeetingKeepsItsOwn() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("son-\(UUID().uuidString)")
    var s = RecordingSession(folder: folder, title: "Pond", started: Date(), deviceID: "dev-00000001", transcriptOnly: true)
    try s.add(text: "Two benches.", start: 0, end: 2, speaker: 2)
    try s.add(text: "Agreed.", start: 2, end: 3, speaker: 1)
    try s.finish(at: Date(), duration: 3)
    let note = try parseNote(Data(contentsOf: s.noteURL))
    #expect(note.speakers.map(\.name) == ["Speaker 1", "Speaker 2"])
    #expect(s.segments.map(\.speaker) == [2, 1])

    var more = RecordingSession(resuming: note, segments: s.segments, folder: folder, deviceID: "dev-00000001", now: Date())
    try more.add(text: "One more thing.", start: 0, end: 2, speaker: 1)
    #expect(more.segments.last?.speaker == nil, "Soniox's numbers start again, so they would name the wrong person")
    #expect(try parseNote(Data(contentsOf: more.noteURL)).speakers == note.speakers)
}
