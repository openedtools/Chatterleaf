// Naming who was in a meeting, on the device that recorded it (plan PY5). A person is a file in
// `_people` (sync-format.md section 8); a meeting's speakers point to it and keep the name too. A
// person added by hand is a speaker slot that no line of the transcript has.

import Foundation
import VaultKit

public let maxPersonName = 120

/// A name on one line, without odd spaces; nil when nothing is left
public func personName(_ typed: String) -> String? {
    let name = nfc(typed.split(whereSeparator: \.isWhitespace).joined(separator: " "))
    return name.isEmpty ? nil : String(name.prefix(maxPersonName))
}

/// Names a speaker, or with no `slot` adds someone who was there. Nobody is in a meeting twice as
/// an added person. `same` says which person files are one person (`samePeople`).
public func namePerson(_ note: inout Note, slot: Int64?, person: (id: String, name: String), segments: [Segment], same: [String: String] = [:], now: Date, deviceID: String) {
    func isThem(_ id: String?) -> Bool { id.map { (same[$0] ?? $0) == (same[person.id] ?? person.id) } ?? false }
    let before = note.speakers
    let heard = Set(segments.compactMap(\.speaker))
    if let slot {
        if let i = note.speakers.firstIndex(where: { $0.slot == slot }) {
            note.speakers[i].name = person.name
            note.speakers[i].person = person.id
        } else {
            note.speakers.append(Speaker(slot: slot, name: person.name, person: person.id))
        }
        // Added by hand before their voice was named: once is enough
        note.speakers.removeAll { isThem($0.person) && $0.slot != slot && !heard.contains($0.slot) }
    } else if !note.speakers.contains(where: { isThem($0.person) }) {
        let next = max(heard.max() ?? 0, note.speakers.map(\.slot).max() ?? 0) + 1
        note.speakers.append(Speaker(slot: next, name: person.name, person: person.id))
    }
    if note.speakers != before { touch(&note, now: now, deviceID: deviceID) }
}

/// Takes the name off a speaker; someone added by hand leaves the meeting.
public func unnamePerson(_ note: inout Note, slot: Int64, segments: [Segment], now: Date, deviceID: String) {
    guard let i = note.speakers.firstIndex(where: { $0.slot == slot }) else { return }
    if segments.contains(where: { $0.speaker == slot }) {
        guard note.speakers[i].person != nil else { return }
        note.speakers[i].name = "Speaker \(slot)"
        note.speakers[i].person = nil
    } else {
        note.speakers.remove(at: i)
    }
    touch(&note, now: now, deviceID: deviceID)
}

extension VaultWriter {
    private func personURL(_ id: String) -> URL { root.appendingPathComponent("_people/\(id).md") }

    private func write(_ person: Person) throws {
        let data = Data(renderPerson(person).utf8)
        guard data.count <= maxPersonBytes else { throw VaultWriteError.transcriptTooLong }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("_people"), withIntermediateDirectories: true)
        try coordinatedWrite(data, to: personURL(person.id))
        guard (try? coordinatedRead(personURL(person.id))) == data else { throw VaultWriteError.readBackFailed }
    }

    public func createPerson(named typed: String, deviceID: String, now: Date) throws -> Person {
        try checkMarker()
        guard let name = personName(typed) else { throw VaultWriteError.emptyName }
        let stamp = timestampString(now)
        let person = Person(id: newULID(at: now), name: name, aliases: [], created: stamp, updated: stamp, updatedBy: deviceID, rev: 1, mergedInto: nil, extra: [], body: "")
        try write(person)
        return person
    }

    /// Only the device that added a person writes their file (one writer for each file)
    public func renamePerson(_ id: String, to typed: String, deviceID: String, now: Date) throws {
        try checkMarker()
        guard let name = personName(typed) else { throw VaultWriteError.emptyName }
        guard isULID(id), let data = try? coordinatedRead(personURL(id)) else { throw VaultWriteError.missing }
        var person = try parsePerson(data)
        guard person.updatedBy == deviceID else { throw VaultWriteError.changedElsewhere }
        guard person.name != name else { return }
        // What was promised under the old name is still theirs
        person.aliases = person.aliases.filter { $0 != name && $0 != person.name } + [person.name]
        person.name = name
        person.updated = timestampString(now)
        person.rev += 1
        try write(person)
    }

    /// People added before a synced folder was chosen join it with their own IDs, which their
    /// meetings already have. Never over a file that is there. Returns those now in the folder.
    public func adoptPeople(_ people: [Person]) throws -> [String] {
        guard !people.isEmpty else { return [] }
        try checkMarker()
        return people.filter { person in
            if let there = try? coordinatedRead(personURL(person.id)) { return (try? parsePerson(there))?.id == person.id }
            return (try? write(person)) != nil
        }.map(\.id)
    }

    /// Takes an adopted person's copy out of the app's own folder
    public func removePersonFile(_ id: String) {
        if isULID(id) { try? coordinatedDelete(personURL(id)) }
    }
}
