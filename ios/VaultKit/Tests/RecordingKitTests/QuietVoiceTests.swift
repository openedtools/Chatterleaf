// A voice across the room: quiet, but still far above the room itself (the owner's iPad heard
// almost nothing until Voice Isolation was on, 2026-12-23).

import Foundation
import Testing
@testable import RecordingKit

private let rate = PauseSegmenter.sampleRate

/// `seconds` of a room at `noise` (its loudness), with someone saying words at `voice` between breaths
private func room(_ seconds: Double, noise: Float, voice: Float) -> [Float] {
    var random = SystemRandomNumberGenerator()
    return (0..<Int(seconds * Double(rate))).map { i in
        let t = Double(i) / Double(rate)
        let hiss = Float.random(in: -1...1, using: &random) * noise * 1.73
        // Two seconds of words, then 0.8 s of breath
        let speaking = t > 3 && (t - 3).truncatingRemainder(dividingBy: 2.8) < 2
        return hiss + (speaking ? Float(sin(t * 1200)) * voice * 1.41 * Float(0.6 + 0.4 * abs(sin(t * 9))) : 0)
    }
}

private func heard(_ samples: [Float]) -> Double {
    var segmenter = PauseSegmenter()
    var pieces: [AudioPiece] = []
    // In tenths of a second, as the microphone sends it
    for at in stride(from: 0, to: samples.count, by: rate / 10) { pieces += segmenter.push(Array(samples[at..<min(at + rate / 10, samples.count)])) }
    if let rest = segmenter.flush() { pieces.append(rest) }
    return pieces.reduce(0) { $0 + $1.end - $1.start }
}

@Test(arguments: [Float(0.003), 0.002, 0.0015]) func aQuietVoiceInAQuietRoomIsHeard(voice: Float) {
    #expect(heard(room(60, noise: 0.0003, voice: voice)) > 45)
}

@Test func aVoiceOnlyJustOverAFanIsHeard() {
    #expect(heard(room(60, noise: 0.01, voice: 0.02)) > 45)
}

@Test(arguments: [Float(0), 0.0002, 0.001]) func aRoomWithNobodySpeakingHoldsNoWords(noise: Float) {
    #expect(heard(room(60, noise: noise, voice: 0)) < 15)
}

/// A fan is taken for a voice until its loudness is learned; it used to be sent on for ever
@Test func aFanIsLearnedWithinHalfAMinute() {
    #expect(heard(room(180, noise: 0.01, voice: 0)) < 30)
}
