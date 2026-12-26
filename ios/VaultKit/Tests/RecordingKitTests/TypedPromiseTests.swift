// What typed notes say was promised and decided: the desktop's cases (desktop/src-tauri/src/
// typed_tests.rs and desktop/tests/unit/typed.test.ts), so both apps read a note alike.

import Foundation
import Testing
@testable import RecordingKit
@testable import VaultKit

private struct Told: Equatable {
    let whose: String, task: String, due: String?, done: Bool
    init(_ whose: String, _ task: String, _ due: String? = nil, _ done: Bool = false) { (self.whose, self.task, self.due, self.done) = (whose, task, due, done) }
}

private func told(_ markdown: String) -> [Told] {
    noted(markdown) { ["lou", "sam", "mary ann", "dana reed", "finch, ada"].contains($0.lowercased()) }.map { n in
        let whose = switch n.whose { case .mine: ""; case .unsure: "?"; case let .theirs(who): who.joined(separator: "+") }
        return Told(whose, n.task, n.due, n.done)
    }
}

@Test func aBoxedLineIsAPromiseWithOrWithoutANameAMarkOrADay() {
    #expect(told("[ ] me: send Priya the budget by Fri") == [Told("", "send Priya the budget", "Fri")])
    #expect(told("- [ ] Lou: chase the hall contract") == [Told("Lou", "chase the hall contract")])
    #expect(told("- [x] **Dana Reed**: order tea (due 14 January)") == [Told("Dana Reed", "order tea", "14 January", true)])
    #expect(told("[] Lou and me: paint the gate by end of March.") == [Told("Lou+me", "paint the gate", "end of March")])
    #expect(told("  * [ ] mary ann: call back") == [Told("mary ann", "call back")])
    #expect(told("[ ] Finch, Ada: buy seed") == [Told("Finch, Ada", "buy seed")])
    #expect(told("- [ ] Lou: ring\r\n- [ ] me: call\r\n") == [Told("Lou", "ring"), Told("", "call")])
    // As the desktop's editor escapes it, with a link as its words
    #expect(told(#"- \[ \] me: send budget\_2026.xlsx and [the plan](https://example.com/a)"#) == [Told("", "send budget_2026.xlsx and the plan")])
    #expect(told("Lou will chase it\n[image 3f2a9c1b]\n[ ]\n- [ ] Lou:\n[link](x)\n[x](https://example.com)").isEmpty)
}

@Test func nobodyIsGuessedFromWordsThatOnlyLookLikeAName() {
    for own in ["book the room", "book the room: the big one", "URGENT: call the bank", "Friday: call the bank", "\u{c608}\u{c0b0} \u{bcf4}\u{b0b4}\u{ae30}: now", "call Sam at 10:30"] {
        #expect(told("[ ] \(own)") == [Told("", own)], "\(own)")
    }
    for unsure in ["\u{c9c0}\u{bbfc}: book it", "Budget: send it to Lou", "Robin: bring tea"] {
        #expect(told("[ ] \(unsure)") == [Told("?", unsure)], "\(unsure)")
    }
}

@Test func bySomeoneOrSomeAmountIsNoDay() {
    for whole in ["get it checked by Sam", "get it signed by Mary", "get it approved by Marcus", "get it approved by Jan", "have it read by May", "cut costs by 10%", "expand by 3 markets", "drop by the end"] {
        #expect(byWhen(whole) == (whole, nil), "\(whole)")
    }
    for day in ["Friday", "Friday morning", "next Tuesday", "14 January", "Jan 14th", "3 May 2027", "end of the week", "March", "2026-12-09", "5pm", "Mon 14 Dec"] {
        #expect(byWhen("send it by \(day).") == ("send it", day), "\(day)")
    }
}

@Test func decisionsAreReadAndTheOpeningLeavesThemOut() {
    let notes = "# Budget\n- Decision: visit on 14 January\nDecided: two benches\n[ ] me: write it up\nRain expected\nThe decision was hard\nDecision:\n[image 1]"
    #expect(notedDecisions(notes) == ["visit on 14 January", "two benches"])
    #expect(opening(notes, 5) == ["Budget", "Rain expected", "The decision was hard", "Decision:"])
    #expect(opening(notes, 1) == ["Budget"])
}

@Test func howNotesBeginTellsUnnamedMeetingsApart() {
    #expect(firstWords("\n[image 3f2a9c1b]\n- [ ] me: send budget\\_2026") == "me: send budget_2026")
    #expect(firstWords("## Sports day") == "Sports day")
    #expect(firstWords("1. Tea") == "Tea")
    #expect(firstWords(" \n---") == nil)
    #expect(firstWords(String(repeating: "\u{e9}", count: 70))?.count == 61)
}

@Test func aTickChangesThatBoxAndNothingElseHoweverTheLineIsWritten() {
    let notes = "see budget_2026 *now*\n- [ ] me: send budget_2026.xlsx\n* [ ] Lou: star\n+ [ ] me: plus\n- [] me: empty\n  - [ ] me: under\n[ ] me: read [the plan](https://example.com/a)\n- [ ] me: read [draft] two\n- [ ] **Lou**: a * b\n[ ] me: _soft_ words"
    let all = noted(notes) { _ in true }
    #expect(all.count == 9)
    var (now, want) = (notes, notes)
    for p in all {
        now = ticked(now, line: p.line, nth: p.nth, done: true) ?? ""
        let first = want.firstRange(of: /\[ ?\](?= )/)!
        want.replaceSubrange(first, with: "[x]")
        #expect(now == want)
    }
    #expect(noted(now) { _ in true }.allSatisfy { $0.done })
    #expect(ticked(now, line: "me: under", nth: 0, done: false)?.contains("  - [ ] me: under") == true)
    #expect(ticked(now, line: "gone", nth: 0, done: true) == nil)
    #expect(ticked(#"- \[ \] me: call"#, line: "me: call", nth: 0, done: true) == #"- \[x\] me: call"#)
}

@Test func ofTwoLinesAlikeTheOneTickedIsTicked() {
    let notes = "Monday\n- [ ] me: chase\nTuesday\n- [ ] me: chase"
    let p = noted(notes) { _ in true }[1]
    #expect(p.nth == 1)
    #expect(ticked(notes, line: p.line, nth: 1, done: true) == "Monday\n- [ ] me: chase\nTuesday\n- [x] me: chase")
}

@Test func aTickInAMeetingKeepsEveryOtherByteOfIt() throws {
    var note = typedMeeting(title: "Garden walk", now: Date(timeIntervalSince1970: 1_790_000_000), deviceID: "dev-0a1b2c3d")
    // The same words in the summary are not the note's
    let summary = "\r\n## Summary\r\n\r\n- [ ] me: call\r\n"
    note.body = summary + "\r\n## Notes\r\n\r\nRain  \r\n- [ ] me: call\r\n\r\n\r\n"
    let rev = note.rev
    #expect(tickNote(&note, line: "me: call", nth: 0, done: true, now: Date(), deviceID: "dev-0a1b2c3d"))
    #expect(note.body == summary + "\r\n## Notes\r\n\r\nRain  \r\n- [x] me: call\r\n\r\n\r\n")
    #expect(note.rev == rev + 1)
    #expect(!tickNote(&note, line: "me: call", nth: 0, done: true, now: Date(), deviceID: "dev-0a1b2c3d"), "ticked already")
    #expect(!tickNote(&note, line: "gone", nth: 0, done: true, now: Date(), deviceID: "dev-0a1b2c3d"))
    #expect(note.rev == rev + 1)
}

/// The line at `at` marked, as the whole text
private func marked(_ text: String, _ at: Int, _ mark: LineMark, _ people: [String] = []) -> String {
    let change = markLine(text, at: at, as: mark, people: people)
    return (text as NSString).replacingCharacters(in: change.range, with: change.text)
}

@Test func aLineBecomesAPromiseOrADecisionAndKeepsItsWords() {
    #expect(marked("", 0, .promise("me")) == "- [ ] me: ")
    #expect(marked("one\nchase the hall\nthree", 6, .promise("Lou")) == "one\n- [ ] Lou: chase the hall\nthree")
    #expect(marked("- two benches", 13, .decision) == "- Decision: two benches")
    #expect(marked("- [x] two benches", 3, .decision) == "- Decision: two benches")
    #expect(marked("- [x] Lou: call", 3, .promise("me"), ["Lou"]) == "- [x] me: call", "another name gives way and the tick stays")
    #expect(marked("- [ ] me: call", 3, .promise("me")) == "call", "marked the same way again, it is plain")
    #expect(marked("Decision: tea", 3, .decision) == "tea")
    #expect(marked("call", 0, .promise(nil)) == "- [ ] call")
    #expect(marked("[image 1]", 0, .decision) == "[image 1]")
    // Places count as the text field counts them
    #expect(marked("\u{1F33F}\u{1F33F}\ncall", 5, .promise("me")) == "\u{1F33F}\u{1F33F}\n- [ ] me: call")
}

@Test func aDueDayIsOnlySaidWhenItIsCertain() throws {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = .gmt
    // A Thursday
    let met = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 3, hour: 12)))
    func day(_ due: String) -> String? {
        dueDay(due, met: met, calendar: calendar).map { let c = calendar.dateComponents([.year, .month, .day], from: $0); return "\(c.year!)-\(c.month!)-\(c.day!)" }
    }
    for (due, want) in [("today", "2026-12-3"), ("tomorrow", "2026-12-4"), ("Friday", "2026-12-4"), ("Thu", "2026-12-10"), ("by Mon 14 Dec", "2026-12-14"), ("Jan 14th", "2027-1-14"),
                        ("3 May 2027", "2027-5-3"), ("2026-12-09", "2026-12-9"), ("1 Dec", "2026-12-1")] { #expect(day(due) == want, "\(due)") }
    for vague in ["next week", "March", "end of March", "31 June", "5pm", "soon", "", "2026-13-40"] { #expect(day(vague) == nil, "\(vague)") }
    #expect(isOverdue("Friday", met: met, now: met.addingTimeInterval(2 * 86_400), calendar: calendar))
    #expect(!isOverdue("Friday", met: met, now: met.addingTimeInterval(86_400), calendar: calendar), "not on the day itself")
}

@Test func anUnnamedMeetingShowsHowItsNotesBegin() {
    var note = typedMeeting(title: defaultRecordingTitle(Date()), now: Date(), deviceID: "dev-0a1b2c3d")
    let plain = meetingLabel(note).title
    note.body = "\n## Notes\n\nFrost is late\nmore\n"
    #expect(plain != "Frost is late" && meetingLabel(note).title == "Frost is late" && meetingLabel(note).unnamed)
    note.title = "Garden walk"
    #expect(meetingLabel(note).title == "Garden walk")
}

@Test func notesAreShownInOrderWithTheirBoxes() {
    let notes = "# Garden\nRain  \n- [ ] me: **call**\n  - [x] me: call\r\n- [ ]\nLast"
    #expect(noteParts(notes) == [
        .text("# Garden\nRain  "), .box(NoteBox(words: "me: **call**", line: "me: call", nth: 0, done: false, depth: 0)),
        .box(NoteBox(words: "me: call", line: "me: call", nth: 1, done: true, depth: 1)), .text("- [ ]\nLast"),
    ])
    #expect(noteParts("") == [])
    // Every box shown is one a tick finds
    for case let .box(box) in noteParts(notes) { #expect(ticked(notes, line: box.line, nth: box.nth, done: !box.done) != notes) }
}
