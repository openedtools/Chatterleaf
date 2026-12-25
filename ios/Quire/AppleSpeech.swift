// Apple's own speech model, the second one that runs on this device (the owner's request,
// 2026-12-23: a choice, and always to see which is in use). iOS keeps the model itself, so there is
// little or nothing to download, and the sound stays on the device.

import AVFoundation
import Foundation
import RecordingKit
import Speech

let speechModelKey = "speechModel"
let appleSpeechLanguageKey = "appleSpeechLanguage"
let appleReadyKey = "appleSpeechReady"

/// The speech models that run on this device
enum LocalSpeech: String, CaseIterable, Identifiable {
    case parakeet, apple
    var id: String { rawValue }
    var name: String { self == .parakeet ? "Parakeet v3" : "Apple" }
    static var chosen: LocalSpeech { UserDefaults.standard.string(forKey: speechModelKey).flatMap(LocalSpeech.init) ?? .parakeet }
}

/// What turns speech into text now, in a few words: "Parakeet v3, on this iPad"
@MainActor func speechInUse(_ models: ModelStore) -> String {
    activeSonioxKey() != nil ? speechOverInternet : speechHere((models.inUse?.speech ?? models.speech).name)
}

let speechOverInternet = "Soniox, over the internet"
func speechHere(_ name: String) -> String { here("\(name), on this iPhone") }

enum AppleSpeech {
    enum Readiness: Equatable { case unavailable, notInstalled, ready }

    /// Stands for "Apple's model in this language" where Parakeet has its folder
    static func place(_ language: String) -> URL { URL(string: "apple-speech://model/\(language)")! }
    static func language(of place: URL) -> String? { place.scheme == "apple-speech" ? place.lastPathComponent : nil }

    /// The language to listen for: the one chosen, or the device's
    static var chosenLanguage: String {
        UserDefaults.standard.string(forKey: appleSpeechLanguageKey) ?? Locale.current.identifier(.bcp47)
    }

    /// The newer model where this device has it, else the one dictation uses, set for voices across a room
    private enum Module {
        case speech(SpeechTranscriber), dictation(DictationTranscriber)
        var module: any SpeechModule {
            switch self {
            case let .speech(m): m
            case let .dictation(m): m
            }
        }

        func text() async throws -> String {
            var parts: [String] = []
            switch self {
            case let .speech(m): for try await r in m.results where r.isFinal { parts.append(String(r.text.characters)) }
            case let .dictation(m): for try await r in m.results where r.isFinal { parts.append(String(r.text.characters)) }
            }
            return parts.joined().trimmingCharacters(in: .whitespacesAndNewlines)
        }
    }

    private static func module(_ language: String) async -> Module? {
        let wanted = Locale(identifier: language)
        if SpeechTranscriber.isAvailable, let locale = await SpeechTranscriber.supportedLocale(equivalentTo: wanted) {
            return .speech(SpeechTranscriber(locale: locale, preset: .transcription))
        }
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: wanted) else { return nil }
        return .dictation(DictationTranscriber(locale: locale, contentHints: [.farField], transcriptionOptions: [.punctuation], reportingOptions: [], attributeOptions: []))
    }

    #if DEBUG
    /// UI tests: these languages are here, so the choice can be seen without Apple's model
    private static let pretended = ProcessInfo.processInfo.environment["QUIRE_PRETEND_LANGUAGES"]?.components(separatedBy: ",")
    #else
    private static let pretended: [String]? = nil
    #endif

    private static func name(_ id: String) -> String { Locale.current.localizedString(forIdentifier: id) ?? id }

    /// The languages whose model is on this device now, by name: what a recording going on can change to
    static func languagesHere() async -> [(id: String, name: String)] {
        let all = await languages()
        if pretended != nil { return all }
        let installed = SpeechTranscriber.isAvailable ? await SpeechTranscriber.installedLocales : await DictationTranscriber.installedLocales
        let ids = Set(installed.map { $0.identifier(.bcp47) })
        var here: [(id: String, name: String)] = []
        for one in all where ids.contains(one.id) {
            if await readiness(one.id) == .ready { here.append(one) }
        }
        return here
    }

    /// The languages it can listen for here, by name; none where this device has no such model
    static func languages() async -> [(id: String, name: String)] {
        if let pretended { return pretended.map { ($0, name($0)) } }
        let speech = SpeechTranscriber.isAvailable ? await SpeechTranscriber.supportedLocales : []
        let locales = speech.isEmpty ? await DictationTranscriber.supportedLocales : speech
        return locales.map { ($0.identifier(.bcp47), name($0.identifier)) }
            .sorted { $0.1.localizedStandardCompare($1.1) == .orderedAscending }
    }

    /// The one it knows that is closest to a language, by Apple's own rules (Traditional Chinese is
    /// not Simplified, and Brazil's Portuguese is not Portugal's)
    static func nearest(_ language: String) async -> String? {
        let wanted = Locale(identifier: language)
        let found = SpeechTranscriber.isAvailable ? await SpeechTranscriber.supportedLocale(equivalentTo: wanted) : await DictationTranscriber.supportedLocale(equivalentTo: wanted)
        return found?.identifier(.bcp47)
    }

    static func readiness(_ language: String) async -> Readiness {
        if let pretended { return pretended.contains(language) ? .ready : .unavailable }
        guard let module = await module(language) else { return .unavailable }
        return switch await AssetInventory.status(forModules: [module.module]) {
        case .installed: .ready
        case .unsupported: .unavailable
        default: .notInstalled
        }
    }

    /// Has iOS fetch the language's model, if it is not there
    static func install(_ language: String, progress: @escaping @Sendable (Double) -> Void) async throws {
        guard let module = await module(language) else { throw TextModelError.unavailable("Apple's speech model does not know this language here.") }
        // iOS holds a few languages for each app. When there is no room for another, the ones
        // neither asked for nor in use are given back
        let held = await AssetInventory.reservedLocales
        if held.count >= AssetInventory.maximumReservedLocales {
            let keep = [language, UserDefaults.standard.string(forKey: appleReadyKey)]
            for other in held where !keep.contains(other.identifier(.bcp47)) { await AssetInventory.release(reservedLocale: other) }
        }
        guard let request = try await AssetInventory.assetInstallationRequest(supporting: [module.module]) else { return }
        let watch = request.progress.observe(\.fractionCompleted) { now, _ in progress(now.fractionCompleted) }
        defer { watch.invalidate() }
        // net: iOS fetches its own speech model from Apple, only when the person asks for it
        try await request.downloadAndInstall()
    }

    static func open(_ language: String) async throws -> SpeechModel {
        guard await readiness(language) == .ready, let first = await module(language),
              let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [first.module]) else {
            throw NSError(domain: "AppleSpeech", code: 1)
        }
        return { samples in
            guard let module = await module(language), let buffer = buffer(samples, as: format) else { throw NSError(domain: "AppleSpeech", code: 2) }
            // Kept warm between lines, so each is quick
            let analyzer = SpeechAnalyzer(modules: [module.module], options: .init(priority: .userInitiated, modelRetention: .processLifetime))
            async let text = module.text()
            let (stream, input) = AsyncStream<AnalyzerInput>.makeStream()
            input.yield(AnalyzerInput(buffer: buffer))
            input.finish()
            do {
                if let end = try await analyzer.analyzeSequence(stream) { try await analyzer.finalizeAndFinish(through: end) } else { await analyzer.cancelAndFinishNow() }
            } catch {
                await analyzer.cancelAndFinishNow()
                throw error
            }
            return Heard(text: try await text)
        }
    }

    /// 16 kHz samples in the format the model asks for
    static func buffer(_ samples: [Float], as format: AVAudioFormat) -> AVAudioPCMBuffer? {
        guard let plain = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: Double(PauseSegmenter.sampleRate), channels: 1, interleaved: false),
              let whole = AVAudioPCMBuffer(pcmFormat: plain, frameCapacity: AVAudioFrameCount(max(samples.count, 1))) else { return nil }
        whole.frameLength = AVAudioFrameCount(samples.count)
        for (i, sample) in samples.enumerated() { whole.floatChannelData![0][i] = sample }
        guard format != plain else { return whole }
        guard let converter = AVAudioConverter(from: plain, to: format),
              let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(Double(samples.count) * format.sampleRate / plain.sampleRate) + 64) else { return nil }
        nonisolated(unsafe) var given = false
        nonisolated(unsafe) let source = whole
        var error: NSError?
        converter.convert(to: out, error: &error) { _, status in
            status.pointee = given ? .endOfStream : .haveData
            defer { given = true }
            return given ? nil : source
        }
        return error == nil ? out : nil
    }
}

/// A faint voice made louder for the speech model, never beyond clipping. The recording itself is
/// kept as it was heard.
func lifted(_ samples: [Float]) -> [Float] {
    let peak = samples.reduce(Float(0)) { max($0, abs($1)) }
    guard peak > 0.0005, peak < 0.3 else { return samples }
    let gain = min(0.3 / peak, 20)
    return samples.map { $0 * gain }
}
