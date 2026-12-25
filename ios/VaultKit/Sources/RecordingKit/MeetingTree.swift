// The sidebar's meetings on iPad (spec-ipad.md F-PAD-4, 5): folders with their meetings, then the
// meetings in no folder, newest first; and a search that looks inside transcripts, notes and
// summaries, as the desktop's does. Everything is already in memory; nothing is sent anywhere.

import Foundation
import VaultKit

public struct MeetingTree: Sendable {
    public struct Group: Identifiable, Sendable {
        public let folder: Folder
        public let meetings: [VaultMeeting]
        public var id: String { folder.id }
    }

    public let folders: [Group]
    public let unfiled: [VaultMeeting]

    /// `home` says which folder a meeting is in. One whose folder is not in the list (removed, or
    /// still on its way from iCloud) shows with the meetings in no folder, never nowhere.
    public init(meetings: [VaultMeeting], folders: [Folder], home: (VaultMeeting) -> String?) {
        let known = Set(folders.map(\.id))
        let byFolder = Dictionary(grouping: meetings.sorted(by: newerFirst)) { home($0).flatMap { known.contains($0) ? $0 : nil } }
        self.folders = folders.map { Group(folder: $0, meetings: byFolder[$0.id] ?? []) }
        unfiled = byFolder[nil] ?? []
    }
}

private func newerFirst(_ a: VaultMeeting, _ b: VaultMeeting) -> Bool {
    (a.note.started ?? a.note.created) > (b.note.started ?? b.note.created)
}

/// Where a search found its first word that no name has: to open the meeting there
public struct Sought: Hashable, Sendable {
    public enum Place: Hashable, Sendable {
        case notes, summary
        /// The line of the transcript
        case transcript(Int)
    }
    public let word: String
    public let place: Place
    public init(word: String, place: Place) { (self.word, self.place) = (word, place) }

    public func isIn(_ text: String) -> Bool { text.range(of: word, options: folding) != nil }
}

public struct MeetingHit: Identifiable, Sendable {
    public let meeting: VaultMeeting
    /// The line with the match, when the match is not in the title or the folder's name
    public let snippet: String?
    public let sought: Sought?
    public var id: String { meeting.id }
}

private let folding: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive]
private let snippetLength = 120

/// Meetings that hold every word of `query` in their title, folder name, transcript, notes or
/// summary. Those matched by name come first, then newest first.
public func searchMeetings(_ query: String, in meetings: [VaultMeeting], folderName: (VaultMeeting) -> String?) -> [MeetingHit] {
    let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
    guard !words.isEmpty else { return [] }
    var named: [MeetingHit] = [], said: [MeetingHit] = []
    for meeting in meetings.sorted(by: newerFirst) {
        let name = meeting.note.title + " " + (folderName(meeting) ?? "")
        var missing = words.filter { name.range(of: $0, options: folding) == nil }
        if missing.isEmpty {
            named.append(MeetingHit(meeting: meeting, snippet: nil, sought: nil))
            continue
        }
        var snippet: String?, sought: Sought?
        func look(_ line: String, _ place: Sought.Place) {
            guard let word = missing.first(where: { line.range(of: $0, options: folding) != nil }) else { return }
            if snippet == nil { (snippet, sought) = (excerpt(line, around: word), Sought(word: word, place: place)) }
            missing.removeAll { line.range(of: $0, options: folding) != nil }
        }
        let (summary, notes) = bodySections(meeting.note.body)
        for (text, place) in [(notes, Sought.Place.notes), (summary, .summary)] {
            for line in (text ?? "").split(separator: "\n") where !missing.isEmpty { look(String(line), place) }
        }
        for (i, segment) in (meeting.segments ?? []).enumerated() where !missing.isEmpty { look(segment.text, .transcript(i)) }
        if missing.isEmpty { said.append(MeetingHit(meeting: meeting, snippet: snippet, sought: sought)) }
    }
    return named + said
}

/// The part of a line around a match, with "…" where it was cut.
private func excerpt(_ line: String, around word: String) -> String {
    let line = line.trimmingCharacters(in: .whitespaces)
    guard line.count > snippetLength, let match = line.range(of: word, options: folding) else { return line }
    let before = line.distance(from: line.startIndex, to: match.lowerBound)
    let start = min(max(0, before - 40), line.count - snippetLength)
    let from = line.index(line.startIndex, offsetBy: start)
    let to = line.index(from, offsetBy: snippetLength)
    return (start > 0 ? "…" : "") + line[from..<to].trimmingCharacters(in: .whitespaces) + (to < line.endIndex ? "…" : "")
}
