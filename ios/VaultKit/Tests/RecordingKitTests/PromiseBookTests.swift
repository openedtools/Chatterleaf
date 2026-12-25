import Foundation
import Testing
@testable import RecordingKit
@testable import VaultKit

private let device = "dev-0a1b2c3d"
private func person(_ id: String, _ name: String) -> Person {
    Person(id: id, name: name, aliases: [], created: "a", updated: "a", updatedBy: device, rev: 1, mergedInto: nil, extra: [], body: "")
}
private let met = Date(timeIntervalSince1970: 1_790_000_000) // Monday 21 September 2026
private func meeting(_ id: String, _ notes: String, summary: String = "", at: Date = met) -> Note {
    var n = typedMeeting(title: id, now: at, deviceID: device)
    n.id = id
    n.body = (summary.isEmpty ? "" : "\n## Summary\n\n\(summary)\n") + "\n## Notes\n\n\(notes)\n"
    return n
}
private let people = [person("lou", "Lou Marsh"), person("me", "Sam Lee"), person("priya", "Priya Shah")]

@Test func everythingAnyoneTookOnUnderWhoTookItOn() {
    let book = PromiseBook(me: nil, people: people, notes: [
        meeting("walk", "- [ ] Send the map by Friday\n- [ ] Lou: Book the shed\n- [x] Lou: Find the key\n- [ ] Dana: Bring seeds\n- [ ] Lou and Priya: Mark the edges",
            summary: "| Owner | Task |\n| --- | --- |\n| Lou Marsh | Book the shed |\n| Lou | Paint the gate |\n| Rosa | Order the soil |\n| TBD | Fix the tap |"),
    ], now: met)
    let open = book.groups(names: ["lou": "Lou Marsh", "priya": "Priya Shah"]) { !$0.done }
    #expect(open.map(\.name) == ["You", "Lou Marsh", "Lou Marsh and Priya Shah", "Rosa", "No one named"])
    #expect(open.map { $0.promises.map(\.item.task) } == [
        ["Send the map"], ["Book the shed", "Paint the gate"], ["Mark the edges"], ["Order the soil"], ["Dana: Bring seeds", "Fix the tap"],
    ], "what the summary says again stands once, and nothing is left out")
    #expect(open.map(\.person) == [nil, "lou", nil, nil, nil])
    #expect(book.groups { _ in true }.flatMap(\.promises).count == 8)
}

@Test func yoursIsOneGroupOnceYouSaidWhoYouAre() {
    let book = PromiseBook(me: "me", people: people, notes: [
        meeting("walk", "- [ ] Send the map\n- [ ] Sam: Call the plumber", summary: "| Owner | Task |\n| --- | --- |\n| Sam Lee | Order the benches |"),
    ], now: met)
    #expect(book.groups { _ in true }.map(\.name) == ["You"])
    #expect(book.all.count == 3)
}

@Test func lateFirstAndOldOnesApart() {
    let old = met.addingTimeInterval(-200 * 86_400)
    let book = PromiseBook(me: nil, people: people, notes: [
        meeting("new", "- [ ] Water the beds\n- [ ] Send the map by Friday"), meeting("old", "- [ ] Rake the path", at: old),
    ], now: met.addingTimeInterval(10 * 86_400))
    #expect(book.groups(since: met.addingTimeInterval(-90 * 86_400)) { _ in true }.first?.promises.map(\.item.task) == ["Send the map", "Water the beds"])
    #expect(book.groups { _ in true }.first?.promises.count == 3)
}

@Test func aTickIsKnownByItsWordsAndWhoTheyAreFor() {
    let book = PromiseBook(me: nil, people: people, notes: [
        meeting("a", "- [ ] Rake\n- [ ] Rake", summary: "| Owner | Task |\n| --- | --- |\n| Lou | Paint |\n| Priya | Paint |"),
    ], now: met)
    #expect(Set(book.all.map(PromiseBook.key)).count == 4, "two lines alike, and one task for two people, are each their own")
    #expect(book.all.map(\.line) == ["Rake", "Rake", nil, nil] || book.all.prefix(2).allSatisfy { $0.line != nil })
    #expect(book.all.prefix(2).map(\.nth) == [0, 1])
}

@Test func whatASummaryAsksOfNobodyIsNotLost() {
    let book = PromiseBook(me: nil, people: people, notes: [
        meeting("walk", "x", summary: "## Action items\n- **Lou**: Book the shed [7:10]\n- Priya to write the plan by Friday\n- Measure the pond\n- None noted\n\n## Topics\n- The hall"),
    ], now: met)
    #expect(book.groups(names: ["lou": "Lou Marsh", "priya": "Priya Shah"]) { _ in true }.map { [$0.name] + $0.promises.map(\.item.task) } == [
        ["Lou Marsh", "Book the shed"], ["Priya Shah", "write the plan"], ["No one named", "Measure the pond"],
    ])
    #expect(book.all.first { $0.by == ["priya"] }?.item.due == "Friday")
}

/// Two people are called Sam, so the name alone says who; what the notes have stands once
@Test func aNameTwoPeopleHaveIsListedOnce() {
    let two = people + [person("park", "Sam Park")]
    let table = "| Owner | Task |\n| --- | --- |\n"
    func owners(_ notes: String, _ summary: String) -> [[String]] {
        PromiseBook(me: nil, people: two, notes: [meeting("walk", notes, summary: table + summary)], now: met).all.map { $0.owners.map(\.name) }
    }
    #expect(owners("- [ ] Sam and Priya: Order soil", "| Sam, Priya | Order soil |") == [["Sam", "Priya"]])
    #expect(owners("- [ ] Sam: Order soil", "| Priya | Order soil |") == [["Sam"], ["Priya"]], "somebody else took it on too")
}

@Test func returnGoesOnWithAList() {
    /// The notes after Return was pressed where "|" stands
    func typed(_ text: String) -> String {
        let at = (text as NSString).range(of: "|").location + 1
        let after = text.replacingOccurrences(of: "|", with: "\n")
        guard let more = afterReturn(after, at: at) else { return after }
        return (after as NSString).replacingCharacters(in: more.range, with: more.text)
    }
    #expect(typed("- [ ] Send the map|") == "- [ ] Send the map\n- [ ] ")
    #expect(typed("Hello\n- [x] Sam: Done it|\nMore") == "Hello\n- [x] Sam: Done it\n- [ ] \nMore", "the next box is empty")
    #expect(typed("  * One|") == "  * One\n  * ")
    #expect(typed("- [ ] One\n- [ ] |") == "- [ ] One\n", "an empty item ends the list")
    #expect(typed("- One\n- |\nMore") == "- One\n\nMore")
    #expect(typed("- [x] |Sam: Done it\nMore") == "- [ ] \n- [x] Sam: Done it\nMore", "pushed down whole")
    #expect(typed("- |Two") == "- \n- Two")
    #expect(typed("Plain words|") == "Plain words\n")
    #expect(typed("- [ ] One\n|") == "- [ ] One\n\n", "an empty line is no list")
    #expect(typed("- [ ] 🌱 Seeds| for all") == "- [ ] 🌱 Seeds\n- [ ]  for all")
}
