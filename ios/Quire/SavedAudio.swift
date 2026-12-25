// Audio this device still holds, whether or not a meeting shows it, and transcribing it again
// (plan Phase AC). A recording iOS ended can leave audio that its transcript does not cover, or
// that no meeting points to. The audio and the meeting it came from are only read: the new
// transcript is a new meeting.

import AVFoundation
import Observation
import RecordingKit
import SwiftUI
import VaultKit

struct SavedAudio: Identifiable, Equatable, Sendable {
    var id: String { url.lastPathComponent }
    let url: URL
    let meetingID: String
    /// The new part of a continued meeting, left when iOS ended the app before it was joined
    let isPart: Bool
    let seconds: Double
    let bytes: Int
    let began: Date
}

/// A ULID's first ten characters are its time, in milliseconds
func ulidDate(_ id: String) -> Date? {
    guard isULID(id) else { return nil }
    let digits = Array("0123456789ABCDEFGHJKMNPQRSTVWXYZ")
    let millis = id.prefix(10).reduce(0) { $0 * 32 + (digits.firstIndex(of: $1) ?? 0) }
    return Date(timeIntervalSince1970: Double(millis) / 1000)
}

/// The real length of a recording: counted frame by frame, also past a damaged spot
func audioLength(_ url: URL) -> Double {
    if url.pathExtension == RecordingAudio.fileExtension { return (try? AdtsScan(url: url))?.seconds ?? 0 }
    guard let file = try? AVAudioFile(forReading: url), file.fileFormat.sampleRate > 0 else { return 0 }
    return Double(file.length) / file.fileFormat.sampleRate
}

/// Every recording in `folder`, newest first
func savedAudio(in folder: URL) -> [SavedAudio] {
    let keys: Set<URLResourceKey> = [.fileSizeKey, .creationDateKey, .isRegularFileKey]
    let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: Array(keys))) ?? []
    return files.compactMap { url -> SavedAudio? in
        guard [RecordingAudio.fileExtension, "m4a"].contains(url.pathExtension) else { return nil }
        let name = url.deletingPathExtension().lastPathComponent
        // "<ID>.part", or "<ID>.part-2" for one set aside when the meeting was continued again
        let isPart = name.dropFirst(26).hasPrefix(".part")
        let id = isPart ? String(name.prefix(26)) : name
        guard isULID(id), let values = try? url.resourceValues(forKeys: keys), values.isRegularFile == true else { return nil }
        let began = isPart ? values.creationDate : ulidDate(id)
        return SavedAudio(url: url, meetingID: id, isPart: isPart, seconds: audioLength(url), bytes: values.fileSize ?? 0, began: began ?? Date())
    }
    .sorted { $0.began > $1.began }
}

enum SavedAudioError: Error {
    case unreadable, noWords, modelRefuses
}

struct TranscribedAgain: Sendable {
    let id: String
    /// Seconds the speech model refused twice, or that could not be read
    let missed: Double
}

/// Reads `audio` a few seconds at a time, so an hour needs no more memory than a minute, and
/// writes its lines into a new meeting as they come.
func transcribeSaved(
    _ audio: SavedAudio, title: String, folderID: String?, local: URL, folders: PendingFolders = PendingFolders(), deviceID: String,
    transcribe: @Sendable ([Float]) async throws -> String, progress: @Sendable (Double) -> Void
) async throws -> TranscribedAgain {
    // Written apart and moved in whole: if iOS ends the app, no half transcript is taken for a full one
    let staging = FileManager.default.temporaryDirectory.appendingPathComponent("again-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: staging) }
    var source = audio.url
    if source.pathExtension == RecordingAudio.fileExtension, let scan = try? AdtsScan(url: source), scan.skipped > 0, !scan.runs.isEmpty {
        source = staging.appendingPathComponent("good.\(RecordingAudio.fileExtension)")
        try scan.writeGoodFrames(of: audio.url, to: source)
    }
    guard let file = try? AVAudioFile(forReading: source),
          let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false),
          let converter = TapConverter(from: file.processingFormat, to: target) else { throw SavedAudioError.unreadable }
    var session = RecordingSession(folder: staging, title: title, started: audio.began, deviceID: deviceID, transcriptOnly: true)
    InProgress.add(session.id)
    defer { InProgress.remove(session.id) }
    var segmenter = PauseSegmenter()
    var (missed, refusedInARow, samplesRead) = (0.0, 0, 0)

    func write(_ pieces: [AudioPiece]) async throws {
        for piece in pieces {
            try Task.checkCancellation()
            var text = try? await transcribe(piece.samples)
            if text == nil {
                try await Task.sleep(for: .milliseconds(300))
                text = try? await transcribe(piece.samples)
            }
            guard let text else {
                missed += piece.end - piece.start
                refusedInARow += 1
                // Not a hard word here and there: the model is not working now
                if refusedInARow >= 5 { throw SavedAudioError.modelRefuses }
                continue
            }
            refusedInARow = 0
            try session.add(text: text, start: piece.start, end: piece.end)
        }
    }

    let chunk = AVAudioFrameCount(file.processingFormat.sampleRate * 10)
    while let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: chunk) {
        guard (try? file.read(into: buffer, frameCount: chunk)) != nil, buffer.frameLength > 0 else { break }
        let samples = file.processingFormat == target
            ? Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
            : converter.convert(buffer)?.samples ?? []
        samplesRead += samples.count
        try await write(segmenter.push(samples))
        if audio.seconds > 0 { progress(min(1, Double(samplesRead) / 16_000 / audio.seconds)) }
    }
    if let rest = segmenter.flush() { try await write([rest]) }
    guard samplesRead > 0 else { throw SavedAudioError.unreadable }
    guard !session.segments.isEmpty else { throw SavedAudioError.noWords }
    let length = Double(samplesRead) / 16_000
    if audio.seconds - length > 2 { missed += audio.seconds - length }
    try session.finish(at: audio.began.addingTimeInterval(length), duration: length)
    folders.set(session.id, folderID)
    // The note goes last: it points at the transcript, which is then already there
    let written = try FileManager.default.contentsOfDirectory(atPath: staging.path).filter { $0.hasPrefix(session.id) }
    for name in written.sorted(by: { !$0.hasSuffix(".md") && $1.hasSuffix(".md") }) {
        try FileManager.default.moveItem(at: staging.appendingPathComponent(name), to: local.appendingPathComponent(name))
    }
    return TranscribedAgain(id: session.id, missed: missed)
}

/// One at a time, and seen from every screen: how far it is, and how it ended
@MainActor
@Observable
final class Retranscriber {
    private(set) var running: String?
    private(set) var progress = 0.0
    private(set) var outcome: [String: String] = [:]
    /// Why it waits, or nil while it works
    private(set) var waitingFor: String?
    private let transcriber: Transcriber

    init(transcriber: Transcriber) { self.transcriber = transcriber }

    /// A live recording and a cool phone come first; this can wait
    private func clearToGo() -> Bool {
        if let phase = Recorder.current?.phase, [.recording, .paused, .finishing].contains(phase) {
            waitingFor = "Waiting for the recording to finish."
        } else if heatAction(ProcessInfo.processInfo.thermalState) != .normal {
            waitingFor = here("Waiting for this iPhone to cool.")
        } else {
            waitingFor = nil
        }
        return waitingFor == nil
    }

    func start(_ audio: SavedAudio, meeting: VaultMeeting?, vault: VaultStore, housekeeper: Housekeeper, models: ModelStore, assistant: Assistant) {
        guard running == nil else { return }
        // The speech model is busy with the recording
        if let phase = Recorder.current?.phase, [.recording, .paused, .finishing].contains(phase) {
            outcome[audio.id] = "Stop the recording first."
            return
        }
        guard models.state == .ready else {
            outcome[audio.id] = "Download the speech model in Settings first."
            return
        }
        running = audio.id
        models.beginFile()
        progress = 0
        outcome[audio.id] = nil
        let title = meeting.map { "\($0.note.title) (transcribed again)" } ?? defaultRecordingTitle(audio.began)
        let folderID = meeting.flatMap { vault.home(of: $0) }
        let (transcriber, directory, local, device) = (transcriber, models.directory, localVaultFolder(), phoneDeviceID())
        UIApplication.shared.isIdleTimerDisabled = true
        var time = UIBackgroundTaskIdentifier.invalid
        func giveBack() {
            guard time != .invalid else { return }
            UIApplication.shared.endBackgroundTask(time)
            time = .invalid
        }
        // iOS ends an app that keeps its time too long; given back, the work waits until it is opened
        time = UIApplication.shared.beginBackgroundTask(withName: "Transcribe again") { MainActor.assumeIsolated { giveBack() } }
        Task {
            defer {
                running = nil
                models.endFile()
                waitingFor = nil
                UIApplication.shared.isIdleTimerDisabled = false
                giveBack()
            }
            do {
                try await transcriber.prepare(from: directory)
                let work = Task.detached {
                    try await transcribeSaved(audio, title: title, folderID: folderID, local: local, deviceID: device,
                                              transcribe: { samples in
                                                  while !(await self.clearToGo()) { try await Task.sleep(for: .seconds(1)) }
                                                  return try await transcriber.transcribe(samples)
                                              },
                                              progress: { p in Task { @MainActor in self.progress = p } })
                }
                let done = try await work.value
                await housekeeper.run(vault: vault)
                outcome[audio.id] = "Done. It is a new meeting: \(title)." + (done.missed >= 1 ? " \(clock(done.missed)) of it could not be transcribed." : "")
                if meeting == nil { await assistant.nameAfterRecording(done.id, vault: vault, housekeeper: housekeeper) }
                if autoSummaryOn(), !hasOwnSummary(done.id, vault: vault) { assistant.summarize(done.id, vault: vault, housekeeper: housekeeper) }
            } catch SavedAudioError.noWords {
                outcome[audio.id] = "No words were found in this audio. It is still here."
            } catch {
                outcome[audio.id] = FileManager.default.fileExists(atPath: audio.url.path)
                    ? "This audio could not be transcribed. It is still here, so you can try again or share it."
                    : "This audio has been deleted."
            }
        }
    }
}

/// Transcribe again, with its progress and how it ended
struct TranscribeAgainButton: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(ModelStore.self) private var models
    @Environment(Assistant.self) private var assistant
    @Environment(Retranscriber.self) private var again
    let audio: SavedAudio
    let meeting: VaultMeeting?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if again.running == audio.id {
                ProgressView(value: again.progress) { Text(again.waitingFor ?? "Transcribing again. Keep Chatterleaf open.").font(.footnote).foregroundStyle(Theme.inkMuted) }
                    .tint(Theme.accent)
            } else {
                Button("Transcribe again", systemImage: "text.badge.plus") {
                    again.start(audio, meeting: meeting, vault: vault, housekeeper: housekeeper, models: models, assistant: assistant)
                }
                .disabled(again.running != nil)
            }
            if let outcome = again.outcome[audio.id] { Text(outcome).font(.footnote).foregroundStyle(Theme.inkMuted) }
        }
    }
}

/// Settings, Audio on this iPhone: every audio file here, also one no meeting shows
struct SavedAudioView: View {
    @Environment(VaultStore.self) private var vault
    @State private var files: [SavedAudio]?

    var body: some View {
        Form {
            if let files {
                if files.isEmpty { Text(here("There is no audio on this iPhone.")).foregroundStyle(Theme.inkMuted) }
                ForEach(files) { file in
                    let meeting = vault.meeting(file.meetingID)
                    Section {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(meeting?.note.title ?? "Not in any meeting").foregroundStyle(Theme.ink)
                            Text("\(file.began.formatted(date: .abbreviated, time: .shortened)), \(clock(file.seconds)), \(Int64(file.bytes).formatted(.byteCount(style: .file)))")
                                .font(.footnote).foregroundStyle(Theme.inkMuted)
                            if file.isPart { Text("A continued part that was not joined to its meeting.").font(.footnote).foregroundStyle(Theme.inkMuted) }
                        }
                        .accessibilityElement(children: .combine)
                        TranscribeAgainButton(audio: file, meeting: meeting).buttonStyle(.borderless)
                        ShareLink(item: file.url) { Label("Share the audio", systemImage: "square.and.arrow.up") }
                    }
                }
            } else {
                ProgressView()
            }
            MoreAbout("Transcribe again makes a new meeting from the audio. The audio and the meeting it came from stay as they are. Audio with a deletion date still goes on that date, unless you open its meeting and tap Keep this one.")
        }
        .navigationTitle(here("Audio on this iPhone"))
        .navigationBarTitleDisplayMode(.inline)
        .task { files = await Task.detached { savedAudio(in: localVaultFolder()) }.value }
    }
}

/// For the recording report: what is saved here, by kind, time and size. Never names or words.
func storageReport(local: URL, meetings: [VaultMeeting]) -> String {
    let day = Date.FormatStyle(date: .numeric, time: .standard)
    var out = ["# What is saved here (the codes are times, not names)"]
    for audio in savedAudio(in: local) {
        let written = (try? audio.url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
        out.append("\(audio.meetingID.prefix(10)) \(audio.isPart ? "part" : "audio") length=\(clock(audio.seconds)) \(audio.bytes)B began=\(audio.began.formatted(day)) last-written=\(written?.formatted(day) ?? "?") meeting=\(meetings.contains { $0.id == audio.meetingID } ? "yes" : "no")")
    }
    let names = ((try? FileManager.default.contentsOfDirectory(atPath: local.path)) ?? []).filter { isULID(String($0.prefix(26))) }
    out.append("files waiting here: notes=\(names.filter { $0.hasSuffix(".md") }.count) transcripts=\(names.filter { $0.hasSuffix(".jsonl") || $0.hasSuffix(".json") }.count)")
    for meeting in meetings.sorted(by: { $0.id > $1.id }).prefix(12) {
        let note = meeting.note
        out.append("\(note.id.prefix(10)) meeting source=\(note.source) mode=\(note.mode) began=\(ulidDate(note.id)?.formatted(day) ?? "?") length=\(note.durationS.map { clock(Double($0)) } ?? "none") "
            + "lines=\(meeting.segments.map { String($0.count) } ?? "unread") last-line=\(clock(meeting.segments?.last?.end ?? 0)) rev=\(note.rev) audio=\(note.audio.state)/\(note.audio.retention)")
    }
    return out.joined(separator: "\n") + "\n"
}
