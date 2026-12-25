// From who was heard when to who said each line ("Detect speakers", as on the desktop). The speech
// model writes the lines and a second model says which voice spoke from when to when; here the two
// are put together, and names already given stay with the voices they were given to.

import Foundation
import VaultKit

/// One voice speaking, from the speaker model
public struct VoiceTurn: Equatable, Sendable {
    public let voice: String
    public let start, end: Double
    public init(voice: String, start: Double, end: Double) { (self.voice, self.start, self.end) = (voice, start, end) }
}

/// A line this short can fall between two turns; it then goes with the line before it
private let shortLine = 2.0

/// The speaker of each line by line ID, numbered from 1 in the order they first speak. A line goes
/// to whoever speaks longest in it. A longer line in which no voice was heard has no speaker.
public func whoSaid(_ lines: [Segment], turns: [VoiceTurn]) -> [String: Int64] {
    let lines = lines.sorted { ($0.start, $0.id) < ($1.start, $1.id) }
    let turns = turns.filter { $0.end > $0.start }.sorted { $0.start < $1.start }
    // How far any turn up to here reaches, so the search can start at the first that may matter
    var reach: [Double] = []
    for turn in turns { reach.append(max(reach.last ?? 0, turn.end)) }
    var voices: [String?] = lines.map { line in
        var spoke: [(voice: String, seconds: Double)] = []
        var i = reach.firstIndexSorted { $0 > line.start }
        while i < turns.count, turns[i].start < line.end {
            let shared = min(line.end, turns[i].end) - max(line.start, turns[i].start)
            if shared > 0 {
                if let k = spoke.firstIndex(where: { $0.voice == turns[i].voice }) { spoke[k].seconds += shared } else { spoke.append((turns[i].voice, shared)) }
            }
            i += 1
        }
        // On a tie, the first to speak
        return spoke.reduce(nil as (voice: String, seconds: Double)?) { best, one in best.map { $0.seconds >= one.seconds ? $0 : one } ?? one }?.voice
    }
    let heard = voices
    for i in voices.indices where voices[i] == nil && lines[i].end - lines[i].start < shortLine {
        voices[i] = heard[..<i].last { $0 != nil } ?? heard[i...].first { $0 != nil } ?? nil
    }
    var (numbers, said): ([String: Int64], [String: Int64]) = ([:], [:])
    for (line, voice) in zip(lines, voices) {
        guard let voice else { continue }
        if numbers[voice] == nil { numbers[voice] = Int64(numbers.count + 1) }
        said[line.id] = numbers[voice]
    }
    return said
}

private extension Array where Element == Double {
    /// The first index `holds` is true for, in a list where it stays true from there on
    func firstIndexSorted(_ holds: (Double) -> Bool) -> Int {
        var (low, high) = (0, count)
        while low < high {
            let middle = (low + high) / 2
            if holds(self[middle]) { high = middle } else { low = middle + 1 }
        }
        return low
    }
}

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
