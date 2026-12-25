import Foundation
import Testing
@testable import RecordingKit

/// A made-up voice: mostly in a direction of its own, with a little that every line differs by
private func say(_ voice: Int) -> MeasuredLine {
    MeasuredLine(seconds: 4, print: (0..<32).map { ($0 == voice * 3 ? 1.3 : 0.1) + Float.random(in: -0.06...0.06) })
}

@Test(arguments: 1...8) func theNumberOfPeopleIsFoundAndEveryLineGoesToTheRightOne(people: Int) {
    let voices = (0..<people * 9).map { ($0 * 5 + $0 / people) % people }
    let found = groupVoices(voices.map { say($0) }, people: nil)
    var numbers: [Int: Int64] = [:]
    for v in voices where numbers[v] == nil { numbers[v] = Int64(numbers.count + 1) }
    #expect(found == voices.map { numbers[$0]! }, "numbered in the order they first speak")
}

@Test func theNumberGivenIsKept() {
    let lines = [0, 1, 0, 1, 2, 0, 1, 2].map { say($0) }
    for people in 1...3 { #expect(Set(groupVoices(lines, people: people)).count == people) }
    #expect(Set(groupVoices(Array(lines.prefix(2)), people: 5)).count == 2, "never more than there are lines")
}

@Test func aLineTooShortToMeasureGoesWithTheOneBeforeElseTheOneAfter() {
    let short = MeasuredLine(seconds: 0.2, print: nil)
    #expect(groupVoices([short, say(0), short, say(1), short, say(0), say(1)], people: 2) == [1, 1, 1, 2, 2, 1, 2])
    #expect(groupVoices([short, short], people: nil).isEmpty, "nothing is known")
    #expect(groupVoices([], people: 2).isEmpty)
}

@Test func damagedVoiceprintsDoNoHarm() {
    let bad = [MeasuredLine(seconds: 3, print: [.nan]), MeasuredLine(seconds: 3, print: [Float](repeating: 0, count: 32)), MeasuredLine(seconds: .nan, print: [Float](repeating: .infinity, count: 32))]
    let found = groupVoices([say(0), say(1)] + bad + [say(0), say(1)], people: 2)
    #expect(found == [1, 2, 2, 2, 2, 1, 2])
}

@Test func manyLinesAreGroupedInAMoment() {
    let lines = (0..<1700).map { _ in say(Int.random(in: 0..<4)) }
    let began = Date()
    #expect(Set(groupVoices(lines, people: nil)).count == 4)
    print("VOICES 1700 lines \(Date().timeIntervalSince(began)) s")
}

/// A laugh, or two people at once, sounds like nobody else
@Test func aSoundHeardOnceOrTwiceIsNoPerson() {
    let lines = (0..<100).map { say($0 == 40 ? 5 : $0 == 70 ? 6 : $0 % 3) }
    #expect(Set(groupVoices(lines, people: nil)).count == 3)
}
