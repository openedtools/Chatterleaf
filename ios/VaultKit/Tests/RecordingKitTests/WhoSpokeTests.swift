import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private func line(_ n: Int, _ start: Double, _ end: Double, _ speaker: Int64? = nil) -> Segment {
    Segment(id: "seg-\(n)", start: start, end: end, speaker: speaker, text: "Line \(n)")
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
        for i in lines.indices { lines[i].speaker = Int64(i + 1) }
    }, people: { $0 = speakersAfter($0, before: before, after: $1) }))
    #expect(new.segments.map(\.speaker) == [1, 2])
    let read = try parseNote(Data(contentsOf: url))
    #expect(read.speakers.map(\.name) == ["Speaker 1", "Speaker 2"])
    #expect(new.segments.map(\.text) == ["Shall we begin?", "Yes, please."], "no word is touched")
}
