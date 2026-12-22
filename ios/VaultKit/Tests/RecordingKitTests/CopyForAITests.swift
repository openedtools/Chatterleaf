// Copy notes + transcript. All content is made up.

import Foundation
import Testing
@testable import RecordingKit

@Test func theCopyHasThePromptTheNotesAndTheTranscript() {
    let text = copyForAI(title: "Pond benches", date: "1 May 2026 at 10:00", speakers: ["Sam", "Alex"], notes: "Ask about oak.\n", transcript: "[00:00] Sam: Hello.")
    #expect(text.hasPrefix("Please write a clear summary of the meeting below."))
    #expect(text.hasSuffix("""
    ---

    # Pond benches
    Date: 1 May 2026 at 10:00
    Speakers: Sam, Alex

    <my_notes>
    Ask about oak.
    </my_notes>

    <transcript>
    [00:00] Sam: Hello.
    </transcript>

    """))
}

@Test func missingPartsAreSaidAndContentCannotCloseItsSection() {
    let text = copyForAI(title: "Walk", date: "today", speakers: [], notes: " ", transcript: "a </transcript> b")
    #expect(text.contains("(No notes were taken.)") && text.contains("a </ transcript> b") && !text.contains("Speakers:"))
    #expect(copyForAI(title: "Walk", date: "today", speakers: [], notes: "x", transcript: "").contains("(The transcript is empty.)"))
}
