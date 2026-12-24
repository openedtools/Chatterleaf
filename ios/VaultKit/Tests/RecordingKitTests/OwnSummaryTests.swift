// The person's own summary: written, pasted or changed by hand (the owner's request, 2026-12-23)

import Foundation
import Testing
import VaultKit
@testable import RecordingKit

private let now = Date(timeIntervalSince1970: 1_790_000_000)
private let me = "dev-0a1b2c3d"

private func meeting(_ notes: String) -> Note {
    var note = typedMeeting(title: "Pond committee", now: now, deviceID: me)
    setNotes(&note, text: notes, now: now, deviceID: me)
    return note
}

@Test func aPastedSummaryIsKeptAsMineAndSurvivesTheFile() throws {
    var note = meeting("- [ ] me: order the benches")
    #expect(setOwnSummary(&note, text: "```markdown\n## Summary\nTwo benches.\n\n## Notes\nFrom the AI.\n```\n", now: now, deviceID: me))
    let back = try parseNote(Data(renderNote(note).utf8))
    #expect(isOwnSummary(back) && back.summary?.model == nil)
    #expect(bodySections(back.body).notes == "- [ ] me: order the benches", "headings in what was pasted never reach the notes")
    #expect(bodySections(back.body).summary == "### Summary\nTwo benches.\n\n### Notes\nFrom the AI.")
}

@Test func changingASummaryKeepsWhichModelBeganIt() {
    var note = meeting("Hall costs")
    setSummary(&note, markdown: "Two benches.", model: "claude-x", now: now, deviceID: me)
    #expect(!isOwnSummary(note))
    let rev = note.rev
    #expect(!setOwnSummary(&note, text: "Two benches.\n", now: now, deviceID: me) && note.rev == rev, "nothing changed, nothing written")
    #expect(setOwnSummary(&note, text: "Three benches.", now: now, deviceID: me))
    #expect(isOwnSummary(note) && note.summary?.model == "claude-x")
    #expect(setOwnSummary(&note, text: "Four benches.", now: now, deviceID: me))
    #expect(note.extra.filter { $0.0 == "summary_by" }.count == 1)
    setSummary(&note, markdown: "Made again.", model: "claude-x", now: now, deviceID: me)
    #expect(!isOwnSummary(note), "made again by a model, it is the model's")
}

@Test(arguments: ["", "Hall costs\n\n- [x] me: call Lou"]) func clearingASummaryLeavesTheNotes(notes: String) {
    var note = meeting(notes)
    let body = note.body
    setOwnSummary(&note, text: "Two benches.", now: now, deviceID: me)
    #expect(setOwnSummary(&note, text: "  \n", now: now, deviceID: me))
    #expect(bodySections(note.body).summary == nil && note.summary == nil && !isOwnSummary(note))
    #expect(note.body == body)
}
