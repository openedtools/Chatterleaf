// Correcting a saved transcript on the device that recorded it (the desktop's plan PL5 and PW2).
// The transcript is its own file, named by its hash: a correction writes a new file, then the
// note that points to it, and reads both back before the old file goes. A crash in between leaves
// the note with a whole transcript, the old or the new one.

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
    let (before, after) = options.wholeWord ? ("(?<![\\p{L}\\p{M}\\p{N}_])", "(?![\\p{L}\\p{M}\\p{N}_])") : ("", "")
    guard let pattern = try? NSRegularExpression(
        pattern: before + NSRegularExpression.escapedPattern(for: find) + after, options: options.matchCase ? [] : [.caseInsensitive]
    ) else { return text }
    let all = NSRange(text.startIndex..., in: text)
    guard pattern.firstMatch(in: text, range: all) != nil else { return text }
    var out = pattern.stringByReplacingMatches(in: text, range: all, withTemplate: NSRegularExpression.escapedTemplate(for: with))
    if with.isEmpty {
        out = out.replacingOccurrences(of: " +([,.;:!?])", with: "$1", options: .regularExpression)
            .replacingOccurrences(of: ",+([,.;:!?])", with: "$1", options: .regularExpression)
            .replacingOccurrences(of: "^[,.;: ]+", with: "", options: .regularExpression)
            .replacingOccurrences(of: " {2,}", with: " ", options: .regularExpression).trimmingCharacters(in: .whitespaces)
        if out.rangeOfCharacter(from: .alphanumerics) == nil { return text }
    }
    return out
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
    _ note: Note, sidecar: Data?, now: Date, deviceID: String, change: (inout [Segment]) -> Void
) throws -> (note: Note, name: String, data: Data, segments: [Segment])? {
    guard let ref = note.transcript, let sidecar, sha256Hex(sidecar) == ref.sha256 else { throw VaultWriteError.sidecarMissing }
    var segments = try parseSidecar(sidecar).1
    let before = segments
    change(&segments)
    guard segments != before else { return nil }
    let data = Data(renderSidecar(noteID: note.id, segments: segments).utf8)
    let sha = sha256Hex(data)
    var note = note
    note.transcript = TranscriptRef(file: sidecarName(noteID: note.id, sha256: sha), sha256: sha, segments: Int64(segments.count))
    touch(&note, now: now, deviceID: deviceID)
    return (note, sidecarName(noteID: note.id, sha256: sha), data, segments)
}

/// Only a transcript file of this very note, and a plain name, is ever taken away
private func isOwnSidecar(_ name: String, of id: String) -> Bool {
    name.hasPrefix("\(id).") && name.hasSuffix(".transcript.json") && !name.contains("/")
}

/// Corrects the transcript of a meeting still in the app's own folder. Nil when nothing changed.
public func updateLocalTranscript(note url: URL, now: Date, deviceID: String, change: (inout [Segment]) -> Void) throws -> (note: Note, segments: [Segment])? {
    let note = try parseNote(Data(contentsOf: url))
    let dir = url.deletingLastPathComponent()
    let old = note.transcript?.file
    let sidecar = old.flatMap { isOwnSidecar($0, of: note.id) ? try? Data(contentsOf: dir.appendingPathComponent($0)) : nil }
    guard let new = try changedTranscript(note, sidecar: sidecar, now: now, deviceID: deviceID, change: change) else { return nil }
    let file = dir.appendingPathComponent(new.name)
    try new.data.write(to: file, options: .atomic)
    guard (try? Data(contentsOf: file)) == new.data else { throw VaultWriteError.readBackFailed }
    try Data(renderNote(new.note).utf8).write(to: url, options: .atomic)
    if let old, old != new.name { try? FileManager.default.removeItem(at: dir.appendingPathComponent(old)) }
    return (new.note, new.segments)
}

extension VaultWriter {
    /// Corrects the transcript of one of this device's meetings in the vault, only if its note is
    /// still exactly what this device last wrote. Nil when nothing changed.
    public func updateTranscript(
        _ base: BaseRecord, now: Date, deviceID: String, record: (BaseRecord) throws -> Void = { _ in }, change: (inout [Segment]) -> Void
    ) throws -> (base: BaseRecord, note: Note, segments: [Segment])? {
        try checkMarker()
        let url = root.appendingPathComponent(base.path)
        let dir = url.deletingLastPathComponent()
        guard let data = try? coordinatedRead(url) else { throw VaultWriteError.missing }
        guard sha256Hex(data) == base.sha256 else { throw VaultWriteError.changedElsewhere }
        let note = try parseNote(data)
        let old = note.transcript?.file
        let sidecar = old.flatMap { isOwnSidecar($0, of: note.id) ? try? coordinatedRead(dir.appendingPathComponent($0)) : nil }
        guard let new = try changedTranscript(note, sidecar: sidecar, now: now, deviceID: deviceID, change: change) else { return nil }
        let file = dir.appendingPathComponent(new.name)
        try coordinatedWrite(new.data, to: file)
        guard (try? coordinatedRead(file)) == new.data else { throw VaultWriteError.readBackFailed }
        let out = Data(renderNote(new.note).utf8)
        try coordinatedWrite(out, to: url)
        guard (try? coordinatedRead(url)) == out else { throw VaultWriteError.readBackFailed }
        let next = BaseRecord(id: note.id, path: base.path, sha256: sha256Hex(out), rev: new.note.rev)
        try record(next)
        if let old, old != new.name { try? coordinatedDelete(dir.appendingPathComponent(old)) }
        return (next, new.note, new.segments)
    }
}
