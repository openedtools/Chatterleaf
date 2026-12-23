// The short version on the phone's own player, over a file as the recorder writes it. The player
// only guesses the length of an .aac file: these show that it still lands where it is sent.

import AVFoundation
import RecordingKit
import Testing
@testable import Quire

/// Ten minutes: loud from 50 to 60 seconds of every hundred, silent else, which the format packs unevenly
private func uneven() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).aac")
    let file = try RecordingAudio.makeFile(at: url)
    for second in 0..<600 {
        let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 16_000)!
        buffer.frameLength = 16_000
        let loud = (50..<60).contains(second % 100)
        for i in 0..<16_000 { buffer.floatChannelData![0][i] = loud ? Float.random(in: -0.6...0.6) : 0 }
        try file.write(from: buffer)
    }
    return url
}

@MainActor private func wait(_ what: String, _ seconds: Double = 5, until done: () -> Bool) async throws {
    let end = Date().addingTimeInterval(seconds)
    while !done(), Date() < end { try await Task.sleep(for: .milliseconds(50)) }
    #expect(done(), "\(what)")
}

@Suite(.serialized) @MainActor struct ShortVersionPlayer {
    @Test func thePlayerLandsWhereItIsSent() async throws {
        let url = try uneven()
        defer { try? FileManager.default.removeItem(at: url) }
        let player = try AVAudioPlayer(contentsOf: url)
        player.isMeteringEnabled = true
        player.volume = 0.01
        for (place, loud) in [(152.0, true), (365, false), (552, true), (540, false)] {
            player.currentTime = place
            player.play()
            try await Task.sleep(for: .milliseconds(700))
            player.updateMeters()
            #expect((player.averagePower(forChannel: 0) > -60) == loud, "at \(place)")
            player.pause()
        }
    }

    @Test func onlyTheMomentsPlayThenItStopsAtTheFirst() async throws {
        let url = try uneven()
        defer { try? FileManager.default.removeItem(at: url) }
        let playback = AudioPlayback(url: url)
        #expect(abs(playback.duration - 600) < 1)
        playback.playShort([Moment(from: 100, to: 101, says: ["a"]), Moment(from: 300, to: 301, says: ["b"])])
        #expect(playback.playing && playback.short && playback.moment == 0)
        try await wait("goes on to the second") { playback.position >= 299.5 }
        #expect(playback.moment == 1)
        try await wait("stops after the last") { !playback.playing }
        #expect(abs(playback.position - 100) < 0.6, "ready to play again")
        #expect(playback.short)
        // A place the person chose is the whole meeting again
        playback.go(to: 200)
        #expect(!playback.short && playback.moment == nil && playback.position == 200)
        playback.stop()
    }

    @Test func aMomentAtTheVeryEndCanPlayAgain() async throws {
        let url = try uneven()
        defer { try? FileManager.default.removeItem(at: url) }
        let playback = AudioPlayback(url: url)
        playback.playShort([Moment(from: 599, to: playback.duration, says: ["end"])])
        try await wait("ends") { !playback.playing }
        #expect(abs(playback.position - 599) < 0.6)
        playback.toggle()
        try await Task.sleep(for: .milliseconds(400))
        #expect(playback.position >= 598.5)
        playback.stop()
    }

    @Test func lengthsInWords() {
        #expect(roughLength(43) == "45 sec")
        #expect(roughLength(58) == "1 min")
        #expect(roughLength(130) == "2 min")
    }
}
