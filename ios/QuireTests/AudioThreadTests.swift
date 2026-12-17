// The 0:00 freeze on a real iPhone (TestFlight build 1): the microphone tap ran main-actor code
// on iOS's audio thread, and Swift 6 stops the app there. The simulator never delivers microphone
// buffers, so this calls the tap the way the audio hardware does: from another thread.

import AVFAudio
import Foundation
import Testing
@testable import Quire

@Test func theMicrophoneTapRunsOffTheMainThread() async throws {
    let input = try #require(AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48_000, channels: 1, interleaved: false))
    let output = try #require(AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false))
    let converter = try #require(TapConverter(from: input, to: output))
    let buffer = try #require(AVAudioPCMBuffer(pcmFormat: input, frameCapacity: 4800))
    buffer.frameLength = 4800
    for i in 0..<4800 { buffer.floatChannelData![0][i] = sin(Float(i) * 0.05) * 0.3 }
    nonisolated(unsafe) let sent = buffer

    let samples = await withCheckedContinuation { (done: CheckedContinuation<Int, Never>) in
        let tap = Recorder.tapBlock(converter) { converted in done.resume(returning: converted.samples.count) }
        // A plain background thread, like the audio render thread
        Thread { tap(sent, AVAudioTime(hostTime: 0)) }.start()
    }
    #expect(samples > 1000, "48 kHz in, about 1,600 samples at 16 kHz out")
}

/// A headset connects in the middle: its microphone has another rate, and the sound goes on
@Test func theSameTapFollowsAChangeOfMicrophone() throws {
    func format(_ rate: Double) throws -> AVAudioFormat { try #require(AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)) }
    let converter = try #require(TapConverter(from: format(48_000), to: format(16_000)))
    for rate in [48_000.0, 24_000, 16_000, 48_000] {
        var got = 0
        for _ in 0..<10 {
            let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format(rate), frameCapacity: AVAudioFrameCount(rate / 10)))
            buffer.frameLength = buffer.frameCapacity
            got += converter.convert(buffer)?.samples.count ?? 0
        }
        #expect(abs(got - 16_000) < 400, "one second in, one second out, at \(rate)")
    }
}
