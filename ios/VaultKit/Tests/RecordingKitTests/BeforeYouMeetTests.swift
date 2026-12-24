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

// ===== What was typed =====

private let met = Date(timeIntervalSince1970: 1_790_000_000) // Monday 21 September 2026
private func typed(_ title: String, _ there: [String], _ notes: String, summary: String = "") -> Note {
    var n = note(title, there, summary)
    n.body += "\n## Notes\n\n\(notes)\n"
    return n
}

@Test func typedNotesCountAsMuchAsSummaries() {
    let all = [
        typed("d", ["me", "lou"], "Decision: plant in April\n[ ] Lou: buy seed\n[ ] me: clear the bed\n[x] Lou: ring the hall\n[ ] Robin: bring tea\nFrost is late"),
        typed("c", ["lou"], "- [ ] Lou Marsh: find the key by Friday\n[ ] Lou and me: mark the edges", summary: "## Decisions\n- Two benches\n\n" + table([("Lou Marsh", "Find the key."), ("Sam Lee", "Order tea")])),
        typed("b", ["priya"], "[ ] me: not about them"),
    ]
    let before = BeforeYouMeet(["lou"], me: "me", people: people, notes: all, now: met.addingTimeInterval(10 * 86_400))
    #expect(before.theirs.map(\.item.task) == ["find the key", "buy seed", "mark the edges"], "the late one first, the ticked one gone, and a summary's repeat once")
    #expect(before.theirs.map(\.late) == [true, false, false])
    // "Due tomorrow" says nothing weeks later: what is late has its day
    #expect(before.theirs.map { $0.day.map { Calendar.current.component(.day, from: $0) } } == [25, nil, nil])
    #expect(before.yours.map(\.item.task) == ["clear the bed", "Order tea"])
    #expect(before.earlier.map(\.decisions) == [["plant in April"], ["Two benches"]])
    #expect(before.opening == ["Frost is late"])
}

@Test func yourOwnTypedPromisesNeedNobodyMarkedAsYou() {
    let before = BeforeYouMeet(["lou"], me: nil, people: people, notes: [typed("a", ["lou"], "[ ] me: clear the bed")])
    #expect(before.yours.map(\.item.task) == ["clear the bed"])
}

@Test func aRenameKeepsWhatWasPromisedUnderTheOldName() {
    // Renamed from Lou Marsh; the meeting's own list, and the person's file, still say the old name
    var renamed = people.filter { $0.id != "lou2" }
    renamed[0].name = "Louisa Field"
    var old = typed("a", ["lou"], "[ ] Lou: buy seed", summary: table([("Lou Marsh", "Book the shed")]))
    old.speakers[0].name = "Lou Marsh"
    #expect(BeforeYouMeet(["lou"], me: "me", people: renamed, notes: [old]).theirs.map(\.item.task) == ["buy seed", "Book the shed"])
    old.speakers[0].name = "Louisa Field"
    #expect(BeforeYouMeet(["lou"], me: "me", people: renamed, notes: [old]).theirs.isEmpty)
    renamed[0].aliases = ["Lou Marsh"]
    #expect(BeforeYouMeet(["lou"], me: "me", people: renamed, notes: [old]).theirs.map(\.item.task) == ["buy seed", "Book the shed"])
    // Somebody else has that name now: nobody is guessed, and the whole old name is theirs by right
    let other = renamed + [person("new", "Lou Marsh")]
    #expect(BeforeYouMeet(["lou"], me: "me", people: other, notes: [old]).theirs.isEmpty)
    #expect(BeforeYouMeet(["new"], me: "me", people: other, notes: [old]).theirs.map(\.item.task) == ["buy seed", "Book the shed"])
}

@Test func aSummaryFromTheComputerListsPromisesByName() {
    let md = "## Action Items\n- **Sam**: Order two benches (due Friday) [7:10]\n- [ ] **Lou and Priya**: Fix the tap\n- **Unassigned**: order tea\n- None noted\n\n## Topics\n- **Budget**: spent"
    #expect(actionItems(md) == [ActionItem(owner: "Sam", task: "Order two benches", due: "Friday"), ActionItem(owner: "Lou and Priya", task: "Fix the tap", due: nil)])
}
