// A recording on the phone, saved in the vault format as it goes (plan PI10): the note and its
// sidecar are rewritten after every new line, atomically, so a crash or a killed app loses only
// the seconds not yet transcribed (F-IOS-REC-5). Writes only into the app's own folder; I3 moves
// finished recordings into the iCloud vault.

import Foundation
import VaultKit

public struct RecordingSession: Sendable {
    public let id: String
    public let folder: URL
    public var title: String
    public let started: Date
    public let deviceID: String
    /// `audio` or `transcript_only`: transcript only never writes an audio file (F-IOS-PRIV-2)
    public let mode: String
    /// `recorded` from the microphone or `imported` from a file, which has no recording times (section 6)
    public let source: String
    /// The retention chosen when the recording started (F-RET-2); the deadline is set when it ends
    public let retention: Retention
    /// `thoughts` for a recording of one's own thoughts (PN4), nil for a meeting
    public let kind: String?
    public private(set) var segments: [Segment] = []
    public private(set) var bookmarks: [Double] = []
    public private(set) var rev: Int64 = 0
    public private(set) var ended: Date?
    public private(set) var duration: Double = 0
    private var sidecarFile: String?
    /// Continue recording (the owner's request, 2026-12-01): the meeting being continued, kept as it
    /// was except for what the recording changes, and where this part starts on its timeline
    private var base: Note?
    public private(set) var partOffset: Double = 0
    private var parts: [String] = []
    private var baseBookmarks = 0
    /// Speaker numbers belong to one recording: a continued meeting already has lines with its own,
    /// so the new part's are left out rather than mixed up with them
    private var keepsSpeakers = true
    /// What the person typed while recording (spec-ipad.md F-PAD-10); nil until they type
    public private(set) var typedNotes: String?

    public init(folder: URL, title: String, started: Date, deviceID: String, transcriptOnly: Bool, imported: Bool = false, retention: Retention = .keep, id: String? = nil, kind: String? = nil) {
        self.id = id ?? newULID(at: started)
        self.kind = kind
        self.folder = folder
        self.title = title
        self.started = started
        self.deviceID = deviceID
        self.mode = transcriptOnly ? "transcript_only" : "audio"
        self.source = imported ? "imported" : "recorded"
        self.retention = retention
    }

    /// Continues a finished meeting: its lines stay, this part's times count on from where it ended,
    /// and its summary, speakers, notes, folder and every other field are kept.
    /// `audioSeconds` is the length of the meeting's audio file when it is kept: the part starts
    /// there, so its lines and its appended audio stay in step (AAC adds a little padding per file).
    public init(resuming note: Note, segments: [Segment], folder: URL, deviceID: String, now: Date, audioSeconds: Double? = nil) {
        id = note.id
        self.folder = folder
        title = note.title
        started = note.started.flatMap(parseTimestamp) ?? parseTimestamp(note.created) ?? now
        self.deviceID = deviceID
        mode = note.mode
        source = note.source
        retention = Retention(rawValue: note.audio.retention) ?? .standard
        kind = note.extra.first { $0.0 == "kind" }.flatMap { if case let .str(k) = $0.1 { k } else { nil } }
        self.segments = segments
        keepsSpeakers = segments.isEmpty
        let end = max(Double(note.durationS ?? 0), segments.map(\.end).max() ?? 0, audioSeconds ?? 0)
        duration = end
        partOffset = (end * 100).rounded() / 100
        rev = note.rev
        base = note
        sidecarFile = note.transcript?.file
        parts = (note.extra.first { $0.0 == "continued" }?.1).flatMap { if case let .list(items) = $0 { items.compactMap { if case let .str(s) = $0 { s } else { nil } } } else { nil } } ?? []
        parts.append(String(format: "%.2f ", partOffset) + timestampString(now))
    }

    /// Records into a meeting that was typed first and has no recording yet (spec-ipad.md F-PAD-9):
    /// the same meeting, with its name, notes and folder, now with a transcript.
    public init(recordingInto note: Note, folder: URL, deviceID: String, transcriptOnly: Bool, retention: Retention, now: Date) {
        id = note.id
        self.folder = folder
        title = note.title
        started = now
        self.deviceID = deviceID
        mode = transcriptOnly ? "transcript_only" : "audio"
        source = "recorded"
        self.retention = retention
        kind = nil
        rev = note.rev
        var note = note
        note.source = source
        note.mode = mode
        note.started = timestampString(now)
        note.audio = AudioMeta(retention: retention.rawValue, expires: nil, state: transcriptOnly ? "none" : "present", deletedAt: nil)
        base = note
    }

    /// Where each continued part starts (seconds) and when it was recorded, from a note.
    public static func continuedParts(of note: Note) -> [(offset: Double, started: String)] {
        guard case let .list(items)? = note.extra.first(where: { $0.0 == "continued" })?.1 else { return [] }
        return items.compactMap { item in
            guard case let .str(s) = item else { return nil }
            let bits = s.split(separator: " ", maxSplits: 1).map(String.init)
            guard bits.count == 2, let offset = Double(bits[0]) else { return nil }
            return (offset, bits[1])
        }
    }

    public var noteURL: URL { folder.appendingPathComponent("\(id).md") }
    /// The audio file, in the app's own storage; never in the vault (PI9)
    public var audioURL: URL? { mode == "audio" ? folder.appendingPathComponent("\(id).\(RecordingAudio.fileExtension)") : nil }

    public mutating func add(text: String, start: Double, end: Double, speaker: Int64? = nil) throws {
        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        // A continued part's times run on from where the meeting ended
        let (start, end) = (start + partOffset, end + partOffset)
        segments.append(Segment(id: "seg-\(segments.count + 1)", start: start, end: end, speaker: keepsSpeakers ? speaker : nil, text: clean))
        duration = max(duration, end)
        try save()
    }

    /// A bookmark is a line in the notes with its time (PI11). A second tap within a second, or
    /// while paused, is the same bookmark.
    public mutating func bookmark(at seconds: Double) throws {
        let time = seconds + partOffset
        if !bookmarks.contains(where: { abs($0 - time) < 1 }) { bookmarks.append(time) }
        try save()
    }

    /// The person's notes so far, replacing what they typed before. Bookmarks stay after them.
    public mutating func setNotes(_ text: String) throws {
        keepNotes(text)
        try save()
    }

    /// As `setNotes`, written with the next save.
    public mutating func keepNotes(_ text: String) { typedNotes = text }

    public mutating func finish(at date: Date, duration: Double) throws {
        ended = date
        self.duration = max(self.duration, duration + partOffset)
        try save()
    }

    static func clock(_ seconds: Double) -> String {
        let s = Int(max(0, min(seconds, 86_400)))
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60) : String(format: "%02d:%02d", s / 60, s % 60)
    }

    public var body: String {
        let marks = bookmarks.map { "- Bookmark at \(Self.clock($0))" }.joined(separator: "\n")
        guard let typedNotes else { return marks.isEmpty ? "" : "\n## Notes\n\n" + marks + "\n" }
        return bodyWithNotes("", [typedNotes.trimmingCharacters(in: .whitespacesAndNewlines), marks].filter { !$0.isEmpty }.joined(separator: "\n\n"))
    }

    /// The people told apart in this recording, named by number until somebody names them
    private var heardSpeakers: [Speaker] {
        Set(segments.compactMap(\.speaker)).sorted().map { Speaker(slot: $0, name: "Speaker \($0)", person: nil) }
    }

    public func note(sidecar: TranscriptRef?, rev: Int64? = nil) -> Note {
        let rev = rev ?? self.rev
        if var note = base {
            if keepsSpeakers {
                // People added by hand before the recording have numbers the voices now need
                let heard = heardSpeakers
                let next = (heard.last?.slot ?? 0) + 1
                note.speakers = heard + note.speakers.enumerated().map { i, s in
                    Speaker(slot: heard.isEmpty ? s.slot : next + Int64(i), name: s.name, person: s.person)
                }
            }
            // Continuing: only what the recording changes
            let end = ended.map(timestampString) ?? timestampString(Date())
            note.updated = end
            note.updatedBy = deviceID
            note.rev = max(rev, note.rev + 1)
            if note.source == "recorded" {
                note.ended = end
                note.durationS = Int64(duration.rounded())
            }
            note.transcript = sidecar
            if mode == "audio" {
                note.audio.state = "present"
                note.audio.deletedAt = nil
                note.audio.expires = ended.flatMap(retention.expires).map(timestampString)
            }
            if !parts.isEmpty {
                note.extra.removeAll { $0.0 == "continued" }
                note.extra.append(("continued", .list(parts.map { .str($0) })))
            }
            if let typedNotes { note.body = bodyWithNotes(note.body, typedNotes) }
            let marks = bookmarks.map { "- Bookmark at \(Self.clock($0))" }
            if !marks.isEmpty {
                note.body = note.body.hasSuffix("\n") || note.body.isEmpty ? note.body : note.body + "\n"
                note.body += (note.body.contains("## Notes") ? "" : "\n## Notes\n\n") + marks.joined(separator: "\n") + "\n"
            }
            return note
        }
        let started = timestampString(self.started)
        let end = ended.map(timestampString) ?? timestampString(self.started.addingTimeInterval(duration))
        let recorded = source == "recorded"
        return Note(
            id: id, title: title, created: started, updated: end, updatedBy: deviceID, rev: max(rev, 1),
            started: recorded ? started : nil, ended: recorded ? end : nil, durationS: recorded ? Int64(duration.rounded()) : nil,
            language: nil, source: source, mode: mode,
            speakers: heardSpeakers, transcript: sidecar, summary: nil,
            // The deadline counts from the end, so it is written only once the recording has ended
            audio: AudioMeta(
                retention: retention.rawValue, expires: mode == "audio" ? ended.flatMap(retention.expires).map(timestampString) : nil,
                state: mode == "audio" ? "present" : "none", deletedAt: nil),
            extra: kind.map { [("kind", .str($0))] } ?? [], body: body)
    }

    /// Writes the sidecar (new name for new content), then the note, and only then removes the
    /// old sidecar: the vault's commit order, so the note on disk always points at a file that exists.
    public mutating func save() throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var ref: TranscriptRef?
        var name: String?
        if !segments.isEmpty {
            let data = Data(renderSidecar(noteID: id, segments: segments).utf8)
            let sha = sha256Hex(data)
            let file = sidecarName(noteID: id, sha256: sha)
            try data.write(to: folder.appendingPathComponent(file), options: .atomic)
            name = file
            ref = TranscriptRef(file: file, sha256: sha, segments: Int64(segments.count))
        }
        try Data(renderNote(note(sidecar: ref, rev: rev + 1)).utf8).write(to: noteURL, options: .atomic)
        rev += 1
        if let old = sidecarFile, old != name {
            try? FileManager.default.removeItem(at: folder.appendingPathComponent(old))
        }
        sidecarFile = name
    }
}

/// UTC with milliseconds and a trailing Z (sync-format.md section 3).
public func timestampString(_ date: Date) -> String {
    let style = Date.ISO8601FormatStyle(includingFractionalSeconds: true, timeZone: .gmt)
    return date.formatted(style)
}

private let crockfordDigits = Array("0123456789ABCDEFGHJKMNPQRSTVWXYZ")

/// A ULID whose time part is `date` (section 3).
public func newULID(at date: Date) -> String {
    let millis = UInt64(max(0, date.timeIntervalSince1970 * 1000))
    var value: (UInt64, UInt64) = (millis & 0xFFFF_FFFF_FFFF, 0)
    var random = SystemRandomNumberGenerator()
    let r1 = UInt64.random(in: 0...UInt64.max, using: &random)
    let r2 = UInt64.random(in: 0...0xFFFF, using: &random)
    // 128 bits: 48 time bits, then 80 random bits
    let high = (value.0 << 16) | r2
    value = (high, r1)
    var out: [Character] = []
    for i in (0..<26).reversed() {
        let shift = 5 * i
        let digit: UInt64
        if shift >= 64 {
            digit = (value.0 >> UInt64(shift - 64)) & 31
        } else if shift > 59 {
            digit = ((value.1 >> UInt64(shift)) | (value.0 << UInt64(64 - shift))) & 31
        } else {
            digit = (value.1 >> UInt64(shift)) & 31
        }
        out.append(crockfordDigits[Int(digit)])
    }
    return String(out)
}
