// What the app says about where data stays has to name the device it runs on (spec-ipad.md F-PAD-11).

import Testing
@testable import RecordingKit

@Test func onAnIPadTheTextSaysIPad() {
    #expect(worded("Recording and transcription happen on this iPhone.", for: "iPad") == "Recording and transcription happen on this iPad.")
    #expect(worded(heatFinishNote, for: "iPad") == "This iPad is too hot to finish the transcript now. It continues when the iPad cools; the audio is saved.")
}

@Test func onAnIPhoneNothingChanges() {
    #expect(worded(heatFinishNote, for: "iPhone") == heatFinishNote)
}
