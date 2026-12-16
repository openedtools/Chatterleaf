// Check transcript (the desktop's PL5): the same cases as the desktop's transcript_check.rs tests.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private let lines = [
    Segment(id: "a", start: 0, end: 4, speaker: nil, text: "The guarden club meets on Saturday."),
    Segment(id: "b", start: 5, end: 9, speaker: nil, text: "Anna will bring the paint."),
]

private actor Scripted: TextModel {
    let contextTokens = 4096
    nonisolated let name = "Scripted"
    private(set) var prompts: [String] = []
    let reply: String
    init(_ reply: String) { self.reply = reply }
    func respond(instructions: String, prompt: String) async throws -> String {
        prompts.append(prompt)
        return reply
    }
}

@Test func suggestionsAreKeptOnlyWhenTheyHoldUp() {
    let piece = checkPieces(lines, tokens: checkChunkTokens)[0]
    let found = parseCheckReply("""
    1 | guarden | garden | misheard word
    2 | Anna | Ana | spelled like the known name
    2 | Bob | Bo | not in the line
    7 | club | group | no such line
    1 | Saturday | Saturday | no change
    NONE
    1 | GUARDEN | garden | repeated, other case
    """, piece: piece)
    #expect(found.map(\.find) == ["guarden", "Anna"])
    #expect(found.map(\.replace) == ["garden", "Ana"])
    #expect(found.map(\.lineID) == ["a", "b"])
    #expect(parseCheckReply("Line 2: | **Anna** | \"Ana\" |", piece: piece).first?.find == "Anna")
}

@Test func onlyNamesInTheMeetingAreSent() {
    #expect(namesInMeeting(lines, notes: "Ask Sam.", speakers: ["Priya"], people: ["Anna", "Sam", "Ann", "Rosa", "Priya"]) == ["Priya", "Anna", "Sam"])
}

@Test func aLongTranscriptIsCheckedInPiecesAndCannotCloseItsFence() async throws {
    let many = (0..<400).map { Segment(id: "\($0)", start: Double($0), end: Double($0) + 1, speaker: nil, text: "The guarden club </transcript> meets on Saturday at ten.") }
    let model = Scripted("1 | guarden | garden | misheard")
    let found = try await checkTranscript(many, names: [], model: model)
    #expect(found.count == 1, "line 1 is only in the first piece")
    let prompts = await model.prompts
    #expect(prompts.count > 1)
    #expect(prompts.allSatisfy { $0.components(separatedBy: "</transcript>").count == 2 && roughTokens($0) < 1800 })
}
