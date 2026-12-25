// Before you meet (a prototype): where you left off with someone. What they and you took on, what
// was decided the last times, all read from the summaries and the typed notes on this device.
// Nothing is stored, no model is asked. The desktop's rules (desktop/src-tauri/src/promises.rs).

import Foundation

public struct Promised: Equatable, Sendable, Identifiable {
    public let id: String
    public let item: ActionItem
    public let meeting: String
    /// The people who took it on, by ID, and `you`
    public let by: Set<String>
    /// Everyone it was written for, also those the library does not know
    public let owners: [PromiseOwner]
    /// The line of the typed notes it stands on, and how many before it say the same; nil when a
    /// summary says it
    public let line: String?
    public let nth: Int
    /// Ticked in the notes
    public let done: Bool
    /// Its day is certain and has passed
    public let late: Bool
    /// That day, when it is late
    public let day: Date?
    /// Stands for the person whose device this is when they have not said which name is theirs
    public static let you = "you"
}

/// Whoever a promise was written for: the person it means, or only the words when nobody (or two
/// people) fit
public struct PromiseOwner: Hashable, Sendable {
    public let id: String?
    public let name: String
}

public struct Earlier: Equatable, Sendable, Identifiable {
    /// The meeting's
    public let id: String
    public let decisions: [String]
}

/// Who a written name means. A name that fits two people is nobody's.
public struct NamesKnown: Sendable {
    private let same: [String: String]
    /// Names in use, and those people had before
    private let now: [(id: String, words: [String])]
    private let earlier: [(id: String, words: [String])]

    public init(_ people: [Person]) {
        let same = samePeople(people)
        self.same = same
        now = people.filter { same[$0.id] == $0.id }.map { ($0.id, Self.words($0.name)) }
        // Someone merged into another, or a second file of one person, was called that too
        earlier = people.flatMap { p in ((same[p.id] == p.id ? [] : [p.name]) + p.aliases).map { (same[p.id] ?? p.id, Self.words($0)) } }
    }

    private static func words(_ name: String) -> [String] {
        name.lowercased().split { !($0.isLetter || $0.isNumber || "'\u{2019}-_".contains($0)) }.map(String.init)
    }

    private static func fits(_ said: [String], _ all: [(id: String, words: [String])]) -> Set<String> {
        let whole = all.filter { $0.words == said }
        if !whole.isEmpty { return Set(whole.map(\.id)) }
        guard let first = said.first, said.count == 1 || (said.count == 2 && said[1].count == 1) else { return [] }
        return Set(all.filter { $0.words.first == first && (said.count == 1 || ($0.words.count > 1 && $0.words.last!.hasPrefix(said[1]))) }.map(\.id))
    }

    /// Everyone a written name could be: by the names in use first, then by those they had before,
    /// which their file and the meeting's own list of who was there still say
    func could(_ written: String, in note: Note) -> Set<String> {
        let said = Self.words(written)
        guard !said.isEmpty else { return [] }
        let found = Self.fits(said, now)
        if !found.isEmpty { return found }
        let there = note.speakers.compactMap { s in s.person.flatMap { same[$0] }.map { (id: $0, words: Self.words(s.name)) } }
        return Self.fits(said, earlier + there)
    }

    func who(_ written: String, in note: Note) -> String? {
        let found = could(written, in: note)
        return found.count == 1 ? found.first : nil
    }

    /// Whose file stands for this one
    func file(_ id: String?) -> String? { id.flatMap { same[$0] } }
}

/// A line's words alone, for telling that two say the same
private func sameWords(_ text: String) -> String {
    text.lowercased().split { !($0.isLetter || $0.isNumber) }.joined(separator: " ")
}

/// "Priya to write the plan" and "Sam will test it" as theirs, when the library knows that name
private func owned(_ item: ActionItem, _ known: (String) -> Bool) -> ActionItem {
    guard item.owner.isEmpty else { return item }
    for joint in [" to ", " will ", " needs to ", " should ", ": "] {
        guard let at = item.task.range(of: joint) else { continue }
        let who = owners(String(item.task[..<at.lowerBound])), rest = item.task[at.upperBound...].trimmingCharacters(in: .whitespaces)
        if !who.isEmpty, !rest.isEmpty, who.allSatisfy(known) {
            let (task, due) = byWhen(rest)
            return ActionItem(owner: who.joined(separator: ", "), task: task, due: item.due ?? due)
        }
    }
    return item
}

/// Everything a meeting says somebody the library has took on: its notes first, then what only the
/// summary has. `me` is whoever this device belongs to, if they said.
public func promised(in note: Note, me: String?, names: NamesKnown, now: Date = Date()) -> [Promised] {
    everyPromise(in: note, me: me, names: names, now: now).filter { !$0.by.isEmpty }
}

/// The same, with what somebody the library does not know took on, and what nobody was named for
public func everyPromise(in note: Note, me: String?, names: NamesKnown, now: Date = Date()) -> [Promised] {
    let (summary, notes) = bodySections(note.body)
    let met = parseWhen(note.started ?? note.created)
    let mine = PromiseOwner(id: names.file(me) ?? Promised.you, name: "You")
    func promise(_ id: String, _ item: ActionItem, _ owners: [PromiseOwner], line: String? = nil, nth: Int = 0, done: Bool = false) -> Promised {
        let late = !done && isOverdue(item.due, met: met, now: now)
        return Promised(
            id: "\(note.id)-\(id)", item: item, meeting: note.id, by: Set(owners.compactMap(\.id)), owners: owners, line: line, nth: nth,
            done: done, late: late, day: late ? dueDay(item.due, met: met) : nil)
    }
    func people(_ written: [String]) -> [PromiseOwner] {
        var out: [PromiseOwner] = []
        for name in written {
            let one = isMe(name) ? mine : names.who(name, in: note).map { $0 == mine.id ? mine : PromiseOwner(id: $0, name: name) } ?? PromiseOwner(id: nil, name: name)
            // "Sam, Sam B." can be one person
            if !out.contains(where: { $0.id == nil ? $0.name.lowercased() == one.name.lowercased() : $0.id == one.id }) { out.append(one) }
        }
        return out
    }
    let typed = notes.map { noted($0) { !names.could($0, in: note).isEmpty } } ?? []
    var out: [Promised] = []
    var said: [String: (by: [PromiseOwner], unsure: Bool)] = [:]
    for (n, t) in typed.enumerated() {
        let (who, owner): ([PromiseOwner], String) = switch t.whose {
        case .mine: ([mine], "You")
        case let .theirs(who): (people(who), who.joined(separator: ", "))
        case .unsure: ([], "")
        }
        let p = promise("n\(n)", ActionItem(owner: owner, task: t.task, due: t.due), who, line: t.line, nth: t.nth, done: t.done)
        let words = sameWords(t.task)
        said[words] = ((said[words]?.by ?? []) + who, who.isEmpty || said[words]?.unsure == true)
        out.append(p)
    }
    for (n, item) in everyTask(summary ?? "").enumerated() {
        let item = owned(item) { names.who($0, in: note) != nil }
        var who = people(owners(item.owner))
        // A summary that tidied the notes says the same again: the note's own line stands
        if let had = said[sameWords(item.task)] {
            if had.unsure { continue }
            // Someone the library does not know, or two of that name, is told by the name
            who.removeAll { one in had.by.contains { one.id == nil ? $0.id == nil && $0.name.lowercased() == one.name.lowercased() : $0.id == one.id } }
            if who.isEmpty { continue }
        }
        out.append(promise("\(n)", item, who))
    }
    return out
}

/// What is late first, the longest late at the top; the rest as they came
public func lateFirst(_ all: [Promised]) -> [Promised] {
    all.enumerated().sorted { ($0.element.day ?? .distantFuture, $0.offset) < ($1.element.day ?? .distantFuture, $1.offset) }.map(\.element)
}

public struct BeforeYouMeet: Equatable, Sendable {
    /// Meetings where all of them were, newest first
    public var together: [String] = []
    /// The latest of those that decided something
    public var earlier: [Earlier] = []
    /// How the notes of the latest one begin
    public var opening: [String] = []
    /// What they took on in any meeting and is not ticked, late ones first, then newest first
    public var theirs: [Promised] = []
    /// What you took on in meetings any of them were in
    public var yours: [Promised] = []

    static let lastMeetings = 3
    static let noteLines = 5
    public init() {}

    /// - Parameter asked: the people about to be met
    /// - Parameter me: whoever this device belongs to, if they said
    /// - Parameter notes: every meeting, newest first
    public init(_ asked: [String], me: String?, people: [Person], notes: [Note], now: Date = Date()) {
        let names = NamesKnown(people)
        let me = names.file(me)
        let asked = Set(asked.compactMap(names.file)).subtracting([me].compactMap(\.self))
        guard !asked.isEmpty else { return }
        for note in notes {
            let there = Set(note.speakers.compactMap { names.file($0.person) })
            if asked.isSubset(of: there) {
                if together.count < Self.lastMeetings {
                    let (summary, typed) = bodySections(note.body)
                    var settled = notedDecisions(typed ?? "")
                    for d in decisions(summary ?? "") where !settled.contains(where: { sameWords($0) == sameWords(d) }) { settled.append(d) }
                    if !settled.isEmpty { earlier.append(Earlier(id: note.id, decisions: settled)) }
                    if together.isEmpty { opening = VaultKit.opening(typed ?? "", Self.noteLines) }
                }
                together.append(note.id)
            }
            for promise in promised(in: note, me: me, names: names, now: now) where !promise.done {
                // Something taken on together stands once, with theirs
                if !promise.by.isDisjoint(with: asked) { theirs.append(promise) }
                else if !there.isDisjoint(with: asked), promise.by.contains(me ?? Promised.you) { yours.append(promise) }
            }
        }
        (theirs, yours) = (lateFirst(theirs), lateFirst(yours))
    }
}

/// The bullets under a summary's heading about decisions, without the times they cite
public func decisions(_ markdown: String) -> [String] {
    var here = false
    var out: [String] = []
    for raw in markdown.split(whereSeparator: \.isNewline) {
        let line = raw.trimmingCharacters(in: .whitespaces)
        if line.hasPrefix("#") {
            let title = line.lowercased()
            here = title.contains("decision") || title.contains("decided")
        } else if here, ["- ", "* ", "+ "].contains(where: line.hasPrefix) {
            let text = line.dropFirst(2).replacingOccurrences(of: #"\*\*|__|\s*[\[(]\d{1,2}:\d{2}(:\d{2})?[\])]"#, with: "", options: .regularExpression).trimmingCharacters(in: .whitespaces)
            if text.contains(where: \.isLetter), !["none", "none noted", "n/a"].contains(text.lowercased().trimmingCharacters(in: .punctuationCharacters)) { out.append(text) }
        }
    }
    return out
}
