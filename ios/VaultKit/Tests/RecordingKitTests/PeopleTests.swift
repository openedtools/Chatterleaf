// Naming people, the leaf and the people web (plan Phase Y), with made-up people only.

import Foundation
import Testing
@testable import RecordingKit
@testable import VaultKit

private let device = "dev-0a1b2c3d"
private let now = Date(timeIntervalSince1970: 1_790_000_000)

private func tempDir() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("people-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func vault() throws -> VaultWriter {
    let root = try tempDir()
    let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: now), created: timestampString(now), createdBy: "dev-desktop1")
    try Data(renderMarker(marker).utf8).write(to: root.appendingPathComponent("quire-format.json"))
    return VaultWriter(root: root)
}

private func person(_ id: String, _ name: String, into: String? = nil) -> Person {
    Person(id: id, name: name, aliases: [], created: "a", updated: "a", updatedBy: device, rev: 1, mergedInto: into, extra: [], body: "")
}

private func meeting(_ day: Int, _ people: [String], folder: String? = nil) throws -> (note: Note, folder: String?) {
    let at = now.addingTimeInterval(Double(day) * 86_400)
    var note = RecordingSession(folder: try tempDir(), title: "M\(day)", started: at, deviceID: device, transcriptOnly: true, retention: .d7).note(sidecar: nil)
    note.speakers = people.enumerated().map { Speaker(slot: Int64($0 + 1), name: $1, person: $1) }
    return (note, folder)
}

private let lines = [
    Segment(id: "1", start: 0, end: 2, speaker: 1, text: "Two benches."), Segment(id: "2", start: 3, end: 5, speaker: 2, text: "By the pond."),
]

@Test func theLeafIsTheDesktopsLeaf() throws {
    struct Fixture: Decodable { let lines: [[Double]], rhythm: [Double], vein: String }
    let file = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../shared/leaf.json")
    let fixture = try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: file))
    let rhythm = try #require(leafRhythm(fixture.lines.map { ($0[0], $0[1], Int($0[2])) }))
    for (a, b) in zip(rhythm, fixture.rhythm) { #expect(abs(a - b) < 0.00001) }
    #expect(leafVein(rhythm) == fixture.vein)
    #expect(leafRhythm(of: []) == nil)
}

@Test func folderColoursFollowTheOrderTheyWereMade() {
    let a = Folder(id: "Z", name: "Garden", created: "2026-01-01T00:00:00.000Z", updated: "", updatedBy: device)
    let b = Folder(id: "A", name: "Council", created: "2026-02-01T00:00:00.000Z", updated: "", updatedBy: device)
    #expect(folderOrder("Z", in: [b, a]) == 0)
    #expect(folderOrder("A", in: [b, a]) == 1)
    #expect(folderOrder(nil, in: [a]) == nil)
    #expect(folderOrder("gone", in: [a]) == nil)
}

@Test func aSpeakerIsNamedAndSomeoneIsAdded() throws {
    var note = try meeting(0, []).note
    let rev = note.rev
    note.speakers = [Speaker(slot: 1, name: "Speaker 1", person: nil), Speaker(slot: 2, name: "Speaker 2", person: nil)]
    namePerson(&note, slot: 2, person: ("p1", "Alex Rivera"), segments: lines, now: now, deviceID: device)
    #expect(note.speakers[1] == Speaker(slot: 2, name: "Alex Rivera", person: "p1"))
    #expect(note.rev == rev + 1)
    // Someone with no voice told apart gets a number no line has
    namePerson(&note, slot: nil, person: ("p2", "Sam Lee"), segments: lines, now: now, deviceID: device)
    #expect(note.speakers.last == Speaker(slot: 3, name: "Sam Lee", person: "p2"))
    namePerson(&note, slot: nil, person: ("p2", "Sam Lee"), segments: lines, now: now, deviceID: device)
    #expect(note.speakers.count == 3, "nobody is added twice")
    // Then their voice is named: they are in the meeting once
    namePerson(&note, slot: 1, person: ("p2", "Sam Lee"), segments: lines, now: now, deviceID: device)
    #expect(note.speakers.map(\.slot) == [1, 2])
    unnamePerson(&note, slot: 1, segments: lines, now: now, deviceID: device)
    #expect(note.speakers[0] == Speaker(slot: 1, name: "Speaker 1", person: nil))
    namePerson(&note, slot: nil, person: ("p3", "Kim"), segments: lines, now: now, deviceID: device)
    unnamePerson(&note, slot: 3, segments: lines, now: now, deviceID: device)
    #expect(note.speakers.count == 2, "someone added by hand leaves")
    #expect(try parseNote(Data(renderNote(note).utf8)) == note)
}

@Test func peopleAddedBeforeRecordingNeverTakeAVoice() throws {
    var note = try meeting(0, []).note
    note.source = "typed"
    namePerson(&note, slot: nil, person: ("p1", "Alex Rivera"), segments: [], now: now, deviceID: device)
    var session = RecordingSession(recordingInto: note, folder: try tempDir(), deviceID: device, transcriptOnly: true, retention: .d7, now: now)
    try session.add(text: "Hello.", start: 0, end: 1, speaker: 1)
    try session.add(text: "Hi.", start: 1, end: 2, speaker: 2)
    let after = try parseNote(Data(contentsOf: session.noteURL))
    #expect(after.speakers == [Speaker(slot: 1, name: "Speaker 1", person: nil), Speaker(slot: 2, name: "Speaker 2", person: nil), Speaker(slot: 3, name: "Alex Rivera", person: "p1")])
}

@Test func aPersonIsAFileOnlyItsOwnDeviceRenames() throws {
    let writer = try vault()
    let made = try writer.createPerson(named: "  Alex \n Rivera ", deviceID: device, now: now)
    #expect(made.name == "Alex Rivera")
    #expect(try VaultReader(root: writer.root).read().people == [made])
    #expect(throws: VaultWriteError.emptyName) { try writer.createPerson(named: " ", deviceID: device, now: now) }
    try writer.renamePerson(made.id, to: "Alex Riviera", deviceID: device, now: now)
    let read = try VaultReader(root: writer.root).read().people
    #expect(read.first?.name == "Alex Riviera")
    #expect(read.first?.rev == 2)
    #expect(read.first?.aliases == ["Alex Rivera"], "what was promised under the old name is still theirs")
    try writer.renamePerson(made.id, to: "Alex Rivera", deviceID: device, now: now)
    #expect(try VaultReader(root: writer.root).read().people.first?.aliases == ["Alex Riviera"], "a name in use is no earlier one")
    try writer.renamePerson(made.id, to: "Alex Riviera", deviceID: device, now: now)
    #expect(throws: VaultWriteError.changedElsewhere) { try writer.renamePerson(made.id, to: "X", deviceID: "dev-other", now: now) }
    #expect(throws: VaultWriteError.missing) { try writer.renamePerson("../x", to: "X", deviceID: device, now: now) }
}

@Test func peopleAddedOnThePhoneJoinTheFolder() throws {
    let (phone, shared) = (try vault(), try vault())
    let made = try phone.createPerson(named: "Alex Rivera", deviceID: device, now: now)
    #expect(try shared.adoptPeople([made]) == [made.id])
    #expect(try shared.adoptPeople([made]) == [made.id], "safe to repeat")
    #expect(try VaultReader(root: shared.root).read().people == [made])
    phone.removePersonFile(made.id)
    #expect(try VaultReader(root: phone.root).read().people.isEmpty)
}

@Test func oneNameIsOnePersonAndMergesAreFollowed() {
    let same = samePeople([person("C", "Alex Rivera"), person("A", "alex rivera"), person("B", "Al", into: "C"), person("D", "Loop", into: "E"), person("E", "Loop 2", into: "D")])
    #expect(same["C"] == "A" && same["A"] == "A" && same["B"] == "A")
    #expect(same["D"] == "D" && same["E"] == "E", "a circle ends, and nobody disappears")
}

@Test func theWebCountsMeetingsTogether() throws {
    let people = [person("a", "Alex"), person("b", "Sam"), person("c", "Kim"), person("d", "Nobody")]
    let meetings = [
        try meeting(0, ["a", "b"], folder: "garden"), try meeting(10, ["a", "b", "b"], folder: "garden"),
        try meeting(20, ["a", "c"], folder: "council"), try meeting(30, ["gone"]),
    ]
    let web = PeopleWeb(people: people, meetings: meetings)
    #expect(web.links == [PeopleLink(a: "a", b: "b", meetings: 2), PeopleLink(a: "a", b: "c", meetings: 1)])
    #expect(web.sorted(.most).map(\.id) == ["a", "b", "c", "d"])
    #expect(web.sorted(.recent).map(\.id) == ["a", "c", "b", "d"])
    #expect(web.sorted(.name).map(\.person.name) == ["Alex", "Kim", "Nobody", "Sam"])
    #expect(web.people.first { $0.id == "a" }?.folder == "garden")
    #expect(web.meetsWith("a").map(\.person.id) == ["b", "c"])
    #expect(PeopleWeb(people: people, meetings: meetings, folder: "council").people.map(\.id).sorted() == ["a", "c"])
    #expect(PeopleWeb(people: people, meetings: meetings, since: now.addingTimeInterval(15 * 86_400)).links.count == 1)
    let most = web.most(2)
    #expect(most.people.count == 2 && most.left == 1 && most.links.count == 1)
}

@Test func theWebIsDrawnApartInsideAndTheSameEveryTime() throws {
    let ids = (0..<40).map { "p\($0)" }
    let meetings = try (0..<60).map { try meeting($0, [ids[$0 % 40], ids[($0 * 7 + 1) % 40], ids[($0 * 3 + 2) % 40]]) }
    let web = PeopleWeb(people: ids.map { person($0, $0) }, meetings: meetings).most(40)
    let at = webLayout(web, width: 360, height: 520)
    #expect(at.count == 40)
    let again = webLayout(web, width: 360, height: 520)
    #expect(at.allSatisfy { again[$0.key]! == $0.value })
    let size = Dictionary(uniqueKeysWithValues: web.people.map { ($0.id, webRadius($0.meetings)) })
    for (a, p) in at {
        #expect(p.x >= 0 && p.x <= 360 && p.y >= 0 && p.y <= 520)
        for (b, q) in at where a < b { #expect(hypot(p.x - q.x, p.y - q.y) >= size[a]! + size[b]! - 1, "\(a) covers \(b)") }
    }
    #expect(webLayout(PeopleWeb(people: [person("a", "A")], meetings: [try meeting(0, ["a"])]), width: 300, height: 300).count == 1)
}

@Test func whatSomeoneAgreedToDo() {
    let md = "## Action Items\n| **Owner** | Task | Due |\n| --- | --- | --- |\n| **Sam** | Order two benches | Friday |\n| Alex and Sam | Fix the tap | None noted |\n| None noted | | |\n\n| Decision | Why |\n| --- | --- |\n| Buy | Old |\n"
    let items = actionItems(md)
    #expect(items == [ActionItem(owner: "Sam", task: "Order two benches", due: "Friday"), ActionItem(owner: "Alex and Sam", task: "Fix the tap", due: nil)])
    #expect(owns("Alex and Sam", "Sam Lee", among: ["Sam Lee", "Alex Rivera"]))
    #expect(owns("Sam L.", "Sam Lee", among: ["Sam Lee"]))
    #expect(!owns("Sam Smith", "Sam Lee", among: ["Sam Lee"]))
    #expect(!owns("Sam", "Sam Lee", among: ["Sam Lee", "Sam Brown"]), "a shared first name is never guessed")
    #expect(actionItems("| Owner | Task |").isEmpty)
}

@Test func aPersonWithTwoFilesIsAddedOnce() throws {
    var note = try meeting(0, ["c"]).note
    let before = note
    // Their file here and the one another device made are one person
    namePerson(&note, slot: nil, person: ("a", "Alex"), segments: [], same: ["a": "a", "c": "a"], now: now, deviceID: "dev")
    #expect(note == before)
    namePerson(&note, slot: nil, person: ("b", "Sam"), segments: [], same: ["a": "a", "c": "a"], now: now, deviceID: "dev")
    #expect(note.speakers.count == 2)
}
