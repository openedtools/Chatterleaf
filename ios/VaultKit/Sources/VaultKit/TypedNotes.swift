// What typed notes say was promised and decided: the desktop's rules (desktop/src-tauri/src/
// typed.rs and desktop/src/lib/typed.ts), so both apps read a note alike. No AI is asked:
//
// * `[ ] Lou: chase the hall by Friday` (with or without a list mark in front) is something Lou
//   took on; `[ ] me: ...`, or no name, is the person's own. `[x]` is done.
// * `Decision: two benches` (or `Decided:`) is a decision.

import Foundation

/// Whose a note's promise is
public enum Whose: Equatable, Sendable {
    /// The person's own: no name, or "me"
    case mine
    /// These, as written: people the library knows, or "me" among them
    case theirs([String])
    /// It begins like a name the library does not know, so nobody is guessed
    case unsure
}

/// Something a note says someone took on
public struct Noted: Equatable, Sendable {
    public let whose: Whose
    public let task: String
    public let due: String?
    public let done: Bool
    /// The line's words, to find it again, and how many before it say the same
    public let line: String
    public let nth: Int
}

// ===== Lines =====

/// The lines of a text, places kept. A "\r\n" is one letter to Swift, so scalars are read.
private func lines(_ text: String) -> [Substring] {
    text.unicodeScalars.split(separator: "\n", omittingEmptySubsequences: false).map { Substring($0) }
}

private func trimmed(_ text: some StringProtocol) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
private func says(_ text: some StringProtocol) -> Bool { text.contains { $0.isLetter || $0.isNumber } }

/// The words after a list mark
private func item(_ line: some StringProtocol) -> String {
    let line = trimmed(line)
    return ["- ", "* ", "+ "].contains(where: line.hasPrefix) ? trimmed(line.dropFirst(2)) : line
}

/// A line's box: where it stands, whether it is ticked, and the words after it
private struct Boxed {
    let at: Range<String.Index>
    let done: Bool
    let words: String
}

private let boxes = ["[ ]", "[]", "[x]", "[X]", "\\[ \\]", "\\[\\]", "\\[x\\]", "\\[X\\]"]

/// The box a line begins with, also as the desktop's editor escapes it. `[x](address)` is a link.
private func boxed(_ line: Substring) -> Boxed? {
    let all = line.unicodeScalars
    func past(_ from: String.Index) -> String.Index { all[from...].firstIndex { !$0.properties.isWhitespace } ?? all.endIndex }
    var from = past(all.startIndex)
    if from < all.endIndex, "-*+".unicodeScalars.contains(all[from]), all[all.index(after: from)...].first == " " { from = past(all.index(after: from)) }
    for box in boxes where all[from...].starts(with: box.unicodeScalars) {
        let end = all.index(from, offsetBy: box.unicodeScalars.count)
        guard end == all.endIndex || all[end].properties.isWhitespace else { return nil }
        return Boxed(at: from..<end, done: box.lowercased().contains("x"), words: trimmed(Substring(all[end...])))
    }
    return nil
}

/// A boxed line's words without Markdown's marks, the same however the line is stored
private func wordsOf(_ text: String) -> String {
    text.filter { !"\\*_~`".contains($0) }.split(whereSeparator: \.isWhitespace).joined(separator: " ")
}

/// A line as it reads: escapes, bold and code marks gone, a link as its words
private func readable(_ text: some StringProtocol) -> String {
    var out = ""
    var rest = Substring(text)
    while let c = rest.first {
        if c == "\\", let next = rest.dropFirst().first, next.isASCII, next.isPunctuation || next.isSymbol {
            out.append(next)
            rest = rest.dropFirst(2)
        } else if let mark = ["**", "~~", "`"].first(where: rest.hasPrefix) {
            rest = rest.dropFirst(mark.count)
        } else if c == "[", let link = rest.prefixMatch(of: /\[([^\[]*?)\]\(([^)\s]*)\)/) {
            out += link.1
            rest = rest[link.range.upperBound...]
        } else {
            out.append(c)
            rest = rest.dropFirst()
        }
    }
    return trimmed(out)
}

// ===== Days =====

private let days: Set<String> = [
    "mon", "monday", "tue", "tues", "tuesday", "wed", "wednesday", "thu", "thur", "thurs", "thursday", "fri", "friday", "sat", "saturday", "sun", "sunday",
]
private let soon: Set<String> = ["today", "tonight", "tomorrow", "noon", "midnight", "eod", "eow"]
private let monthNames = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"]
/// Months that are people's names too: a day must stand with them
private let alsoNames: Set<String> = ["jan", "may", "april", "june", "august"]
private let spans: Set<String> = ["week", "month", "year", "quarter"]

private func month(_ word: String) -> Int? {
    monthNames.firstIndex { $0 == word || $0.prefix(3) == word || ($0 == "september" && word == "sept") }
}

/// Whether these words name a day or an hour: "Fri", "14 January", "end of March", "5pm"
private func isWhen(_ w: ArraySlice<String>) -> Bool {
    func number(_ s: String) -> Bool { s.wholeMatch(of: /[0-9]{1,2}(st|nd|rd|th)?/) != nil }
    func year(_ s: String) -> Bool { s.wholeMatch(of: /[0-9]{4}/) != nil }
    func date(_ a: String, _ b: String) -> Bool { (number(a) && month(b) != nil) || (month(a) != nil && number(b)) }
    let w = Array(w)
    guard let first = w.first else { return false }
    if w.count == 1 {
        return days.contains(first) || soon.contains(first) || (month(first) != nil && !alsoNames.contains(first))
            || first.wholeMatch(of: /[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9][0-9:]*(am|pm)|[0-9]+:[0-9:]*/) != nil
    }
    if days.contains(first) { return (w.count == 2 && ["morning", "afternoon", "evening", "night", "noon"].contains(w[1])) || isWhen(w[1...]) }
    if w.count == 2, ["next", "this"].contains(first) { return days.contains(w[1]) || month(w[1]) != nil || spans.contains(w[1]) }
    if w.count >= 3, first == "end", w[1] == "of" {
        if w.count == 3 { return w[2] == "day" || spans.contains(w[2]) || month(w[2]) != nil }
        return w.count == 4 && ["the", "this", "next"].contains(w[2]) && (w[3] == "day" || spans.contains(w[3]))
    }
    return w.count == 2 ? date(w[0], w[1]) : w.count == 3 && year(w[2]) && date(w[0], w[1])
}

/// "Order benches (due Friday)" as the task and when it is due
func dueIn(_ text: String) -> (String, String?) {
    guard let at = text.range(of: "(due ", options: [.backwards, .caseInsensitive]) else { return (text, nil) }
    var inside = text[at.upperBound...]
    while inside.last == "." { inside = inside.dropLast() }
    guard inside.last == ")" else { return (text, nil) }
    var due = trimmed(inside.dropLast())
    while due.hasPrefix("by ") { due = String(due.dropFirst(3)) }
    return (trimmed(text[..<at.lowerBound]), due.isEmpty ? nil : due)
}

/// "send the budget by Fri" as the task and its day; other uses of "by" stay in the task
func byWhen(_ text: String) -> (String, String?) {
    let found = dueIn(text)
    if found.1 != nil { return found }
    guard let at = text.range(of: " by ", options: [.backwards, .caseInsensitive]) else { return (text, nil) }
    var when = trimmed(text[at.upperBound...])
    while when.last == "." { when.removeLast() }
    let words = when.split(whereSeparator: \.isWhitespace).map { $0.lowercased().trimmingCharacters(in: .init(charactersIn: ",")) }
    let task = trimmed(text[..<at.lowerBound])
    return !task.isEmpty && isWhen(words[...]) ? (task, when) : (text, nil)
}

/// The day a promise is due, reckoned from its meeting ("Friday" is the first one after it), or
/// nil when the words do not name one day for certain
public func dueDay(_ due: String?, met: Date?, calendar: Calendar = .current) -> Date? {
    guard let due, let met else { return nil }
    var gregorian = Calendar(identifier: .gregorian)
    gregorian.timeZone = calendar.timeZone
    let from = gregorian.startOfDay(for: met)
    func plus(_ n: Int) -> Date? { gregorian.date(byAdding: .day, value: n, to: from) }
    /// That day, unless there is none (31 June)
    func real(_ y: Int, _ m: Int, _ d: Int) -> Date? {
        guard let day = gregorian.date(from: DateComponents(year: y, month: m, day: d)) else { return nil }
        let c = gregorian.dateComponents([.year, .month, .day], from: day)
        return c.year == y && c.month == m && c.day == d ? day : nil
    }
    let words = due.lowercased().replacing(/[.,]/, with: " ").replacing(/\b([0-9]{1,2})(st|nd|rd|th)\b/) { $0.1 }
        .split(whereSeparator: \.isWhitespace).map(String.init).filter { !["on", "by", "of"].contains($0) }
    guard let first = words.first else { return nil }
    if words.count == 1 {
        if ["today", "tonight", "eod"].contains(first) { return plus(0) }
        if first == "tomorrow" { return plus(1) }
        if days.contains(first), let day = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"].firstIndex(of: String(first.prefix(3))) {
            let ahead = (day + 1 - gregorian.component(.weekday, from: from) + 7) % 7
            return plus(ahead == 0 ? 7 : ahead)
        }
        guard let iso = first.wholeMatch(of: /([0-9]{4})-([0-9]{2})-([0-9]{2})/) else { return nil }
        return real(Int(iso.1)!, Int(iso.2)!, Int(iso.3)!)
    }
    let rest = days.contains(first) ? Array(words.dropFirst()) : words
    guard rest.count == 2 || rest.count == 3, let n = rest.firstIndex(where: { $0.wholeMatch(of: /[0-9]{1,2}/) != nil }), n < 2, let m = month(rest[1 - n]) else { return nil }
    let day = Int(rest[n])!
    if rest.count == 3 { return rest[2].wholeMatch(of: /[0-9]{4}/) != nil ? real(Int(rest[2])!, m + 1, day) : nil }
    let year = gregorian.component(.year, from: from)
    guard let here = real(year, m + 1, day) else { return nil }
    // "5 January", said in December
    return from.timeIntervalSince(here) > 60 * 86_400 ? real(year + 1, m + 1, day) : here
}

/// Whether its day, when that is certain, has passed
public func isOverdue(_ due: String?, met: Date?, now: Date = Date(), calendar: Calendar = .current) -> Bool {
    dueDay(due, met: met, calendar: calendar).map { $0 < calendar.startOfDay(for: now) } ?? false
}

// ===== Who =====

/// Whether a name is the person writing the notes
func isMe(_ name: String) -> Bool { ["me", "i", "myself"].contains(name.lowercased()) }

/// Written where nobody was named
let nobody: Set<String> = ["tbd", "n/a", "na", "none", "unassigned", "unknown", "not stated", "not specified"]

/// The names in an owner's place: "Sam, Priya", "Sam & Priya", "Sam and Priya"
func owners(_ written: String) -> [String] {
    var out: [String] = []
    for part in written.split(whereSeparator: { ",;/&+".contains($0) }) {
        for words in part.split(whereSeparator: \.isWhitespace).split(whereSeparator: { $0.lowercased() == "and" }) {
            let name = String(words.joined(separator: " ").drop { $0 == "@" })
            if says(name), !nobody.contains(name.lowercased()), !out.contains(name) { out.append(name) }
        }
    }
    return out
}

/// Whose the words before a colon make it, or nil when they are no name at all
private func named(_ before: some StringProtocol, _ known: (String) -> Bool) -> Whose? {
    let before = trimmed(before)
    // "Finch, Ada" is one person when the library has them so
    let who = known(before) ? [before] : owners(before)
    guard !who.isEmpty else { return nil }
    if who.allSatisfy({ isMe($0) || known($0) }) { return who.allSatisfy(isMe) ? .mine : .theirs(who) }
    // "Dana", "Dana Reed": like a name, but not "URGENT" or "Friday"
    func likeAName(_ n: String) -> Bool {
        let words = n.split(whereSeparator: \.isWhitespace)
        return words.count <= 3 && !days.contains(n.lowercased())
            && (words.allSatisfy { $0.first!.isUppercase && $0.dropFirst().contains(where: \.isLowercase) }
                // One word in a script with no capitals
                || n.allSatisfy { $0.isLetter && !$0.isUppercase && !$0.isLowercase })
    }
    return who.allSatisfy { isMe($0) || known($0) || likeAName($0) } ? .unsure : nil
}

// ===== What the notes say =====

/// Everything the notes say someone took on, in order. `known` says who the library has.
public func noted(_ markdown: String, known: (String) -> Bool) -> [Noted] {
    var out: [Noted] = []
    for line in lines(markdown) {
        guard let box = boxed(line) else { continue }
        let key = wordsOf(box.words)
        let words = readable(box.words)
        var (whose, task) = (Whose.mine, words)
        if let colon = words.firstIndex(of: ":"), let who = named(words[..<colon], known) {
            whose = who
            // The name nobody knows stays in the words, for the person to see
            if who != .unsure { task = trimmed(words[words.index(after: colon)...]) }
        }
        let (what, due) = byWhen(task)
        if says(what) { out.append(Noted(whose: whose, task: what, due: due, done: box.done, line: key, nth: out.count { $0.line == key })) }
    }
    return out
}

/// What a line decides, when it says so
private func decision(_ line: Substring) -> String? {
    let line = readable(item(line))
    guard let colon = line.firstIndex(of: ":"), ["decision", "decisions", "decided", "agreed"].contains(trimmed(line[..<colon]).lowercased()) else { return nil }
    let rest = trimmed(line[line.index(after: colon)...])
    return says(rest) ? rest : nil
}

public func notedDecisions(_ markdown: String) -> [String] { lines(markdown).compactMap(decision) }

/// The first few other lines of the notes, for remembering what the meeting was
public func opening(_ markdown: String, _ most: Int) -> [String] {
    var out: [String] = []
    for line in lines(markdown) where out.count < most && boxed(line) == nil && decision(line) == nil {
        let words = item(line)
        guard !words.hasPrefix("[image") else { continue }
        let read = readable(words.drop { $0 == "#" })
        if says(read) { out.append(read) }
    }
    return out
}

/// How notes begin, to tell unnamed meetings apart
public func firstWords(_ markdown: String) -> String? {
    let most = 60
    for line in lines(markdown) {
        var words = item(line)
        if let number = words.prefixMatch(of: /[0-9]+\.\s/) { words = String(words[number.range.upperBound...]) }
        words = readable((boxed(words[...])?.words ?? words).drop { $0 == "#" })
        guard !words.hasPrefix("[image"), says(words) else { continue }
        return words.count > most ? trimmed(words.prefix(most)) + "\u{2026}" : words
    }
    return nil
}

// ===== Changing a line =====

/// The text with the box of one line ticked or not: the `nth` whose words are `line`. Nothing
/// else in it changes. Nil when the line is not there any more.
public func ticked(_ markdown: String, line: String, nth: Int, done: Bool) -> String? {
    tick(markdown, line, nth, done) { _ in true }
}

/// The same in a meeting's whole body, where only what is under Notes counts
public func tickedBody(_ body: String, line: String, nth: Int, done: Bool) -> String? {
    var inSummary = false
    return tick(body, line, nth, done) { text in
        // As `bodySections` tells them apart
        let words = text.unicodeScalars.last == "\r" ? Substring(text.unicodeScalars.dropLast()) : text
        if words == "## Summary" { inSummary = true } else if words == "## Notes" { inSummary = false }
        return !inSummary
    }
}

private func tick(_ text: String, _ line: String, _ nth: Int, _ done: Bool, counts: (Substring) -> Bool) -> String? {
    let key = wordsOf(line)
    var before = 0
    for one in lines(text) {
        guard counts(one), let box = boxed(one), wordsOf(box.words) == key else { continue }
        guard before == nth else { before += 1; continue }
        let mark = done ? "[x]" : "[ ]"
        let new = text[box.at].hasPrefix("\\") ? (done ? "\\[x\\]" : "\\[ \\]") : mark
        // Joined as scalars, so an accent or a line break beside the box stays as it was
        var out = String.UnicodeScalarView()
        out.append(contentsOf: text.unicodeScalars[..<box.at.lowerBound])
        out.append(contentsOf: new.unicodeScalars)
        out.append(contentsOf: text.unicodeScalars[box.at.upperBound...])
        return String(out)
    }
    return nil
}

/// A mark a line can be given
public enum LineMark: Equatable, Sendable {
    /// Something this person took on; nil when nobody is named yet
    case promise(String?)
    case decision
}

/// Marks the line the cursor is on, keeping its words: what to put where. A name the line had
/// before (one of `people`) gives way, a tick stays, and a picture's line is left alone. Marked
/// the same way again, it is plain. Places are as a text field counts them (UTF-16).
public func markLine(_ text: String, at: Int, as mark: LineMark, people: [String]) -> (range: NSRange, text: String) {
    let all = text as NSString
    let at = min(max(at, 0), all.length)
    let before = all.range(of: "\n", options: .backwards, range: NSRange(location: 0, length: at))
    let from = before.location == NSNotFound ? 0 : before.location + 1
    let after = all.range(of: "\n", range: NSRange(location: at, length: all.length - at))
    let range = NSRange(location: from, length: (after.location == NSNotFound ? all.length : after.location) - from)
    let line = all.substring(with: range)
    guard line.prefixMatch(of: /(?i)\s*\[image/) == nil, let m = line.prefixMatch(of: /(?i)(\s*)(?:[-*+] )?(?:(\[[ x]?\]) ?|(decision|decided): ?)?/) else { return (range, line) }
    var words = String(line[m.range.upperBound...])
    var had: String?
    if m.2 != nil, let colon = words.firstIndex(of: ":") {
        let name = trimmed(words[..<colon].replacing("**", with: "")).lowercased()
        if (["me"] + people).contains(where: { $0.lowercased() == name }) {
            had = name
            var rest = words[words.index(after: colon)...]
            if rest.hasPrefix("**") { rest = rest.dropFirst(2) }
            words = String(rest.drop(while: \.isWhitespace))
        }
    }
    let space = String(m.1)
    switch mark {
    case .decision:
        return (range, m.3 != nil ? space + words : "\(space)- Decision: \(words)")
    case let .promise(who):
        if let who, had == who.lowercased() { return (range, space + words) }
        let box = m.2.map { $0.lowercased().contains("x") } == true ? "[x]" : "[ ]"
        return (range, "\(space)- \(box) \(who.map { "\($0): " } ?? "")\(words)")
    }
}

// ===== For showing =====

/// A line of the notes with a box
public struct NoteBox: Hashable, Sendable {
    /// Its words as written, marks and all
    public let words: String
    /// What `ticked` finds it by
    public let line: String
    public let nth: Int
    public let done: Bool
    /// How far in it stands under other lines
    public let depth: Int
}

/// The notes in order: text as written, and each line with a box
public enum NotePart: Hashable, Sendable {
    case text(String)
    case box(NoteBox)
}

public func noteParts(_ markdown: String) -> [NotePart] {
    var out: [NotePart] = []
    var text: [String] = []
    var seen: [String: Int] = [:]
    func flush() {
        if text.contains(where: { !trimmed($0).isEmpty }) { out.append(.text(text.joined(separator: "\n"))) }
        text = []
    }
    for line in lines(markdown) {
        guard let box = boxed(line), says(box.words) else {
            text.append(String(line.unicodeScalars.last == "\r" ? Substring(line.unicodeScalars.dropLast()) : line))
            continue
        }
        flush()
        let key = wordsOf(box.words)
        let space = line.prefix { $0 == " " || $0 == "\t" }.reduce(0) { $0 + ($1 == "\t" ? 2 : 1) }
        out.append(.box(NoteBox(words: box.words, line: key, nth: seen[key, default: 0], done: box.done, depth: min(space / 2, 4))))
        seen[key, default: 0] += 1
    }
    flush()
    return out
}

/// What Return adds to a list: the next line begins the way this one does, with an empty box when it
/// had one. On an item with no words yet, Return ends the list instead, and before an item's words it
/// moves the item down whole, tick and all. `at` is the cursor, just
/// after the new line, as a text field counts (UTF-16); nil when the line above is no list.
public func afterReturn(_ text: String, at: Int) -> (range: NSRange, text: String)? {
    let all = text as NSString
    guard at > 0, at <= all.length, all.substring(with: NSRange(location: at - 1, length: 1)) == "\n" else { return nil }
    let before = all.range(of: "\n", options: .backwards, range: NSRange(location: 0, length: at - 1))
    let from = before.location == NSNotFound ? 0 : before.location + 1
    let line = all.substring(with: NSRange(location: from, length: at - 1 - from))
    guard let m = line.prefixMatch(of: /([ \t]*[-*+] )(\[[ xX]?\] ?)?/) else { return nil }
    if !line[m.range.upperBound...].contains(where: { !$0.isWhitespace }) {
        let rest = all.range(of: "\n", range: NSRange(location: at, length: all.length - at)).location
        let after = all.substring(with: NSRange(location: at, length: (rest == NSNotFound ? all.length : rest) - at))
        let above = NSRange(location: from, length: at - from)
        if after.allSatisfy(\.isWhitespace) { return (above, "") }
        return (above, m.1 + (m.2 == nil ? "" : "[ ] ") + "\n" + line)
    }
    return (NSRange(location: at, length: 0), m.1 + (m.2 == nil ? "" : "[ ] "))
}
