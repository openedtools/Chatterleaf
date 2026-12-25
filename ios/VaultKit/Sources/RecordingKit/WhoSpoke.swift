// The meeting's people after "Detect speakers" (who said which line is VoiceGroups.swift): names
// already given stay with the voices they were given to.

import Foundation
import VaultKit

/// The meeting's people after its lines got new speakers. A new speaker takes the name of an old one
/// when at least half of the time they speak was that old one's; a name goes to one speaker. Nobody
/// the person named is lost: those without a voice now, and those added by hand, stay as people who
/// were there.
public func speakersAfter(_ old: [Speaker], before: [Segment], after: [Segment]) -> [Speaker] {
    let was = Dictionary(before.map { ($0.id, $0.speaker) }, uniquingKeysWith: { a, _ in a })
    func named(_ s: Speaker) -> Bool { s.person != nil || s.name != "Speaker \(s.slot)" }
    let slots = Set(after.compactMap(\.speaker)).sorted()
    var matches: [(new: Int64, old: Speaker, seconds: Double)] = []
    for slot in slots {
        var (total, by) = (0.0, [Int64: Double]())
        for line in after where line.speaker == slot {
            let seconds = max(0, line.end - line.start)
            total += seconds
            if let before = was[line.id] ?? nil { by[before, default: 0] += seconds }
        }
        for speaker in old where named(speaker) {
            if let seconds = by[speaker.slot], seconds > 0, seconds * 2 >= total { matches.append((slot, speaker, seconds)) }
        }
    }
    var (names, taken): ([Int64: Speaker], Set<Int64>) = ([:], [])
    for match in matches.sorted(by: { ($1.seconds, $0.new) < ($0.seconds, $1.new) }) where names[match.new] == nil && !taken.contains(match.old.slot) {
        names[match.new] = match.old
        taken.insert(match.old.slot)
    }
    var out = slots.map { slot in names[slot].map { Speaker(slot: slot, name: $0.name, person: $0.person) } ?? Speaker(slot: slot, name: "Speaker \(slot)", person: nil) }
    var next = (slots.last ?? 0) + 1
    for speaker in old where named(speaker) && !taken.contains(speaker.slot) {
        // The same person may have been two voices before
        if let person = speaker.person, out.contains(where: { $0.person == person }) { continue }
        out.append(Speaker(slot: next, name: speaker.name, person: speaker.person))
        next += 1
    }
    return out
}
