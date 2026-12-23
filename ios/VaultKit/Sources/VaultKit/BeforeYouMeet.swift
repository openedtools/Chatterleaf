// Before you meet (a prototype): where you left off with someone. What they and you took on, what
// was decided the last times, all read from the summaries on this device. Nothing is stored, no
// model is asked. The desktop's rules (desktop/src-tauri/src/promises.rs).

import Foundation

public struct Promised: Equatable, Sendable, Identifiable {
    public let id: String
    public let item: ActionItem
    public let meeting: String
}

public struct Earlier: Equatable, Sendable, Identifiable {
    /// The meeting's
    public let id: String
    public let decisions: [String]
}

public struct BeforeYouMeet: Equatable, Sendable {
    /// Meetings where all of them were, newest first
    public var together: [String] = []
    /// The latest of those that decided something
    public var earlier: [Earlier] = []
    /// What they took on in any meeting, newest first
    public var theirs: [Promised] = []
    /// What you took on in meetings any of them were in
    public var yours: [Promised] = []

    static let lastMeetings = 3
    public init() {}

    /// - Parameter asked: the people about to be met
    /// - Parameter me: whoever this device belongs to, if they said
    /// - Parameter notes: every meeting, newest first
    public init(_ asked: [String], me: String?, people: [Person], notes: [Note]) {
        let same = samePeople(people)
        let me = me.flatMap { same[$0] }
        let asked = Set(asked.compactMap { same[$0] }).subtracting([me].compactMap(\.self))
        guard !asked.isEmpty else { return }
        let names = Dictionary(people.filter { same[$0.id] == $0.id }.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let all = Array(names.values)
        for note in notes {
            let there = Set(note.speakers.compactMap { $0.person.flatMap { same[$0] } })
            let summary = bodySections(note.body).summary ?? ""
            if asked.isSubset(of: there) {
                if together.count < Self.lastMeetings {
                    let settled = decisions(summary)
                    if !settled.isEmpty { earlier.append(Earlier(id: note.id, decisions: settled)) }
                }
                together.append(note.id)
            }
            for (n, item) in actionItems(summary).enumerated() {
                func took(_ id: String) -> Bool { names[id].map { owns(item.owner, $0, among: all) } ?? false }
                let promise = Promised(id: "\(note.id)-\(n)", item: item, meeting: note.id)
                // Something taken on together stands once, with theirs
                if asked.contains(where: took) { theirs.append(promise) }
                else if !there.isDisjoint(with: asked), let me, took(me) { yours.append(promise) }
            }
        }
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
