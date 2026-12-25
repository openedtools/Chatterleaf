import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private func line(_ n: Int, _ start: Double, _ end: Double, _ speaker: Int64? = nil) -> Segment {
    Segment(id: "seg-\(n)", start: start, end: end, speaker: speaker, text: "Line \(n)")
}
private func turn(_ voice: String, _ start: Double, _ end: Double) -> VoiceTurn { VoiceTurn(voice: voice, start: start, end: end) }

@Test func aLineGoesToWhoeverSpeaksLongestAndNumbersFollowWhoSpeaksFirst() {
    let lines = [line(1, 0, 4), line(2, 4, 10), line(3, 11, 15)]
    let said = whoSaid(lines, turns: [turn("S9", 0, 5), turn("S2", 5, 10), turn("S9", 11, 15)])
    #expect(said == ["seg-1": 1, "seg-2": 2, "seg-3": 1])
}

@Test func aShortLineBetweenTurnsGoesWithTheOneBeforeAndALongSilentOneWithNobody() {
    let lines = [line(1, 0, 0.5), line(2, 1, 5), line(3, 6, 7), line(4, 10, 20)]
    let said = whoSaid(lines, turns: [turn("A", 1, 5)])
    #expect(said == ["seg-1": 1, "seg-2": 1, "seg-3": 1], "nobody was heard in the last line")
    #expect(whoSaid(lines, turns: []).isEmpty)
    #expect(whoSaid([], turns: [turn("A", 0, 1)]).isEmpty)
}

@Test func aLongTurnUnderManyShortOnesIsStillFound() {
    let lines = [line(1, 50, 58)]
    let turns = [turn("host", 0, 60)] + (0..<20).map { turn("other", Double($0), Double($0) + 0.5) }
    #expect(whoSaid(lines, turns: turns) == ["seg-1": 1])
}

@Test func namesStayWithTheVoicesTheyWereGivenTo() {
    let before = [line(1, 0, 10, 1), line(2, 10, 20, 2), line(3, 20, 30, 1)]
    let old = [Speaker(slot: 1, name: "Mara", person: "P1"), Speaker(slot: 2, name: "Speaker 2", person: nil), Speaker(slot: 3, name: "Tom", person: "P3")]
    // The numbers come out the other way round, and a third voice is told apart
    let after = [line(1, 0, 10, 2), line(2, 10, 20, 1), line(3, 20, 30, 3)]
    let people = speakersAfter(old, before: before, after: after)
    #expect(people.filter { $0.person == "P1" }.count == 1, "one person is one voice")
    #expect(people.first { $0.slot == 2 }?.name == "Mara")
    #expect(people.first { $0.slot == 1 }?.name == "Speaker 1")
    #expect(people.first { $0.slot == 3 }?.name == "Speaker 3")
    #expect(people.first { $0.person == "P3" }?.slot == 4, "someone added by hand is still there, and is no voice")
}

@Test func aNameWithoutAVoiceNowIsKeptAsSomeoneWhoWasThere() {
    let before = [line(1, 0, 10, 1), line(2, 10, 12, 2)]
    let old = [Speaker(slot: 1, name: "Mara", person: "P1"), Speaker(slot: 2, name: "Tom", person: "P2")]
    let people = speakersAfter(old, before: before, after: [line(1, 0, 10, 1), line(2, 10, 12, 1)])
    #expect(people == [Speaker(slot: 1, name: "Mara", person: "P1"), Speaker(slot: 2, name: "Tom", person: "P2")])
}

@Test func theFirstDetectionNumbersEveryone() {
    let lines = [line(1, 0, 4), line(2, 4, 8)]
    let people = speakersAfter([], before: lines, after: [line(1, 0, 4, 1), line(2, 4, 8, 2)])
    #expect(people.map(\.name) == ["Speaker 1", "Speaker 2"])
}

@Test func speakersAndTheirNamesAreWrittenTogether() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("who-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    var session = RecordingSession(folder: folder, title: "Test", started: Date(), deviceID: "dev-00000000", transcriptOnly: true)
    try session.add(text: "Shall we begin?", start: 0, end: 4)
    try session.add(text: "Yes, please.", start: 4, end: 8)
    try session.finish(at: Date(), duration: 8)
    let url = folder.appendingPathComponent("\(session.id).md")
    var before: [Segment] = []
    let new = try #require(try updateLocalTranscript(note: url, now: Date(), deviceID: "dev-00000000", change: { lines in
        before = lines
        let said = whoSaid(lines, turns: [turn("A", 0, 4), turn("B", 4, 8)])
        for i in lines.indices { lines[i].speaker = said[lines[i].id] }
    }, people: { $0 = speakersAfter($0, before: before, after: $1) }))
    #expect(new.segments.map(\.speaker) == [1, 2])
    let read = try parseNote(Data(contentsOf: url))
    #expect(read.speakers.map(\.name) == ["Speaker 1", "Speaker 2"])
    #expect(new.segments.map(\.text) == ["Shall we begin?", "Yes, please."], "no word is touched")
}
