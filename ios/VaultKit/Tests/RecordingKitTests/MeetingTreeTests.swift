// The sidebar's meeting tree and its search (spec-ipad.md F-PAD-4, 5). All content is made up.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private func meeting(_ title: String, day: Int, lines: [String] = [], body: String = "") -> VaultMeeting {
    let when = String(format: "2026-11-%02dT10:00:00.000Z", day)
    let note = Note(
        id: newULID(at: Date(timeIntervalSince1970: Double(day) * 86_400)), title: title, created: when, updated: when, updatedBy: "dev-0a1b2c3d", rev: 1,
        started: when, ended: when, durationS: 60, language: nil, source: "recorded", mode: "transcript_only", speakers: [], transcript: nil, summary: nil,
        audio: AudioMeta(retention: "keep", expires: nil, state: "none", deletedAt: nil), extra: [], body: body)
    let segments = lines.enumerated().map { Segment(id: "seg-\($0.offset + 1)", start: Double($0.offset * 10), end: Double($0.offset * 10 + 5), speaker: nil, text: $0.element) }
    return VaultMeeting(note: note, folderID: nil, segments: segments)
}

private func folder(_ id: String, _ name: String) -> Folder {
    Folder(id: id, name: name, created: "2026-11-01T10:00:00.000Z", updated: "2026-11-01T10:00:00.000Z", updatedBy: "dev-0a1b2c3d")
}

@Test func theTreeHasFoldersWithTheirMeetingsThenTheRestNewestFirst() {
    let old = meeting("Old walk", day: 2), new = meeting("New walk", day: 9), loose = meeting("Loose", day: 5)
    let homes = [old.id: "F1", new.id: "F1"]
    let tree = MeetingTree(meetings: [old, loose, new], folders: [folder("F1", "Garden Club"), folder("F2", "Choir")]) { homes[$0.id] }
    #expect(tree.folders.map(\.folder.name) == ["Garden Club", "Choir"], "an empty folder still shows")
    #expect(tree.folders[0].meetings.map(\.note.title) == ["New walk", "Old walk"])
    #expect(tree.folders[1].meetings.isEmpty)
    #expect(tree.unfiled.map(\.note.title) == ["Loose"])
}

@Test func aMeetingWhoseFolderIsGoneIsNotLost() {
    let m = meeting("Orphan", day: 3)
    let tree = MeetingTree(meetings: [m], folders: []) { _ in "GONE" }
    #expect(tree.unfiled.map(\.note.title) == ["Orphan"])
}

@Test func searchFindsWhatWasSaidAndShowsIt() {
    let pond = meeting("Committee", day: 2, lines: ["Welcome everyone.", "The heron took another goldfish on Tuesday."])
    let hits = searchMeetings("goldfish", in: [pond, meeting("Choir", day: 3)]) { _ in nil }
    #expect(hits.map(\.meeting.note.title) == ["Committee"])
    #expect(hits.first?.snippet == "The heron took another goldfish on Tuesday.")
    #expect(hits.first?.sought == Sought(word: "goldfish", place: .transcript(1)))
}

@Test func searchFindsNotesAndSummaries() {
    let m = meeting("Walk", day: 2, body: "\n## Summary\n\nBuy one bench.\n\n## Notes\n\nAsk Sam about the gate.\n")
    #expect(searchMeetings("gate", in: [m]) { _ in nil }.first?.snippet == "Ask Sam about the gate.")
    #expect(searchMeetings("bench", in: [m]) { _ in nil }.first?.snippet == "Buy one bench.")
    #expect(searchMeetings("gate", in: [m]) { _ in nil }.first?.sought == Sought(word: "gate", place: .notes))
    #expect(searchMeetings("walk bench", in: [m]) { _ in nil }.first?.sought == Sought(word: "bench", place: .summary), "the word the name does not have")
}

@Test func aTitleMatchComesBeforeAMatchInTheTranscriptAndNeedsNoSnippet() {
    let said = meeting("Committee", day: 9, lines: ["The budget is fine."])
    let named = meeting("Budget review", day: 1)
    let hits = searchMeetings("budget", in: [said, named]) { _ in nil }
    #expect(hits.map(\.meeting.note.title) == ["Budget review", "Committee"])
    #expect(hits[0].snippet == nil && hits[0].sought == nil)
}

@Test func everyWordHasToBeSomewhereInTheMeeting() {
    let m = meeting("Budget review", day: 1, lines: ["Sam will order the benches."])
    #expect(searchMeetings("budget benches", in: [m]) { _ in nil }.count == 1, "one word in the title, one in the transcript")
    #expect(searchMeetings("budget heron", in: [m]) { _ in nil }.isEmpty)
    #expect(searchMeetings("garden", in: [m]) { _ in "Garden Club" }.count == 1, "the folder's name counts")
}

@Test func searchIgnoresCaseAndAccents() {
    let m = meeting("Café plans", day: 1)
    #expect(searchMeetings("CAFE", in: [m]) { _ in nil }.count == 1)
}

@Test func aLongLineIsCutAroundTheMatch() throws {
    let line = String(repeating: "word ", count: 60) + "heron " + String(repeating: "tail ", count: 60)
    let snippet = try #require(searchMeetings("heron", in: [meeting("Long", day: 1, lines: [line])]) { _ in nil }.first?.snippet)
    #expect(snippet.contains("heron"))
    #expect(snippet.count <= 122)
    #expect(snippet.hasPrefix("…") && snippet.hasSuffix("…"))
}

@Test func anEmptySearchFindsNothing() {
    #expect(searchMeetings("   ", in: [meeting("Walk", day: 1)]) { _ in nil }.isEmpty)
}
