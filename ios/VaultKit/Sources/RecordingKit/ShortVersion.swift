// The short version of a meeting (a prototype): only the moments its summary is about, played one
// after the other. The phone's own summaries cite no times, so each decision and each thing someone
// took on is looked for in the transcript by its words. No model is asked. What cannot be found with
// confidence is left out, never guessed. Clip lengths are the desktop's (desktop/src/lib/listen.ts).

import Foundation
import VaultKit

/// A stretch to play, and what the summary says about it
public struct Moment: Equatable, Sendable {
    public var from: Double
    public var to: Double
    public var says: [String]
    public init(from: Double, to: Double, says: [String]) { self.from = from; self.to = to; self.says = says }
}

public enum ShortVersionRules {
    /// Heard before the line begins, so its first word is whole
    static let lead = 1.0
    /// A moment is at least this long, going on into the next lines, and at most `most`
    static let least = 8.0
    static let most = 40.0
    /// Moments this close are played as one
    static let near = 3.0
    /// A cited time this far into a long line starts at the time, not at the line
    static let inside = 10.0
    /// How much of what a point says must be heard in one place, and in how many words
    static let share = 0.45
    static let words = 2
}

/// Something the summary says, with who took it on and the time it cites, if any
struct Point: Equatable {
    var says: String
    var owner: String?
    var at: Double?
}

private func plain(_ text: String) -> String {
    var out = text
    for (pattern, with) in [(#"\[([^\]]*)\]\([^)]*\)"#, "$1"), (#"^\s*\[[ xX]\]\s*"#, ""), (#"\*\*|__|`"#, "")] {
        out = out.replacingOccurrences(of: pattern, with: with, options: .regularExpression)
    }
    return out.trimmingCharacters(in: .whitespaces)
}

/// The text without the times it cites, and the first of them in seconds
func citedTime(_ text: String) -> (text: String, at: Double?) {
    var at: Double?
    let clock = /\s*[\[(](\d{1,2}):(\d{2})(?::(\d{2}))?[\])]/
    for m in text.matches(of: clock) where at == nil {
        let (a, b) = (Double(m.1) ?? 0, Double(m.2) ?? 0)
        at = m.3.flatMap { Double($0) }.map { a * 3600 + b * 60 + $0 } ?? (a * 60 + b)
    }
    return (text.replacing(clock, with: "").trimmingCharacters(in: .whitespaces), at)
}

/// The decisions and action items of a summary, and any other line that cites a time
func points(_ summary: String) -> [Point] {
    enum Part { case decisions, actions, other }
    var part = Part.other
    var out: [Point] = []
    for raw in summary.split(whereSeparator: \.isNewline) {
        let line = raw.trimmingCharacters(in: .whitespaces)
        if line.hasPrefix("#") {
            let title = line.lowercased()
            part = title.contains("decision") || title.contains("decided") ? .decisions
                : ["action", "next step", "follow-up", "follow up", "to do"].contains(where: title.contains) ? .actions : .other
            continue
        }
        if line.hasPrefix("|") { continue }
        let bullet = ["- ", "* ", "+ "].contains(where: line.hasPrefix)
        let (text, at) = citedTime(plain(bullet ? String(line.dropFirst(2)) : line))
        guard at != nil || (bullet && part != .other), text.contains(where: \.isLetter), !text.lowercased().hasPrefix("none") else { continue }
        var owner: String?
        if part == .actions, let m = text.firstMatch(of: /^([^:]{1,60}):\s+\S/) { owner = String(m.1) }
        out.append(Point(says: text, owner: owner, at: at))
    }
    for item in actionItems(summary) {
        let (task, at) = citedTime(item.task)
        out.append(Point(says: "\(item.owner): \(task)", owner: item.owner, at: at))
    }
    return out
}

private let common: Set<String> = [
    "the", "and", "for", "with", "that", "this", "from", "into", "onto", "will", "would", "should", "could", "shall", "can", "has", "have", "had", "are", "was",
    "were", "been", "being", "they", "them", "their", "she", "her", "his", "him", "you", "your", "our", "its", "who", "what", "when", "where", "which", "there",
    "then", "than", "but", "not", "all", "any", "some", "one", "about", "also", "just", "let", "lets", "get", "got", "make", "made", "going", "need", "needs",
    "agreed", "decided", "decision", "settled", "team", "group", "meeting", "everyone", "each", "said", "say", "yes", "okay", "right", "well", "like", "think", "know",
]

/// The words that carry meaning, cut short so "booked", "booking" and "book" are one
func keywords(_ text: String) -> [String] {
    text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: Locale(identifier: "en")).lowercased()
        .replacingOccurrences(of: "'", with: "").replacingOccurrences(of: "\u{2019}", with: "")
        .split { !$0.isLetter && !$0.isNumber }
        .compactMap { part in
            var w = String(part)
            guard w.count >= 3 || w.contains(where: \.isNumber), !common.contains(w) else { return nil }
            for end in ["ing", "ed", "es", "s"] where w.hasSuffix(end) && w.count - end.count >= 3 { w.removeLast(end.count); break }
            if w.count > 3, w.hasSuffix("e") { w.removeLast() }
            if w.count > 3, let last = w.last, w.dropLast().last == last { w.removeLast() }
            return w
        }
}

/// Where in the lines a point was said: up to three lines together, nil when nowhere is sure enough
struct TranscriptFinder {
    let lines: [Segment]
    private let words: [Set<String>]
    private let weight: [String: Double]
    private let unheard: Double

    init(_ lines: [Segment]) {
        self.lines = lines
        words = lines.map { Set(keywords($0.text)) }
        var seen: [String: Int] = [:]
        for w in words.joined() { seen[w, default: 0] += 1 }
        let n = Double(lines.count)
        // A word said all the time tells little about the place
        weight = seen.mapValues { log(1 + n / Double($0)) }
        unheard = log(1 + n)
    }

    /// - Parameter theirs: the voices of whoever took it on
    func find(_ text: String, theirs: Set<Int64> = []) -> ClosedRange<Int>? {
        let wanted = Set(keywords(text))
        let total = wanted.reduce(0) { $0 + (weight[$1] ?? unheard) }
        guard total > 0, wanted.count >= ShortVersionRules.words else { return nil }
        var best: (score: Double, at: ClosedRange<Int>)?
        for i in lines.indices {
            var heard: Set<String> = []
            for j in i..<min(i + 3, lines.count) {
                if j > i, lines[j].start - lines[j - 1].end > 15 { break }
                heard.formUnion(words[j].intersection(wanted))
                let share = heard.reduce(0) { $0 + (weight[$1] ?? 0) } / total
                guard heard.count >= ShortVersionRules.words, share >= ShortVersionRules.share else { continue }
                let said = lines[i...j].contains { $0.speaker.map(theirs.contains) ?? false }
                let score = share + (said ? 0.1 : 0) - 0.05 * Double(j - i)
                // Said twice as well: the later time is where it was settled
                if score >= (best?.score ?? 0) { best = (score, i...j) }
            }
        }
        return best?.at
    }
}

/// The moments of a meeting's short version, in the order they were said
/// - Parameter speakers: each voice's name, so what someone took on is looked for where they speak
public func shortVersion(segments: [Segment], summary: String?, speakers: [Int64: String] = [:], length: Double) -> [Moment] {
    typealias R = ShortVersionRules
    let lines = segments.sorted { $0.start < $1.start }
    guard let summary, !lines.isEmpty else { return [] }
    let finder = TranscriptFinder(lines)
    let names = Array(speakers.values)
    var found: [Moment] = []
    for point in points(summary) {
        let start: Double, end: Double, next: Int
        if let at = point.at {
            guard at < length else { continue }
            // Times are written in whole seconds, so a line may begin just after its time
            let i = lines.lastIndex { $0.start < at + 1 }
            start = i.map { at - lines[$0].start <= R.inside ? lines[$0].start : at } ?? at
            end = i.map { lines[$0].end } ?? at + R.least
            next = (i ?? -1) + 1
        } else {
            let theirs = Set(speakers.filter { slot in point.owner.map { owns($0, slot.value, among: names) } ?? false }.keys)
            let words = point.owner.map { String(point.says.dropFirst($0.count + 1)) } ?? point.says
            guard let at = finder.find(words, theirs: theirs) else { continue }
            (start, end, next) = (lines[at.lowerBound].start, lines[at.upperBound].end, at.upperBound + 1)
        }
        let from = max(0, start - R.lead)
        var (to, i) = (end, next)
        while to - from < R.least, i < lines.count { to = max(to, lines[i].end); i += 1 }
        to = min(max(to, from + R.least), from + R.most, length)
        if to > from { found.append(Moment(from: from, to: to, says: [point.says])) }
    }
    var out: [Moment] = []
    for m in found.sorted(by: { $0.from < $1.from }) {
        if let last = out.last, m.from <= last.to + R.near {
            out[out.count - 1].to = max(last.to, m.to)
            out[out.count - 1].says += m.says.filter { !last.says.contains($0) }
        } else { out.append(m) }
    }
    return out
}

public func momentsLength(_ moments: [Moment]) -> Double { moments.reduce(0) { $0 + $1.to - $1.from } }

/// Worth offering: something was found, and it saves real time
public func isShort(_ moments: [Moment], length: Double) -> Bool { !moments.isEmpty && length > 0 && momentsLength(moments) < length * 0.6 }

/// What to do at a place in the recording while only the moments play
public enum MomentStep: Equatable, Sendable {
    case playing(Int)
    /// Between two moments: go to the next one
    case skip(Int)
    case over
}

public func momentStep(_ moments: [Moment], at t: Double) -> MomentStep {
    guard let i = moments.firstIndex(where: { t < $0.to }) else { return .over }
    // A player can land a little before where it was sent
    return t < moments[i].from - 0.5 ? .skip(i) : .playing(i)
}
