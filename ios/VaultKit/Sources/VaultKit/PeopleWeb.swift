// Who was in meetings with whom (plan PY6 to PY8), worked out on the device from the meetings it
// has. Nothing is stored. A person is counted once per meeting. Two person files with one name
// (added on two devices) are one person, as on the desktop.

import Foundation

public struct PersonInWeb: Identifiable, Equatable, Sendable {
    public let person: Person
    public let meetings: Int
    /// When they were last in a meeting
    public let last: String?
    /// The folder they are mostly met in
    public let folder: String?
    public var id: String { person.id }
}

public struct PeopleLink: Equatable, Sendable {
    public let a: String
    public let b: String
    public let meetings: Int
}

/// Every person file's ID with the ID of the person it stands for.
public func samePeople(_ people: [Person]) -> [String: String] {
    let byID = Dictionary(people.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
    var first: [String: String] = [:]
    var out: [String: String] = [:]
    for person in people.sorted(by: { $0.id < $1.id }) {
        var (at, seen) = (person, Set([person.id]))
        // Section 8: at most 8 hops, and never round in a circle
        while seen.count <= 8, let next = at.mergedInto.flatMap({ byID[$0] }) {
            at = next
            // The first person seen twice ends it
            if !seen.insert(next.id).inserted { break }
        }
        let name = at.name.lowercased()
        // The first name's file may itself come later in the order: it is the same name either way
        out[person.id] = first[name] ?? at.id
        if first[name] == nil { first[name] = at.id }
    }
    return out
}

public struct PeopleWeb: Sendable {
    public private(set) var people: [PersonInWeb]
    public private(set) var links: [PeopleLink]
    /// People left out by `most`
    public private(set) var left = 0

    /// - Parameter meetings: each with the folder it is in
    /// - Parameter folder: only meetings in this folder
    /// - Parameter since: only meetings from then on
    /// With no filter everyone is listed, also those in no meeting.
    public init(people files: [Person], meetings: [(note: Note, folder: String?)], folder: String? = nil, since: Date? = nil) {
        let same = samePeople(files)
        var count: [String: Int] = [:], last: [String: String] = [:], places: [String: [String: Int]] = [:]
        var together: [String: [String: Int]] = [:]
        for (note, place) in meetings {
            let when = note.started ?? note.created
            if let folder, place != folder { continue }
            if let since, (parseWhen(when) ?? .distantPast) < since { continue }
            let there = Set(note.speakers.compactMap { $0.person.flatMap { same[$0] } }).sorted()
            for (i, id) in there.enumerated() {
                count[id, default: 0] += 1
                last[id] = max(last[id] ?? "", when)
                if let place { places[id, default: [:]][place, default: 0] += 1 }
                for other in there[(i + 1)...] { together[id, default: [:]][other, default: 0] += 1 }
            }
        }
        let filtered = folder != nil || since != nil
        people = files.filter { same[$0.id] == $0.id && (!filtered || count[$0.id] != nil) }.map { p in
            let home = places[p.id]?.max { ($0.value, $1.key) < ($1.value, $0.key) }?.key
            return PersonInWeb(person: p, meetings: count[p.id] ?? 0, last: last[p.id], folder: home)
        }
        links = together.flatMap { a, others in others.map { PeopleLink(a: a, b: $0.key, meetings: $0.value) } }
            .sorted { ($1.meetings, $0.a, $0.b) < ($0.meetings, $1.a, $1.b) }
    }

    /// The people met most, so a large web stays readable.
    public func most(_ limit: Int) -> PeopleWeb {
        let met = sorted(.most).filter { $0.meetings > 0 }
        var web = self
        web.people = Array(met.prefix(limit))
        web.left = met.count - web.people.count
        let kept = Set(web.people.map(\.id))
        web.links = links.filter { kept.contains($0.a) && kept.contains($0.b) }
        return web
    }

    public enum Order: String, CaseIterable, Sendable { case name, recent, most }

    public func sorted(_ order: Order) -> [PersonInWeb] {
        people.sorted { a, b in
            switch order {
            case .recent where a.last != b.last: return (a.last ?? "") > (b.last ?? "")
            case .most where a.meetings != b.meetings: return a.meetings > b.meetings
            default:
                let byName = a.person.name.localizedStandardCompare(b.person.name)
                return byName == .orderedSame ? a.id < b.id : byName == .orderedAscending
            }
        }
    }

    /// Who someone meets with most, first
    public func meetsWith(_ id: String) -> [(person: PersonInWeb, meetings: Int)] {
        let byID = Dictionary(people.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        return links.compactMap { l in
            guard l.a == id || l.b == id, let other = byID[l.a == id ? l.b : l.a] else { return nil }
            return (other, l.meetings)
        }
    }
}

/// How big a person is drawn
public func webRadius(_ meetings: Int) -> Double { 9 + min(13, Double(meetings).squareRoot() * 3) }

/// Where to draw each person: people who meet often are near each other. The same every time for
/// the same web; nobody overlaps, and everyone is inside the size.
public func webLayout(_ web: PeopleWeb, width: Double, height: Double) -> [String: (x: Double, y: Double)] {
    let people = web.sorted(.most)
    let n = people.count
    guard n > 0, width > 0, height > 0 else { return [:] }
    let index = Dictionary(uniqueKeysWithValues: people.enumerated().map { ($1.id, $0) })
    let radius = people.map { webRadius($0.meetings) }
    // Room for half a name at the sides and a name below
    let (side, top, bottom) = (min(42, width / 4), 26.0, 40.0)
    // From the middle outwards, the people met most first
    var at = (0..<n).map { i -> (x: Double, y: Double) in
        let (r, angle) = ((Double(i) / Double(n)).squareRoot() * 0.42, Double(i) * 2.399963)
        return (width * (0.5 + r * cos(angle)), height * (0.5 + r * sin(angle)))
    }
    let links = web.links.compactMap { l in index[l.a].flatMap { a in index[l.b].map { (a: a, b: $0, pull: min(2, 0.6 + Double(l.meetings) * 0.2)) } } }
    let ideal = (width * height / Double(n)).squareRoot() * 0.62
    func keepInside() {
        for i in 0..<n {
            at[i].x = min(width - side, max(side, at[i].x))
            at[i].y = min(height - bottom - radius[i], max(top + radius[i], at[i].y))
        }
    }
    let rounds = 260
    for round in 0..<rounds {
        var move = [(x: Double, y: Double)](repeating: (0, 0), count: n)
        for i in 0..<n {
            for j in (i + 1)..<max(i + 1, n) {
                let (dx, dy) = (at[i].x - at[j].x, at[i].y - at[j].y)
                let d = max(1, (dx * dx + dy * dy).squareRoot())
                let push = ideal * ideal / d / d
                move[i].x += dx * push; move[i].y += dy * push
                move[j].x -= dx * push; move[j].y -= dy * push
            }
            move[i].x += (width / 2 - at[i].x) * 0.5
            move[i].y += (height / 2 - at[i].y) * 0.5
        }
        for l in links {
            let (dx, dy) = (at[l.a].x - at[l.b].x, at[l.a].y - at[l.b].y)
            let pull = (dx * dx + dy * dy).squareRoot() / ideal * l.pull
            move[l.a].x -= dx * pull; move[l.a].y -= dy * pull
            move[l.b].x += dx * pull; move[l.b].y += dy * pull
        }
        let step = min(width, height) * 0.1 * (1 - Double(round) / Double(rounds))
        for i in 0..<n {
            let length = max(0.001, (move[i].x * move[i].x + move[i].y * move[i].y).squareRoot())
            at[i].x += move[i].x / length * min(length, step)
            at[i].y += move[i].y / length * min(length, step)
        }
        keepInside()
    }
    // Apart, with room for the name under each
    for _ in 0..<120 {
        var moved = false
        for i in 0..<n {
            for j in (i + 1)..<max(i + 1, n) {
                var (dx, dy) = (at[i].x - at[j].x, at[i].y - at[j].y)
                if dx == 0, dy == 0 { (dx, dy) = (1, Double(i - j)) }
                let d = (dx * dx + dy * dy).squareRoot()
                let apart = radius[i] + radius[j] + 20
                guard d < apart else { continue }
                let by = (apart - d) / 2 / d
                at[i].x += dx * by; at[i].y += dy * by
                at[j].x -= dx * by; at[j].y -= dy * by
                moved = true
            }
        }
        keepInside()
        if !moved { break }
    }
    return Dictionary(uniqueKeysWithValues: people.enumerated().map { ($1.id, at[$0]) })
}

// ===== What people agreed to do =====

public struct ActionItem: Equatable, Sendable {
    public let owner: String
    public let task: String
    public let due: String?
}

private func cells(_ line: Substring) -> [String] {
    var text = line.trimmingCharacters(in: .whitespaces)[...]
    while text.hasPrefix("|") { text = text.dropFirst() }
    while text.hasSuffix("|") { text = text.dropLast() }
    return text.split(separator: "|", omittingEmptySubsequences: false).map {
        $0.replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "__", with: "").trimmingCharacters(in: .whitespaces)
    }
}

/// Without the times it cites
private func uncited(_ text: some StringProtocol) -> String {
    String(text).replacing(/\s*[\[(][0-9]{1,2}:[0-9]{2}(:[0-9]{2})?[\])]/, with: "").trimmingCharacters(in: .whitespaces)
}

/// An item under a heading about actions that names nobody
private func unlisted(_ line: Substring) -> ActionItem? {
    guard let m = line.trimmingCharacters(in: .whitespaces).wholeMatch(of: /[-*+]\s+(?:\[[ xX]\]\s*)?(.+)/) else { return nil }
    var (task, due) = dueIn(uncited(m.1.replacing(/[*`]/, with: "")))
    // "**Unassigned**: book the room"
    if let colon = task.firstIndex(of: ":"), nobody.contains(task[..<colon].trimmingCharacters(in: .whitespaces).lowercased()) {
        task = task[task.index(after: colon)...].trimmingCharacters(in: .whitespaces)
    }
    let words = task.lowercased().trimmingCharacters(in: .init(charactersIn: "."))
    // "None identified", "No action items were noted", but not "None of the benches fit, so..."
    let nothing = nobody.contains(words) || words == "nothing"
        || (["none ", "no action", "no task", "no next step", "no follow"].contains(where: words.hasPrefix)
            && (words.split(whereSeparator: \.isWhitespace).count <= 3
                || ["noted", "identified", "recorded", "mentioned", "assigned", "discussed", "found", "agreed"].contains(where: words.hasSuffix)))
    return nothing || !task.contains { $0.isLetter || $0.isNumber } ? nil : ActionItem(owner: "", task: task, due: due)
}

/// "- **Sam**: Order benches (due Friday) [7:10]", the way the desktop's summaries write an action
private func listed(_ line: Substring) -> ActionItem? {
    guard let m = line.trimmingCharacters(in: .whitespaces).wholeMatch(of: /[-*+]\s*(?:\[[ xX]\]\s*)?\*\*([^*]+?)(?::\s*\*\*|\*\*\s*:)\s*(.+)/) else { return nil }
    let plain = m.2.replacing(/\s*[\[(][0-9]{1,2}:[0-9]{2}(:[0-9]{2})?[\])]/, with: "").replacing(/[*`]/, with: "").trimmingCharacters(in: .whitespaces)
    let (task, due) = dueIn(plain)
    let owner = m.1.trimmingCharacters(in: .whitespaces)
    return task.isEmpty || owners(owner).isEmpty ? nil : ActionItem(owner: owner, task: task, due: due)
}

/// Rows of every table in a summary that has an Owner column (the desktop's network.rs, PG6), and
/// the items under a heading about actions that begin with a name in bold.
public func actionItems(_ markdown: String) -> [ActionItem] { everyTask(markdown).filter { !$0.owner.isEmpty } }

/// The same with what has no owner this app can read, so nothing goes missing without a word
public func everyTask(_ markdown: String) -> [ActionItem] {
    let lines = markdown.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
    func isRow(_ i: Int) -> Bool { i < lines.count && lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("|") }
    func isRule(_ i: Int) -> Bool { isRow(i) && cells(lines[i]).allSatisfy { !$0.isEmpty && $0.allSatisfy { "-: ".contains($0) } } }
    func nothing(_ s: String) -> Bool { let l = s.lowercased(); return l.hasPrefix("none") || ["n/a", "-", "tbd"].contains(l) }
    let tasks = ["task", "action", "deliverable", "planned", "work", "item", "to do", "todo", "description", "experiment"]
    var out: [ActionItem] = []
    var actions = false
    var i = 0
    while i < lines.count {
        guard isRow(i), isRule(i + 1) else {
            let line = lines[i].trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("#") || line.wholeMatch(of: /\*\*[^*]+\*\*:?/) != nil {
                actions = ["action", "next step", "follow-up", "follow up", "to do", "commitment"].contains { line.lowercased().contains($0) }
            } else if actions, let item = listed(lines[i]) ?? unlisted(lines[i]) {
                out.append(item)
            }
            i += 1
            continue
        }
        let names = cells(lines[i]).map { $0.lowercased() }
        let owner = names.firstIndex { ["owner", "owners", "assignee", "assigned to", "who", "responsible"].contains($0) }
        let task = names.firstIndex { n in n == "what" || tasks.contains { n.contains($0) } }
        let due = names.firstIndex { $0.hasPrefix("due") || $0.contains("deadline") || $0 == "when" }
        i += 2
        while isRow(i) {
            let row = cells(lines[i])
            func get(_ c: Int?) -> String? { c.flatMap { $0 < row.count && !row[$0].isEmpty && !nothing(row[$0]) ? row[$0] : nil } }
            if owner != nil, let what = get(task) { out.append(ActionItem(owner: get(owner) ?? "", task: uncited(what), due: get(due))) }
            i += 1
        }
    }
    return out
}

/// Whether an owner cell ("Sam and Alex") names this person: the full name, or the first name alone
/// when nobody else has it. "Sam Smith" never takes Sam Brown's task.
public func owns(_ owner: String, _ name: String, among names: [String]) -> Bool {
    func words(_ s: String) -> [String] { s.lowercased().split(whereSeparator: \.isWhitespace).map(String.init) }
    let mine = words(name)
    guard let first = mine.first else { return false }
    let shared = Set(names.map { words($0) }.filter { $0.first == first }).count > 1
    let parts = owner.replacing(/(?i)\s+and\s+|\s*[,&\/;]\s*/, with: "\u{1}").split(separator: "\u{1}")
    return parts.contains { part in
        let said = words(part.trimmingCharacters(in: .alphanumerics.inverted))
        if said == mine { return true }
        let initial = said.count == 2 && said[1].trimmingCharacters(in: .init(charactersIn: ".")).count == 1
        return !shared && first.count >= 3 && said.first == first && (said.count == 1 || initial)
    }
}
