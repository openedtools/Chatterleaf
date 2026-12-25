// The speech model chosen in Settings: Parakeet v3 on the Neural Engine through FluidAudio, loaded
// from the checked local files only (no download of its own), or Apple's (AppleSpeech.swift). One piece of audio at a time (plan PI7).

import AVFoundation
import CoreML
import FluidAudio
import Foundation
import os
import RecordingKit

/// Timings and failure kinds of the speech model, for finding out why a start was slow. Numbers
/// and error kinds only: never meeting text, names or keys.
let transcriptionLog = Logger(subsystem: "Quire", category: "transcription")

/// An error as a short, harmless label (its domain and code), safe to show and to log.
func failureKind(_ error: Error) -> String {
    let e = error as NSError
    return "\(e.domain) \(e.code)"
}

/// What a speech model heard, and how sure it was of it from 0 to 1 when it says
struct Heard: Sendable, ExpressibleByStringLiteral {
    var text: String
    var sure: Float?
    init(text: String, sure: Float? = nil) { (self.text, self.sure) = (text, sure) }
    init(stringLiteral text: String) { self.init(text: text) }
}

/// A loaded speech model: 16 kHz samples in, text out
typealias SpeechModel = @Sendable ([Float]) async throws -> Heard

/// What a speech model runs on
enum SpeechHardware: Sendable { case neuralEngine, processor }

/// The speech model, ready as soon as anything can transcribe (plan PAD15).
///
/// The first time after an install or an update, iOS prepares the model for the Neural Engine,
/// which takes 20 seconds or more; after that it loads in a tenth of a second. So a copy for the
/// processor is loaded first, which takes a few seconds the first time and a tenth of a second
/// after that, and transcribes until the Neural Engine takes over. One after the other, because
/// Core ML loads one model at a time: side by side, the quick one waited for the slow one. They
/// load away from this actor: a load on it would hold up everyone who only asks whether the model
/// is ready.
actor Transcriber {
    typealias Opener = @Sendable (URL, SpeechHardware) async throws -> SpeechModel

    private let open: Opener
    private let roomForTwo: @Sendable () -> Bool
    private var full: SpeechModel?
    private var quick: SpeechModel?
    /// Where the model in use came from, and the one being loaded
    private var place: URL?
    private var loading: URL?
    /// The one asked for last: only that one may take over from one that works
    private var wanted: URL?
    private var waiting: [CheckedContinuation<Void, Error>] = []
    private var began = Date()
    /// How long each took to be ready, for the recording report: numbers only
    private(set) var timings = "not ready"

    init(roomForTwo: @escaping @Sendable () -> Bool = Transcriber.memoryForTwo,
         open: @escaping Opener = Transcriber.openChosen) {
        self.roomForTwo = roomForTwo
        self.open = open
    }

    /// True once something can transcribe
    var isReady: Bool { full != nil || quick != nil }

    /// Returns once something can transcribe. Safe to call from several places at once: the work
    /// runs once and everyone waits for it; after a failure the next call tries again.
    func prepare(from directory: URL) async throws {
        wanted = directory
        if isReady, place == directory { return }
        // The one in use goes on transcribing until the new one is ready, so no words are lost
        if loading == nil { begin(directory) }
        try await withCheckedThrowingContinuation { waiting.append($0) }
    }

    private func begin(_ directory: URL) {
        began = Date()
        loading = directory
        let (open, two) = (open, roomForTwo())
        Task.detached(priority: .userInitiated) {
            if two, let model = try? await open(directory, .processor) { await self.arrived(model, on: .processor, from: directory) }
            do {
                let model: SpeechModel
                do {
                    model = try await open(directory, .neuralEngine)
                } catch {
                    transcriptionLog.error("model load failed once (\(failureKind(error), privacy: .public)); trying again")
                    model = try await open(directory, .neuralEngine)
                }
                // One second of silence, so the first real piece is not the one that pays for the
                // first run. A failure here still leaves the normal retry for real pieces.
                _ = try? await model([Float](repeating: 0, count: PauseSegmenter.sampleRate))
                await self.arrived(model, on: .neuralEngine, from: directory)
                await self.ended(nil, from: directory)
            } catch {
                await self.ended(error, from: directory)
            }
        }
    }

    private func arrived(_ model: @escaping SpeechModel, on hardware: SpeechHardware, from directory: URL) {
        // Another was asked for meanwhile, and something works until that one is here
        guard directory == wanted || !isReady else { return }
        if place != directory { (full, quick, place) = (nil, nil, directory) }
        let name = hardware == .neuralEngine ? "neural-engine" : "processor"
        let took = "\(name)=\(String(format: "%.1f", Date().timeIntervalSince(began)))s"
        timings = isReady ? "\(timings) \(took)" : took
        transcriptionLog.info("model ready: \(took, privacy: .public)")
        if hardware == .neuralEngine {
            full = model
            // Its memory is given back once a piece it is on is done
            quick = nil
        } else {
            quick = model
        }
        // Those who asked for another one meanwhile wait for that
        guard directory == wanted else { return }
        letGo()
    }

    private func letGo() {
        for w in waiting { w.resume() }
        waiting = []
    }

    /// Loading is over. With an error and nothing to transcribe with, those waiting are told.
    private func ended(_ error: Error?, from directory: URL) {
        loading = nil
        if let wanted, wanted != directory {
            if wanted != place { return begin(wanted) }
            return letGo()
        }
        guard let error else { return letGo() }
        transcriptionLog.error("model not loaded (\(failureKind(error), privacy: .public))")
        if isReady { timings += " neural-engine=failed" }
        for w in waiting { w.resume(throwing: error) }
        waiting = []
    }

    /// The text of one piece. Very short pieces are padded with silence to a full second.
    func transcribe(_ samples: [Float]) async throws -> String { try await hear(samples).text }

    func hear(_ samples: [Float]) async throws -> Heard {
        // Not an empty line: that would count as heard, and nobody would be told
        guard let model = full ?? quick else { throw NSError(domain: "Transcriber", code: 1) }
        var audio = lifted(samples)
        if audio.count < PauseSegmenter.sampleRate {
            audio += [Float](repeating: 0, count: PauseSegmenter.sampleRate - audio.count)
        }
        return try await model(audio)
    }

    static let openChosen: Opener = { directory, hardware in
        guard let language = AppleSpeech.language(of: directory) else { return try await openParakeet(directory, hardware) }
        // Apple's needs no quick copy: it is ready in a moment
        guard hardware == .neuralEngine else { throw NSError(domain: "AppleSpeech", code: 3) }
        return try await AppleSpeech.open(language)
    }

    static let openParakeet: Opener = { directory, hardware in
        let configuration = MLModelConfiguration()
        configuration.computeUnits = hardware == .neuralEngine ? .cpuAndNeuralEngine : .cpuOnly
        let models = try AsrModels.loadLocal(from: directory, version: .v3, configuration: configuration)
        let manager = AsrManager(config: .default, models: models)
        return { audio in
            var state = TdtDecoderState.make()
            let result = try await manager.transcribe(audio, decoderState: &state)
            return Heard(text: result.text, sure: result.text.isEmpty ? nil : result.confidence)
        }
    }

    /// Two copies for a few seconds need room; on a phone short of memory the wait is safer
    static let memoryForTwo: @Sendable () -> Bool = {
        #if os(iOS)
        os_proc_available_memory() > 600_000_000
        #else
        true
        #endif
    }
}

/// Reads any audio file iOS can decode as 16 kHz mono samples (for import, F-IOS-REC-4).
func readSamples(from url: URL) throws -> [Float] {
    let file = try AVAudioFile(forReading: url)
    let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: Double(PauseSegmenter.sampleRate), channels: 1, interleaved: false)!
    guard let converter = AVAudioConverter(from: file.processingFormat, to: target) else { throw URLError(.cannotDecodeContentData) }
    var out: [Float] = []
    let inputCapacity: AVAudioFrameCount = 16_384
    var finished = false
    while !finished {
        let output = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: 16_384)!
        var error: NSError?
        let status = converter.convert(to: output, error: &error) { _, inputStatus in
            let input = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: inputCapacity)!
            do {
                try file.read(into: input, frameCount: inputCapacity)
            } catch {
                inputStatus.pointee = .endOfStream
                return nil
            }
            if input.frameLength == 0 {
                inputStatus.pointee = .endOfStream
                return nil
            }
            inputStatus.pointee = .haveData
            return input
        }
        if let error { throw error }
        if let data = output.floatChannelData, output.frameLength > 0 {
            out += Array(UnsafeBufferPointer(start: data[0], count: Int(output.frameLength)))
        }
        finished = status == .endOfStream || status == .error || output.frameLength == 0
    }
    return out
}
