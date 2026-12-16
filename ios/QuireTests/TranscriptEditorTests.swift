// Correcting a transcript on the phone (the desktop's PL5 and PW2): the draft, where a correction
// is written, and that each line's first text is kept for undoing. All content is made up.

import Foundation
import RecordingKit
import Testing
import VaultKit
@testable import Quire

private let device = "dev-0a1b2c3d"
private func temp(_ name: String) -> URL { FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)") }

private func folder(vault: Bool) throws -> URL {
    let url = temp("correct")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    if vault {
        let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: device)
        try Data(renderMarker(marker).utf8).write(to: url.appendingPathComponent("quire-format.json"))
    }
    return url
}

private func record(in local: URL) throws -> (id: String, lines: [Segment]) {
    var session = RecordingSession(folder: local, title: "Benches", started: Date(), deviceID: device, transcriptOnly: true, retention: .d7)
    try session.add(text: "Two benchs by the pond.", start: 0, end: 2)
    try session.add(text: "The benchs need paint.", start: 3, end: 5)
    try session.finish(at: Date(), duration: 10)
    return (session.id, session.segments)
}

@Test func aDraftCountsReplacesAndUndoesThem() throws {
    let lines = try record(in: try folder(vault: false)).lines
    var draft = TranscriptDraft(saved: lines, firsts: [:])
    draft.set(lines[0], "Three benchs by the pond.")
    #expect(draft.replaced("benchs", with: "benches", ReplaceOptions()).count == 2)
    draft.replace("benchs", with: "benches", ReplaceOptions())
    #expect(draft.text(lines[0]) == "Three benches by the pond.")
    draft.undoReplace()
    #expect(draft.text(lines[0]) == "Three benchs by the pond.", "a hand correction before the replace stays")
    #expect(draft.text(lines[1]) == lines[1].text)
    draft.set(lines[0], lines[0].text)
    #expect(draft.toSave.isEmpty, "back to what is saved is no change")
    draft.set(lines[1], "  ")
    #expect(draft.toSave.isEmpty, "a line is never emptied")
}

@Test func aCorrectionFollowsTheMeetingIntoTheVaultAndCanBeUndone() throws {
    let local = try folder(vault: true), vault = try folder(vault: true), bases = temp("bases"), firsts = FirstTexts(file: temp("firsts"))
    let (id, lines) = try record(in: local)
    func correct(_ text: String) -> (note: Note?, segments: [Segment]?, problem: String?) {
        applyCorrection(id, lines: [lines[0].id: text], local: local, vaultRoot: vault, deviceID: device, basesFile: bases, firsts: firsts)
    }
    #expect(correct("Two benches by the pond.").segments?.first?.text == "Two benches by the pond.")
    _ = housekeep(local: local, vaultRoot: vault, vaultChosen: true, now: Date(), latestSeen: nil, confirmed: [], deviceID: device, basesFile: bases,
                  folders: PendingFolders(defaults: UserDefaults(suiteName: "correct-\(UUID().uuidString)")!))
    #expect(try VaultReader(root: local).read().meetings.isEmpty, "it has moved")
    #expect(correct("Two new benches by the pond.").problem == nil)
    let meeting = try #require(try VaultReader(root: vault).read().meetings.first)
    #expect(meeting.segments?.map(\.text) == ["Two new benches by the pond.", "The benchs need paint."])
    #expect(firsts.of(id) == [lines[0].id: "Two benchs by the pond."], "the very first text, not the one between")
    #expect(correct("Two benchs by the pond.").problem == nil)
    #expect(firsts.of(id).isEmpty, "undone: no longer marked")

    // Replaced files stay a week for other devices, then go
    func files() throws -> Int { try FileManager.default.contentsOfDirectory(atPath: vault.path).filter { $0.hasSuffix(".transcript.json") }.count }
    #expect(try files() == 3, "two replaced, one in use")
    let replaced = ReplacedTranscripts(beside: bases)
    replaced.sweep(VaultWriter(root: vault), now: Date().addingTimeInterval(6 * 86_400))
    #expect(try files() == 3, "two replaced, one in use")
    replaced.sweep(VaultWriter(root: vault), now: Date().addingTimeInterval(8 * 86_400))
    #expect(try files() == 1)
    #expect(try VaultReader(root: vault).read().meetings.first?.segments?.count == 2)
}

@Test func anotherDevicesTranscriptIsNotCorrected() throws {
    let local = try folder(vault: false), vault = try folder(vault: true)
    let (id, lines) = try record(in: local)
    let theirs = try VaultWriter(root: vault).moveIn(note: local.appendingPathComponent("\(id).md"), folderID: nil)
    let before = try Data(contentsOf: vault.appendingPathComponent(theirs.path))
    let result = applyCorrection(id, lines: [lines[0].id: "Changed"], local: local, vaultRoot: vault, deviceID: "dev-99999999", basesFile: temp("bases"), firsts: FirstTexts(file: temp("firsts")))
    #expect(result.note == nil && result.problem != nil)
    #expect(try Data(contentsOf: vault.appendingPathComponent(theirs.path)) == before)
}
