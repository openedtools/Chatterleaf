import Foundation
import Testing
@testable import RecordingKit
@testable import VaultKit

private let device = "dev-0a1b2c3d"
private func person(_ id: String, _ name: String) -> Person {
    Person(id: id, name: name, aliases: [], created: "a", updated: "a", updatedBy: device, rev: 1, mergedInto: nil, extra: [], body: "")
}
private func note(_ title: String, _ people: [String], _ body: String) -> Note {
    var n = typedMeeting(title: title, now: Date(timeIntervalSince1970: 1_790_000_000), deviceID: device)
    n.id = title
    n.speakers = people.enumerated().map { Speaker(slot: Int64($0 + 1), name: $1, person: $1) }
    n.body = body.isEmpty ? "" : "\n## Summary\n\n\(body)\n"
    return n
}
private func table(_ rows: [(String, String)]) -> String { "| Owner | Task |\n| --- | --- |\n" + rows.map { "| \($0.0) | \($0.1) |" }.joined(separator: "\n") }

private let people = [person("lou", "Lou Marsh"), person("lou2", "lou marsh"), person("me", "Sam Lee"), person("priya", "Priya Shah")]
private let notes = [
    note("d", ["me", "lou"], table([("Sam Lee", "Order the benches"), ("Lou Marsh", "Book the shed"), ("Sam and Lou", "Mark the edges")])),
    note("c", ["me", "priya"], "## Decisions\n- Not theirs\n\n" + table([("Sam Lee", "Call the plumber"), ("Lou Marsh", "Find the key")])),
    note("b", ["me", "lou2", "priya"], "## Decisions\n\n- **Two** benches [7:10]\n- None noted\n"), note("a", ["lou"], ""), note("0", ["lou"], "## Decisions\n- Long ago"),
]

@Test func whereYouLeftOffWithSomeone() {
    let before = BeforeYouMeet(["lou"], me: "me", people: people, notes: notes)
    #expect(before.together == ["d", "b", "a", "0"], "both files of one person count")
    #expect(before.earlier == [Earlier(id: "b", decisions: ["Two benches"])], "only the last three meetings")
    #expect(before.theirs.map(\.item.task) == ["Book the shed", "Mark the edges", "Find the key"], "also from a meeting they missed")
    #expect(before.yours.map(\.item.task) == ["Order the benches"], "not what you took on without them, and shared things once")
}

@Test func severalPeopleAndNobody() {
    #expect(BeforeYouMeet(["lou", "priya"], me: "me", people: people, notes: notes).together == ["b"])
    #expect(BeforeYouMeet([], me: "me", people: people, notes: notes) == BeforeYouMeet())
    #expect(BeforeYouMeet(["me", "gone"], me: "me", people: people, notes: notes) == BeforeYouMeet(), "yourself is not someone to meet")
    #expect(BeforeYouMeet(["lou"], me: nil, people: people, notes: notes).yours.isEmpty)
}
