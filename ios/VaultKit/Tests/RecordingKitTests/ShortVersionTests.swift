import Foundation
import Testing
@testable import RecordingKit
@testable import VaultKit

private func line(_ n: Int, _ start: Double, _ speaker: Int64?, _ text: String, long: Double = 6) -> Segment {
    Segment(id: "l\(n)", start: start, end: start + long, speaker: speaker, text: text)
}

/// Twenty minutes, one line every 20 seconds
private let talk: [Segment] = {
    let said: [Int: (Int64, String)] = [
        6: (2, "I think two benches would be a good number, placed by the pond."), 9: (1, "Decision made then, we are buying two benches for the pond."),
        20: (1, "The tap by the gate is still leaking."), 21: (2, "I can call the plumber and get a quote for the tap."),
        40: (3, "I'll book the shed for the seed swap in March."), 41: (1, "Has anyone seen the heron?"),
    ]
    return (0..<60).map { i in line(i, Double(i * 20), said[i]?.0 ?? Int64(i % 3 + 1), said[i]?.1 ?? "Something else entirely, number \(i), nothing to note.") }
}()
private let names: [Int64: String] = [1: "Sam Lee", 2: "Priya Shah", 3: "Lou Marsh"]
private let summary = """
A short check-in.

## Decisions
- Buy two benches for the pond
- Paint the greenhouse blue

## Action Items

| Owner | Task |
| --- | --- |
| Priya Shah | Get a quote for the tap from the plumber |
| Lou Marsh | Book the shed for the seed swap |

## Main Points
- The heron came twice
"""

@Test func theShortVersionIsWhatTheSummaryIsAbout() {
    let moments = shortVersion(segments: talk, summary: summary, speakers: names, length: 1200)
    #expect(moments.map(\.from) == [179, 419, 799], "in the order they were said; the bench line said last is where it was settled")
    #expect(moments.map { $0.says.first ?? "" } == ["Buy two benches for the pond", "Priya Shah: Get a quote for the tap from the plumber", "Lou Marsh: Book the shed for the seed swap"])
    #expect(!moments.contains { $0.says.contains("Paint the greenhouse blue") }, "never guessed")
    #expect(moments.allSatisfy { $0.to - $0.from >= 8 && $0.to - $0.from <= 40 })
    #expect(isShort(moments, length: 1200))
}

@Test func aCitedTimeIsUsedAsItIs() {
    let moments = shortVersion(segments: talk, summary: "Notes\n\n- They spoke of the heron [13:40]\n- Too late [59:00]", length: 1200)
    #expect(moments.map(\.from) == [819])
    #expect(moments[0].says == ["They spoke of the heron"])
    #expect(citedTime("Fix it [1:02:03]").at == 3723)
    #expect(citedTime("Fix it (due 12:30 maybe)").at == nil)
}

@Test func nothingToFindIsNoShortVersion() {
    #expect(shortVersion(segments: talk, summary: nil, length: 1200).isEmpty)
    #expect(shortVersion(segments: [], summary: summary, length: 1200).isEmpty)
    #expect(shortVersion(segments: talk, summary: "## Decisions\n- None", length: 1200).isEmpty)
    // Another language in the transcript than in the summary: nothing is close
    #expect(shortVersion(segments: [line(0, 0, 1, "Wir kaufen zwei neue Bänke für den Teich.")], summary: summary, length: 60).isEmpty)
    #expect(!isShort([Moment(from: 0, to: 50, says: [])], length: 60), "it would save nothing")
}

@Test func momentsCloseTogetherAreOne() {
    let lines = [line(0, 10, 1, "Two benches for the pond, agreed."), line(1, 18, 2, "And I will order compost for the beds."), line(2, 300, 1, "Thanks.")]
    let moments = shortVersion(segments: lines, summary: "## Decisions\n- Two benches for the pond\n\n## Action Items\n- Sam: order compost for the beds", length: 400)
    #expect(moments.count == 1)
    #expect(moments.first?.says == ["Two benches for the pond", "Sam: order compost for the beds"])
}

@Test func onlyTheMomentsPlay() {
    let m = [Moment(from: 10, to: 20, says: []), Moment(from: 50, to: 60, says: [])]
    #expect(momentStep(m, at: 0) == .skip(0))
    #expect(momentStep(m, at: 9.7) == .playing(0), "landing a little early is no reason to go again")
    #expect(momentStep(m, at: 19.9) == .playing(0))
    #expect(momentStep(m, at: 20) == .skip(1))
    #expect(momentStep(m, at: 60) == .over)
    #expect(momentStep([], at: 0) == .over)
}

@Test func aLongMeetingIsSearchedQuickly() {
    let lines = (0..<4000).map { i in line(i, Double(i * 4), Int64(i % 4), "Line \(i) about benches, taps, plumbers and quotes for item \(i % 97) in the garden.", long: 3) }
    let many = "## Decisions\n" + (0..<20).map { "- Quote the plumber for item \($0) in the garden" }.joined(separator: "\n")
    let took = ContinuousClock().measure { _ = shortVersion(segments: lines, summary: many, length: 16_000) }
    #expect(took < .seconds(4))
}
