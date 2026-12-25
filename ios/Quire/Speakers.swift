// "Detect speakers": who said each line, worked out from a meeting's saved audio on this device (as
// on the desktop). The speaker model is downloaded once, only when the person asks, and checked file
// by file like the speech model. Only the speakers and their names change: never a word.

import AVFoundation
@preconcurrency import CoreML
import FluidAudio
import Observation
import RecordingKit
import SwiftUI
import VaultKit

let detectOnSaveKey = "detectSpeakersOnSave"
let mostSpeakers = 8

/// Finds who speaks when: the audio, how many people if known, and how far it is from 0 to 1
typealias VoiceFinder = @Sendable (URL, Int?, @escaping @Sendable (Double) -> Void) async throws -> [VoiceTurn]

/// How much of the bar is for listening; comparing the voices comes after it
let listeningShare = 0.7

enum SpeakerProblem: Error { case unreadable, modelMissing }

/// A recording as the speaker model reads it: 16 kHz, one channel, kept in a file rather than in
/// memory, as an hour is 115 MB. The file has no name from the moment it is written, so nothing of
/// the recording is left behind however the app ends.
final class SpokenSound: AudioSampleSource, @unchecked Sendable {
    let sampleCount: Int
    private let data: Data
    private static let prefix = "speakers-"

    init(reading url: URL) throws {
        Self.clearLeftovers()
        let staging = FileManager.default.temporaryDirectory.appendingPathComponent(Self.prefix + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: staging) }
        var source = url
        // Past a damaged spot, as Transcribe again reads it
        if url.pathExtension == RecordingAudio.fileExtension, let scan = try? AdtsScan(url: url), scan.skipped > 0, !scan.runs.isEmpty {
            source = staging.appendingPathComponent("good.\(RecordingAudio.fileExtension)")
            try scan.writeGoodFrames(of: url, to: source)
        }
        guard let file = try? AVAudioFile(forReading: source),
              let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false),
              let converter = TapConverter(from: file.processingFormat, to: target) else { throw SpeakerProblem.unreadable }
        let plain = staging.appendingPathComponent("sound.pcm")
        FileManager.default.createFile(atPath: plain.path, contents: nil)
        let out = try FileHandle(forWritingTo: plain)
        let chunk = AVAudioFrameCount(file.processingFormat.sampleRate * 10)
        var count = 0
        while let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: chunk) {
            try Task.checkCancellation()
            guard (try? file.read(into: buffer, frameCount: chunk)) != nil, buffer.frameLength > 0 else { break }
            let samples = file.processingFormat == target
                ? Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
                : converter.convert(buffer)?.samples ?? []
            let small = samples.map { Int16(max(-1, min(1, $0)) * 32_767) }
            try small.withUnsafeBytes { try out.write(contentsOf: Data($0)) }
            count += small.count
        }
        try out.close()
        // Sound that stops being readable part way would leave the rest of the meeting without speakers
        guard count > 0, Double(count) / 16_000 > audioLength(url) - 2 else { throw SpeakerProblem.unreadable }
        // Mapped, then its name taken away: the sound can still be read, and goes with this object
        data = try Data(contentsOf: plain, options: .alwaysMapped)
        sampleCount = count
    }

    /// What there is: the model asks for whole windows, also where the sound ends inside one
    func copySamples(into destination: UnsafeMutablePointer<Float>, offset: Int, count: Int) throws {
        guard offset >= 0, offset < sampleCount, count > 0 else { return }
        let count = min(count, sampleCount - offset)
        data.withUnsafeBytes { raw in
            let samples = raw.bindMemory(to: Int16.self)
            for i in 0..<count { destination[i] = Float(samples[offset + i]) / 32_767 }
        }
    }

    /// The app was ended while one was being written
    static func clearLeftovers() {
        let folder = FileManager.default.temporaryDirectory
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where name.hasPrefix(prefix) {
            try? FileManager.default.removeItem(at: folder.appendingPathComponent(name))
        }
    }
}

/// The real model, from the checked files only. Loaded here and not by the package, which would
/// download a file it misses.
func findVoices(models folder: URL) -> VoiceFinder {
    { audio, people, progress in
        func model(_ name: String, _ units: MLComputeUnits) throws -> MLModel {
            let configuration = MLModelConfiguration()
            configuration.computeUnits = units
            return try MLModel(contentsOf: folder.appendingPathComponent("\(name).mlmodelc"), configuration: configuration)
        }
        // Not the graphics processor: iOS stops an app that uses it from the background
        let began = Date()
        let models = OfflineDiarizerModels(
            segmentationModel: try model("Segmentation", .cpuAndNeuralEngine), fbankModel: try model("FBank", .cpuOnly),
            embeddingModel: try model("Embedding", .cpuAndNeuralEngine), pldaRhoModel: try model("PldaRho", .cpuAndNeuralEngine),
            pldaPsi: try pldaScales(folder.appendingPathComponent("plda-parameters.json")), compilationDuration: Date().timeIntervalSince(began))
        var config = OfflineDiarizerConfig.default
        if let people { config.clustering.numSpeakers = people } else { config.clustering.maxSpeakers = mostSpeakers }
        // A "Yes" is well under the usual second, and would go to whoever spoke before it
        config.embedding.minSegmentDurationSeconds = 0.3
        // Someone heard only in short remarks is compared too, not given to the first speaker
        config.zeroVoteReembed.enabled = true
        // A quarter of the memory for the same result (the package's own measure)
        config.segmentation.batchSize = 8
        let manager = OfflineDiarizerManager(config: config)
        manager.initialize(models: models)
        let sound = try SpokenSound(reading: audio)
        let found: DiarizationResult
        do {
            // Only the first of its steps says how far it is
            found = try await manager.process(audioSource: sound, audioLoadingSeconds: 0) { done, total in
                progress(total > 0 ? Double(done) / Double(total) * listeningShare : 0)
            }
        } catch OfflineDiarizationError.noSpeechDetected { return [] }
        return found.segments.map { VoiceTurn(voice: $0.speakerId, start: Double($0.startTimeSeconds), end: Double($0.endTimeSeconds)) }
    }
}

/// The scales the model compares voices with, from its own file
func pldaScales(_ file: URL) throws -> [Double] {
    struct Parameters: Decodable {
        struct Tensor: Decodable { let data_base64: String? }
        let tensors: [String: Tensor]
    }
    let read = try JSONDecoder().decode(Parameters.self, from: Data(contentsOf: file))
    guard let text = read.tensors["psi"]?.data_base64, let data = Data(base64Encoded: text, options: .ignoreUnknownCharacters), data.count >= 4 else {
        throw SpeakerProblem.modelMissing
    }
    return data.withUnsafeBytes { raw in (0..<data.count / 4).map { Double(raw.loadUnaligned(fromByteOffset: $0 * 4, as: Float.self)) } }
}

/// "Found 2 speakers across 14 lines."
func foundText(_ segments: [Segment]) -> String {
    func count(_ n: Int, _ thing: String) -> String { n == 1 ? "one " + thing : String(n) + " " + thing + "s" }
    let voices: [Int64] = segments.compactMap { $0.speaker }
    let left: Int = segments.count - voices.count
    let found: String = "Found " + count(Set(voices).count, "speaker") + " across " + count(voices.count, "line") + "."
    if left == 0 { return found }
    return found + " Nobody could be heard in " + count(left, "line") + "."
}

/// The speaker model on this device, and the one detection that can run at a time
@MainActor
@Observable
final class SpeakerFinder {
    private(set) var model: ModelStore.State = .missing
    private(set) var running: String?
    private(set) var progress = 0.0
    /// How it ended, for each meeting
    private(set) var outcome: [String: String] = [:]
    let manifest = ModelManifest.speakers
    private var work: Task<[VoiceTurn], Error>?
    private var download: Task<Void, Never>?
    /// The meeting whose sheet is open
    var shown: String?
    /// Why it was stopped, when it was
    private var stopped: String?
    private let find: VoiceFinder?

    /// `find` stands in for the model in tests
    init(find: VoiceFinder? = nil) {
        self.find = find ?? Self.pretend
        if self.find != nil || FileManager.default.fileExists(atPath: marker.path) { model = .ready }
        _ = Self.cleared
    }

    /// Once for each time the app starts: a redraw may make another of these
    private static let cleared: Void = SpokenSound.clearLeftovers()

    #if DEBUG
    /// UI tests: two voices taking turns, without the model
    private static let pretend: VoiceFinder? = ProcessInfo.processInfo.environment["QUIRE_PRETEND_SPEAKERS"] == nil ? nil : pretendToFind

    @Sendable private nonisolated static func pretendToFind(_ audio: URL, people: Int?, progress: @escaping @Sendable (Double) -> Void) async throws -> [VoiceTurn] {
        for step in 1...4 {
            try await Task.sleep(for: .milliseconds(700))
            progress(Double(step) / 4)
        }
        return (0..<400).map { i in
            let start = Double(i) * 3
            return VoiceTurn(voice: people == 1 || i % 2 == 0 ? "A" : "B", start: start, end: start + 3)
        }
    }
    #else
    private static let pretend: VoiceFinder? = nil
    #endif

    private var folder: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("models/speakers/\(manifest.revision)")
    }
    private var marker: URL { folder.appendingPathComponent(".verified") }
    var sizeText: String { ByteCountFormatter.string(fromByteCount: manifest.totalBytes, countStyle: .file) }

    func fetch() {
        guard download == nil, model != .ready else { return }
        // Nothing is ever used that could not be checked
        guard manifest.files.allSatisfy({ $0.sha256.count == 64 }) else {
            model = .failed("The speaker model cannot be downloaded in this version yet.")
            return
        }
        if let free = ModelStore.freeSpace(), free < manifest.totalBytes + 50_000_000 {
            model = .failed(here("There is not enough space on this iPhone. Free up some and try again."))
            return
        }
        model = .downloading(0)
        let (manifest, folder, marker) = (manifest, folder, marker)
        download = Task {
            do {
                try await ModelStore.fetch(manifest: manifest, into: folder) { done in
                    Task { @MainActor in if case let .downloading(shown) = self.model, done > shown { self.model = .downloading(done) } }
                }
                try Data().write(to: marker)
                model = .ready
            } catch {
                model = Task.isCancelled ? .missing : .failed(ModelStore.problem(error))
            }
            download = nil
        }
    }

    func cancelDownload() { download?.cancel() }

    func stop(because reason: String = "Stopped. Nothing was changed.") {
        guard running != nil else { return }
        stopped = reason
        work?.cancel()
    }

    func forget(_ id: String) { outcome[id] = nil }

    private var recording: Bool { Recorder.current.map { [.recording, .paused, .finishing].contains($0.phase) } ?? false }

    /// Returns once it is over; `outcome` says how it ended.
    func detect(_ meeting: VaultMeeting, audio: SavedAudio, people: Int?, vault: VaultStore, housekeeper: Housekeeper) async {
        let id = meeting.id
        guard running == nil else { return }
        guard !recording else { return outcome[id] = "Stop the recording first." }
        guard model == .ready else { return outcome[id] = "Download the speaker model first." }
        guard let end = meeting.segments?.map(\.end).max() else { return outcome[id] = "This meeting has no transcript to work with." }
        // Audio that stops well before the transcript does is not all there
        guard audio.seconds > end - 2 else { return outcome[id] = "Part of this meeting's audio is no longer here, so speakers cannot be told apart." }
        (running, progress, stopped, outcome[id]) = (id, 0, nil, nil)
        KeepAwake.begin()
        var time = UIBackgroundTaskIdentifier.invalid
        func giveBack() {
            guard time != .invalid else { return }
            UIApplication.shared.endBackgroundTask(time)
            time = .invalid
        }
        time = UIApplication.shared.beginBackgroundTask(withName: "Detect speakers") { MainActor.assumeIsolated { giveBack() } }
        defer {
            (running, work) = (nil, nil)
            KeepAwake.end()
            giveBack()
        }
        let (find, url) = (find ?? findVoices(models: folder), audio.url)
        let task = Task.detached(priority: .userInitiated) {
            try await find(url, people) { done in
                Task { @MainActor in
                    if done > self.progress { self.progress = min(1, done) }
                }
            }
        }
        work = task
        // A live recording needs this device's whole attention
        let watch = Task {
            while !Task.isCancelled {
                if recording { stop(because: "Stopped, because a recording began. Nothing was changed.") }
                try? await Task.sleep(for: .milliseconds(500))
            }
        }
        defer {
            watch.cancel()
            if shown == id, let said = outcome[id] { AccessibilityNotification.Announcement(said).post() }
        }
        do {
            let turns = try await task.value
            if let stopped { return outcome[id] = stopped }
            guard !whoSaid(meeting.segments ?? [], turns: turns).isEmpty else { return outcome[id] = "No voices could be told apart in this audio. Nothing was changed." }
            let result = await housekeeper.setSpeakers(id, turns: turns, vault: vault)
            outcome[id] = result.problem ?? foundText(result.segments ?? meeting.segments ?? [])
        } catch {
            transcriptionLog.error("speakers not found (\(failureKind(error), privacy: .public))")
            outcome[id] = stopped ?? (FileManager.default.fileExists(atPath: url.path)
                ? "The speakers could not be told apart this time. Nothing was changed." : "This audio has been deleted.")
        }
    }

    /// After a recording, when that is turned on: only a meeting nobody was told apart in yet
    func afterRecording(_ id: String, vault: VaultStore, housekeeper: Housekeeper) async {
        guard UserDefaults.standard.bool(forKey: detectOnSaveKey), model == .ready, running == nil,
              let meeting = vault.meeting(id), !isThoughts(meeting.note), !hasSpeakers(meeting) else { return }
        guard let audio = await Task.detached(operation: { savedAudio(in: localVaultFolder()).first { $0.meetingID == id && !$0.isPart } }).value else { return }
        await detect(meeting, audio: audio, people: nil, vault: vault, housekeeper: housekeeper)
        // Said on the meeting only when the person asked for it there
        if shown != id { forget(id) }
    }
}

// ===== Screens =====

/// The model's state and what can be done about it, in Settings and in the sheet
struct SpeakerModelStatus: View {
    @Environment(SpeakerFinder.self) private var speakers
    @State private var asking = false
    @State private var askCellular = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            switch speakers.model {
            case .ready, .checking: Label("Downloaded and checked", systemImage: "checkmark").font(.footnote).foregroundStyle(Theme.sage)
            case let .downloading(done):
                ProgressView(value: done) { Text("Downloading, \(Int(done * 100))%. Keep Chatterleaf open.").font(.footnote) }.tint(Theme.accentStrong)
                Button("Cancel download") { speakers.cancelDownload() }.settingLink()
            case let .failed(message):
                Text(message).font(.footnote).foregroundStyle(Theme.warning)
                Button("Try again") { asking = true }.settingLink()
            case .missing: Button("Download (\(speakers.sizeText))") { asking = true }.settingLink()
            }
        }
        .alert("Download the speaker model?", isPresented: $asking) {
            Button("Cancel", role: .cancel) {}
            Button("Download") {
                Task { if await ModelStore.onExpensiveNetwork() { askCellular = true } else { speakers.fetch() } }
            }
        } message: { Text("\(speakers.sizeText) from Hugging Face, checked file by file before use. Nothing about your meetings is sent.") }
        .alert("You are on mobile data", isPresented: $askCellular) {
            Button("Wait for Wi-Fi", role: .cancel) {}
            Button("Download anyway") { speakers.fetch() }
        } message: { Text("Downloading the model may use your data plan.") }
    }
}

/// On a meeting whose audio is here
struct DetectSpeakersButton: View {
    @Environment(SpeakerFinder.self) private var speakers
    let meeting: VaultMeeting
    let audio: SavedAudio
    @State private var open = false

    var body: some View {
        Button(speakers.running == meeting.id ? "Detecting speakers, \(Int(speakers.progress * 100))%" : "Detect speakers", systemImage: "person.2.wave.2") { open = true }
            .sheet(isPresented: $open) { DetectSpeakers(meeting: meeting, audio: audio) }
    }
}

private struct DetectSpeakers: View {
    @Environment(SpeakerFinder.self) private var speakers
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.dismiss) private var dismiss
    let meeting: VaultMeeting
    let audio: SavedAudio
    @State private var people = 0

    private var current: VaultMeeting { vault.meeting(meeting.id) ?? meeting }
    private var running: Bool { speakers.running == meeting.id }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text(here("Works out who spoke each line by comparing the voices in the recording. It runs on this iPhone and nothing is uploaded.")).foregroundStyle(Theme.ink)
                    if speakers.model != .ready {
                        Text("First, a one-time download of the speaker model. After that it works without the internet.").font(.subheadline).foregroundStyle(Theme.inkMuted)
                        SpeakerModelStatus()
                    } else if running {
                        ProgressView(value: speakers.progress) { Text(here(speakers.progress < listeningShare ? "Listening to the voices. Keep Chatterleaf open." : "Working out who is who. Keep Chatterleaf open.")).font(.subheadline) }.tint(Theme.accentStrong)
                        Button("Stop") { speakers.stop() }.settingLink()
                    } else if let outcome = speakers.outcome[meeting.id] {
                        Text(outcome).foregroundStyle(Theme.ink).accessibilityIdentifier("speakers-outcome")
                        Button("Detect again") { speakers.forget(meeting.id) }.settingLink()
                    } else {
                        choices
                    }
                }
                .padding(20).frame(maxWidth: 640, alignment: .leading).frame(maxWidth: .infinity)
            }
            .background(Theme.paper)
            .navigationTitle("Detect speakers").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .tint(Theme.accentStrong)
        .onAppear { speakers.shown = meeting.id }
        .onDisappear {
            speakers.shown = nil
            if !running { speakers.forget(meeting.id) }
        }
    }

    @ViewBuilder private var choices: some View {
        HStack {
            Text("How many people spoke?").foregroundStyle(Theme.ink)
            Spacer()
            Picker("How many people spoke?", selection: $people) {
                Text("Not sure").tag(0)
                ForEach(1...mostSpeakers, id: \.self) { Text($0 == 1 ? "1 person" : "\($0) people").tag($0) }
            }
            .pickerStyle(.menu).tint(Theme.ink).settingBox()
        }
        Text("If you know the number, choose it: that is more accurate. Similar voices can be taken for one person, and a line where two people talk goes to whoever talks longest.")
            .font(.footnote).foregroundStyle(Theme.inkMuted)
        if hasSpeakers(current) {
            Text("This replaces the speakers this meeting has now. Names you gave stay with the voices that still match.").font(.footnote).foregroundStyle(Theme.inkMuted)
        }
        if speakers.running != nil { Text("Another meeting's speakers are being detected now. Try again when that is done.").font(.footnote).foregroundStyle(Theme.warning) }
        Button("Detect speakers") {
            Task { await speakers.detect(current, audio: audio, people: people == 0 ? nil : people, vault: vault, housekeeper: housekeeper) }
        }
        .buttonStyle(PaperButtonStyle(filled: true)).disabled(speakers.running != nil)
    }
}
