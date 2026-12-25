// Promises: everything anyone took on, in every meeting, under who took it on (the desktop's page,
// desktop/src/lib/promises.ts). A line of this device's notes is ticked in the notes; every other
// tick is kept on this device only, by the meeting, the words and who they are for, so a summary
// written again asks again.

import Foundation

public struct PromiseGroup: Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let mine: Bool
    /// Whose page it can open: one person the library has
    public let person: String?
    public var promises: [Promised]
}

public struct PromiseBook: Equatable, Sendable {
    /// Newest meeting first, in the order each has them
    public var all: [Promised] = []
    /// When each meeting was
    public var met: [String: Date] = [:]

    public init() {}

    /// - Parameter notes: every meeting, newest first
    public init(me: String?, people: [Person], notes: [Note], now: Date = Date()) {
        let names = NamesKnown(people)
        for note in notes {
            let found = everyPromise(in: note, me: me, names: names, now: now)
            guard !found.isEmpty else { continue }
            all += found
            met[note.id] = parseWhen(note.started ?? note.created)
        }
    }

    /// What a tick kept on this device is known by
    public static func key(_ p: Promised) -> String {
        (p.line.map { [p.meeting, "note", $0, String(p.nth)] }
            ?? [p.meeting, p.item.task.trimmingCharacters(in: .whitespaces).lowercased()] + p.owners.map { $0.id ?? $0.name.lowercased() }.sorted())
            .joined(separator: "\u{1f}")
    }

    /// Those shown, yours first, then whoever has most; late ones at the top of each. A meeting with
    /// no known day is always shown.
    public func groups(since: Date? = nil, names: [String: String] = [:], shown: (Promised) -> Bool) -> [PromiseGroup] {
        var out: [String: PromiseGroup] = [:]
        for p in all where shown(p) {
            if let since, let day = met[p.meeting], day < since { continue }
            let key = p.owners.map { $0.id ?? "\u{1f}" + $0.name.lowercased() }.sorted().joined(separator: "\u{1f}")
            let called = p.owners.map { $0.name == "You" ? "You" : $0.id.flatMap { names[$0] } ?? $0.name }
            let one = p.owners.count == 1 ? p.owners[0] : nil
            let mine = one?.name == "You"
            out[key, default: PromiseGroup(
                id: key, name: called.isEmpty ? "No one named" : called.formatted(.list(type: .and)), mine: mine, person: mine ? nil : one?.id, promises: []
            )].promises.append(p)
        }
        return out.values
            .map { g in var g = g; g.promises = lateFirst(g.promises); return g }
            .sorted { a, b in
                if a.mine != b.mine { return a.mine }
                // What nobody was named for, last
                if a.id.isEmpty != b.id.isEmpty { return b.id.isEmpty }
                return (-a.promises.count, a.name) < (-b.promises.count, b.name)
            }
    }
}
