// Correcting a saved transcript on the device that recorded it (the desktop's plan PL5 and PW2).
// The transcript is its own file, named by its hash: a correction writes a new file, then the
// note that points to it, and reads both back. In the vault the old file stays for 7 days
// (sync-format.md section 7), for devices the new one has not reached yet. A crash in between leaves
// the note with a whole transcript, the old or the new one, and still known as this device's.

import Foundation
import VaultKit

public struct ReplaceOptions: Equatable, Sendable {
    public var matchCase: Bool
    public var wholeWord: Bool
    public init(matchCase: Bool = false, wholeWord: Bool = true) {
        self.matchCase = matchCase
        self.wholeWord = wholeWord
    }
}

/// `text` with every `find` replaced. An empty `with` takes the words out, and the space they leave.
/// A line is never emptied: one that would be stays as it was.
public func replaceWords(in text: String, find: String, with: String, options: ReplaceOptions = ReplaceOptions()) -> String {
    let (find, with) = (nfc(find).trimmingCharacters(in: .whitespacesAndNewlines), with.trimmingCharacters(in: .whitespacesAndNewlines))
    guard !find.isEmpty else { return text }
    let text = nfc(text)
    // Not \b: a name such as "C++" ends in a character that is no letter
    let (before, after) = options.wholeWord ? ("(?<![\\p{L}\\p{M}\\p{N}_\\u200D])", "(?![\\p{L}\\p{M}\\p{N}_\\u200D])") : ("", "")
    guard let pattern = try? NSRegularExpression(
        pattern: before + NSRegularExpression.escapedPattern(for: find) + after, options: options.matchCase ? [] : [.caseInsensitive]
    ) else { return text }
    let all = NSRange(text.startIndex..., in: text)
    guard pattern.firstMatch(in: text, range: all) != nil else { return text }
    guard with.isEmpty else {
        return pattern.stringByReplacingMatches(in: text, range: all, withTemplate: NSRegularExpression.escapedTemplate(for: with))
    }
    let out = NSMutableString(string: text)
    let found = pattern.matches(in: text, range: all).map(\.range)
    // From the end, so the places still to come do not move
    for (i, range) in found.enumerated().reversed() { takeOut(range, from: out, after: i > 0 ? NSMaxRange(found[i - 1]) : 0) }
    let left = out as String
    return left.rangeOfCharacter(from: .alphanumerics) == nil ? text : left
}

/// Takes words out with the space or comma they leave doubled, and touches nothing else in the
/// line. Nothing before `after` is taken.
private func takeOut(_ range: NSRange, from text: NSMutableString, after: Int) {
    func at(_ i: Int) -> Character? { i >= 0 && i < text.length ? UnicodeScalar(text.character(at: i)).map(Character.init) : nil }
    var (start, end) = (range.location, NSMaxRange(range))
    let marks = ",.;:!?"
    if start == 0 {
        // First words of a line: their comma and space go too
        if at(end) == "," { end += 1 }
        while at(end) == " " { end += 1 }
    } else if let next = at(end), marks.contains(next), at(end + 1).map({ !$0.isLetter && !$0.isNumber }) ?? true {
        if start > after, at(start - 1) == " " { start -= 1 }
        if start > after, at(start - 1) == "," { start -= 1 }
    } else if at(end) == nil || at(end) == " ", start > after, at(start - 1) == " " {
        start -= 1
    }
    text.deleteCharacters(in: NSRange(location: start, length: end - start))
}

/// New text for lines, by line ID. An empty text, or the same text, changes nothing.
public func applyLineTexts(_ texts: [String: String], to segments: inout [Segment]) {
    for i in segments.indices {
        guard let text = texts[segments[i].id].map({ nfc($0).split(whereSeparator: \.isNewline).joined(separator: " ").trimmingCharacters(in: .whitespaces) }),
              !text.isEmpty else { continue }
        segments[i].text = text
    }
}

private func changedTranscript(
    _ note: Note, sidecar: Data?, now: Date, deviceID: String, change: (inout [Segment]) -> Void, people: (inout [Speaker], [Segment]) -> Void
) throws -> (note: Note, name: String, data: Data, segments: [Segment])? {
    guard let ref = note.transcript, let sidecar, sha256Hex(sidecar) == ref.sha256 else { throw VaultWriteError.sidecarMissing }
    var segments = try parseSidecar(sidecar).1
    let before = segments
    change(&segments)
    var note = note
    let named = note.speakers
    people(&note.speakers, segments)
    guard segments != before || note.speakers != named else { return nil }
    let data = Data(renderSidecar(noteID: note.id, segments: segments).utf8)
    // Past this every device would refuse to read it
    guard data.count <= maxSidecarBytes else { throw VaultWriteError.transcriptTooLong }
    let sha = sha256Hex(data)
    note.transcript = TranscriptRef(file: sidecarName(noteID: note.id, sha256: sha), sha256: sha, segments: Int64(segments.count))
    touch(&note, now: now, deviceID: deviceID)
    return (note, sidecarName(noteID: note.id, sha256: sha), data, segments)
}

/// Only a transcript file of this very note, and a plain name, is ever taken away
private func isOwnSidecar(_ name: String, of id: String) -> Bool {
    name.hasPrefix("\(id).") && name.hasSuffix(".transcript.json") && !name.contains("/")
}

/// Corrects the transcript of a meeting still in the app's own folder. Nil when nothing changed.
/// `people` may change the meeting's speakers with it, once the lines are as they will be.
public func updateLocalTranscript(
    note url: URL, now: Date, deviceID: String, change: (inout [Segment]) -> Void, people: (inout [Speaker], [Segment]) -> Void = { _, _ in }
) throws -> (note: Note, segments: [Segment])? {
    let note = try parseNote(Data(contentsOf: url))
    let dir = url.deletingLastPathComponent()
    let old = note.transcript?.file
    let sidecar = old.flatMap { isOwnSidecar($0, of: note.id) ? try? Data(contentsOf: dir.appendingPathComponent($0)) : nil }
    guard let new = try changedTranscript(note, sidecar: sidecar, now: now, deviceID: deviceID, change: change, people: people) else { return nil }
    let file = dir.appendingPathComponent(new.name)
    try new.data.write(to: file, options: .atomic)
    guard (try? Data(contentsOf: file)) == new.data else { throw VaultWriteError.readBackFailed }
    try Data(renderNote(new.note).utf8).write(to: url, options: .atomic)
    if let old, old != new.name { try? FileManager.default.removeItem(at: dir.appendingPathComponent(old)) }
    return (new.note, new.segments)
}

extension VaultWriter {
    /// Corrects the transcript of one of this device's meetings in the vault, only if its note is
    /// still exactly what this device last wrote. Nil when nothing changed. `record` is called
    /// before the note is written and again after. `old` is the file no longer used, to be taken
    /// away later (`removeUnused`).
    public func updateTranscript(
        _ base: BaseRecord, now: Date, deviceID: String, record: (BaseRecord) throws -> Void = { _ in }, change: (inout [Segment]) -> Void,
        people: (inout [Speaker], [Segment]) -> Void = { _, _ in }
    ) throws -> (base: BaseRecord, note: Note, segments: [Segment], old: String?)? {
        try checkMarker()
        let url = root.appendingPathComponent(base.path)
        let dir = url.deletingLastPathComponent()
        guard let data = try? coordinatedRead(url) else { throw VaultWriteError.missing }
        guard base.wrote(sha256Hex(data)) else { throw VaultWriteError.changedElsewhere }
        let note = try parseNote(data)
        let old = note.transcript?.file
        let sidecar = old.flatMap { isOwnSidecar($0, of: note.id) ? try? coordinatedRead(dir.appendingPathComponent($0)) : nil }
        guard let new = try changedTranscript(note, sidecar: sidecar, now: now, deviceID: deviceID, change: change, people: people) else { return nil }
        let file = dir.appendingPathComponent(new.name)
        try coordinatedWrite(new.data, to: file)
        guard (try? coordinatedRead(file)) == new.data else { throw VaultWriteError.readBackFailed }
        let out = Data(renderNote(new.note).utf8)
        try record(base.writing(sha256Hex(out)))
        try coordinatedWrite(out, to: url)
        guard (try? coordinatedRead(url)) == out else { throw VaultWriteError.readBackFailed }
        let next = BaseRecord(id: note.id, path: base.path, sha256: sha256Hex(out), rev: new.note.rev)
        try record(next)
        return (next, new.note, new.segments, old)
    }

    /// Takes away a transcript file that was replaced, unless a note or a kept conflict copy uses
    /// it (again). Returns whether there is nothing left to do.
    public func removeUnused(transcript name: String) -> Bool {
        let id = String(name.prefix(26))
        guard isULID(id), isOwnSidecar(name, of: id) else { return true }
        // No note: the meeting was deleted, and its transcripts with it
        guard let path = find(id) else { return true }
        let url = root.appendingPathComponent(path)
        guard let data = try? coordinatedRead(url), let note = try? parseNote(data) else { return false }
        if note.transcript?.file == name { return true }
        let conflicts = root.appendingPathComponent("_conflicts")
        for copy in (try? FileManager.default.contentsOfDirectory(atPath: conflicts.path)) ?? [] where copy.hasPrefix(id) {
            guard let text = try? coordinatedRead(conflicts.appendingPathComponent(copy)), text.range(of: Data(name.utf8)) == nil else { return false }
        }
        let file = url.deletingLastPathComponent().appendingPathComponent(name)
        guard FileManager.default.fileExists(atPath: file.path) else { return true }
        return (try? coordinatedDelete(file)) != nil
    }

    /// Every version of a meeting's transcript in a directory its note has left
    func deleteTranscripts(of id: String, in dir: URL) {
        for name in (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [] where isOwnSidecar(name, of: id) {
            try? coordinatedDelete(dir.appendingPathComponent(name))
        }
    }
}
