// Recording from the microphone with a live transcript (spec F-IOS-REC-1, 2, 5): the audio goes
// to an AAC file unless transcript only is on, and to the pause detector, whose pieces are
// transcribed one by one and saved as they arrive. Keeps going with the screen locked (the
// background audio mode). Also imports a recording (F-IOS-REC-4).

@preconcurrency import AVFoundation
import Foundation
import Observation
import RecordingKit
import UIKit
import VaultKit

/// This phone's device ID in the vault (`dev-` plus 8 hex characters), made once.
func phoneDeviceID() -> String {
    #if DEBUG
    // UI tests fix it, to place a meeting this iPhone recorded in a test vault (debug builds only)
    if let id = ProcessInfo.processInfo.environment["QUIRE_DEVICE_ID"], id.wholeMatch(of: /dev-[0-9a-f]{8}/) != nil { return id }
    #endif
    let key = "vaultDeviceID"
    if let id = UserDefaults.standard.string(forKey: key) { return id }
    let id = String(format: "dev-%08x", UInt32.random(in: 0...UInt32.max))
    UserDefaults.standard.set(id, forKey: key)
    return id
}

/// Recordings made on this phone, in the vault format, in the app's own storage (plan PI10).
func localVaultFolder() -> URL {
    let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("OnThisPhone")
    let marker = base.appendingPathComponent("quire-format.json")
    if !FileManager.default.fileExists(atPath: marker.path) {
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        let m = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: timestampString(Date()), createdBy: phoneDeviceID())
        try? Data(renderMarker(m).utf8).write(to: marker, options: .atomic)
    }
    return base
}

/// Converts microphone buffers to 16 kHz mono on the audio thread (the tap's own thread).
final class TapConverter: @unchecked Sendable {
    /// Used only on the audio thread after it is made
    private var converter: AVAudioConverter
    let format: AVAudioFormat

    init?(from input: AVAudioFormat, to format: AVAudioFormat) {
        guard let converter = AVAudioConverter(from: input, to: format) else { return nil }
        self.converter = converter
        self.format = format
    }

    func convert(_ buffer: AVAudioPCMBuffer) -> Converted? {
        // A headset's microphone has another rate than the phone's
        if buffer.format != converter.inputFormat {
            guard let fresh = AVAudioConverter(from: buffer.format, to: format) else { return nil }
            converter = fresh
        }
        let ratio = format.sampleRate / buffer.format.sampleRate
        guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 64) else { return nil }
        // The converter calls back on this thread, before convert returns
        nonisolated(unsafe) var given = false
        nonisolated(unsafe) let buffer = buffer
        var error: NSError?
        converter.convert(to: out, error: &error) { _, status in
            if given {
                status.pointee = .noDataNow
                return nil
            }
            given = true
            status.pointee = .haveData
            return buffer
        }
        guard error == nil, let data = out.floatChannelData, out.frameLength > 0 else { return nil }
        return Converted(buffer: out, samples: Array(UnsafeBufferPointer(start: data[0], count: Int(out.frameLength))))
    }
}

extension Recorder {
    /// The microphone tap, built outside the main actor: iOS calls it on its own audio thread,
    /// and a closure written inside this main-actor class would be checked for the main thread
    /// at run time and stop the app at the first buffer (the 0:00 freeze on a real iPhone).
    nonisolated static func tapBlock(_ converter: TapConverter, deliver: @escaping @Sendable (Converted) -> Void) -> AVAudioNodeTapBlock {
        { buffer, _ in
            guard let converted = converter.convert(buffer) else { return }
            deliver(converted)
        }
    }
}

/// A converted buffer handed from the audio thread to the main actor once, never shared after.
struct Converted: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer
    let samples: [Float]
}

@MainActor
@Observable
final class Recorder {
    enum Phase: Equatable {
        case idle
        case recording
        case paused
        case finishing
        case done
        case failed(String)
    }

    private(set) var phase: Phase = .idle {
        didSet { if phase != oldValue { tellCard() } }
    }
    /// The recording going on, for the Lock Screen card's button
    private(set) static weak var current: Recorder?
    /// The microphone is in use, or will be again after a pause
    static var busy: Bool { current.map { $0.phase == .recording || $0.phase == .paused } ?? false }
    /// Told at every change and every half minute (RecordingCard); tests listen instead
    var showCard: (CardState) -> Void = { _ in }
    /// The recording ended by itself: the phone says so with a sound
    var sayItStopped: () -> Void = {}
    /// The last Resume was refused by iOS
    private var refused = false
    /// The microphone was taken or changed during a pause, so it is set up anew at Resume
    private var microphoneLost = false
    private var resumedAt = Date.distantPast
    /// The recording ended by itself, not by the person
    private var stoppedAlone = false
    private(set) var lines: [Segment] = []
    private(set) var level: Float = 0
    /// How much someone is speaking, 0 to 1, over the room's own noise: the recording screen's
    /// line waves only with this (plan PAD10)
    private(set) var voice: Float = 0
    private var gate = VoiceGate()
    private(set) var elapsed: Double = 0
    private(set) var meetingID: String?
    /// The phone's heat as it affects this recording (PI22)
    private(set) var heat: HeatAction = .normal
    /// Transcription waits because the phone is warm
    var heatHeld: Bool { heat != .normal }
    /// What the heat means for this recording, shown on its own line beside other notes
    private(set) var heatNote: String?
    /// The speech model is being prepared before the microphone starts (the first run after an
    /// update can take a few seconds); the recording screen says so instead of sitting silent
    private(set) var preparingModel = false
    /// Seconds of speech waiting to be transcribed, the piece being transcribed included (Ask
    /// waits while this is over 10 s)
    var backlogSeconds: Double { queue.reduce(workingSeconds) { $0 + $1.end - $1.start } }
    /// Minutes of speech still to transcribe, shown while finishing waits for the phone to cool
    var minutesLeft: Int { Int((backlogSeconds / 60).rounded(.up)) }
    private var workingSeconds: Double = 0
    /// The notes so far (typed, then bookmarks), for Ask during the recording
    var notesText: String? { session.flatMap { bodySections($0.note(sidecar: nil).body).notes } }
    /// What the person types while recording (spec-ipad.md F-PAD-10). Every save of the recording
    /// carries it; typing alone saves it within a second.
    var notes = "" {
        didSet {
            guard notes != oldValue else { return }
            session?.keepNotes(notes)
            notesSave?.cancel()
            notesSave = Task { [weak self] in
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled, let self, self.phase == .recording || self.phase == .paused else { return }
                do { try self.session?.save() } catch {
                    self.interruptionNote = here("Chatterleaf could not save your latest notes. Check that the iPhone has free space.")
                }
            }
        }
    }
    /// The notes a continued meeting came with. Only a change from these is the person's typing;
    /// a layout that shows no notes must never look like one that emptied them.
    private var notesBefore = ""
    var notesChanged: Bool { notes != notesBefore }
    private var notesSave: Task<Void, Never>?
    /// The meeting held back from housekeeping to be continued, until its recording has begun
    private var held: String?
    /// Once saved: the meeting as it was written, to show before the folder is read again
    private(set) var saved: VaultMeeting?
    private var starting = false
    /// Why the recording stopped on its own, or a problem saving or transcribing, said plainly
    private(set) var interruptionNote: String?

    /// The words being said now, as Soniox hears them, before their line is finished
    private(set) var hearing = ""
    /// That the sound is going to Soniox, or that it stopped and this device carries on
    private(set) var cloudNote: String?
    /// What turns this recording into text, by name
    private(set) var transcribedBy = ""
    private var onDevice = ""
    /// The language Apple's model listens for in this recording; nil where the model finds it itself
    private(set) var language: String?
    /// The last language that is known to work, to go back to
    private var workingLanguage: String?
    /// Changes of language going on: nothing is written down until they are done
    private var switching = 0
    private(set) var languageNote: String?
    private var soniox: SonioxStream?
    private let transcriber: Transcriber?
    private let transcribe: SpeechModel
    /// How sure the model was of a line, by the line's id, for the mark beside it; not kept
    private(set) var sure: [String: Float] = [:]
    private var session: RecordingSession?
    private var segmenter = PauseSegmenter()
    private var prepareFallback: () async -> Void = {}
    private var engine = AVAudioEngine()
    /// The microphone the recording began with, kept while it is there
    private var startedInput: String?
    private var changingMicrophone = false
    /// Pause, Resume and Stop move it on, so a microphone change under way leaves them alone
    private var micGeneration = 0
    /// Each tap has its number: sound still on its way from an old one does not count as the new one's
    private var tapNumber = 0
    private var lastSoundAt = Date()
    private var firstSoundAt: Date?
    private var file: AVAudioFile?
    /// Continue recording (2026-12-01): the new part's audio is written beside the meeting's and
    /// appended to it at Stop
    private var appendPart: (part: URL, to: URL)?
    /// A new audio file started with silence for a continued meeting whose audio was deleted
    private var startedSilence: URL?
    private var queue: [HeldPiece] = []
    private var tapInstalled = false
    private var thermalObserver: NSObjectProtocol?
    private var working = false
    private var firstPieceLogged = false
    private var startedAt = Date()
    private var pausedTotal: Double = 0
    private var pausedAt: Date?
    private var clockTask: Task<Void, Never>?
    private var observers: [NSObjectProtocol] = []
    private var backgroundTask: UIBackgroundTaskIdentifier = .invalid
    private var cancelled = false
    // The recording report and the microphone watchdog (Phase W, W8)
    private var diary: RecordingDiary?
    private var lastBufferAt = Date()
    private var lastTickAt = Date()
    private var lastBeatAt: Double = 0
    private var samplesReceived = 0
    private var buffersSinceBeat = 0
    private var audioWriteFailures = 0
    private let format16k = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false)!

    init(transcriber: Transcriber) {
        self.transcriber = transcriber
        showCard = { RecordingCard.shared.show($0) }
        sayItStopped = { RecordingCard.shared.alarm() }
        sayItPaused = { RecordingCard.shared.alarm(title: "Recording paused", body: "Tap play to go on") }
        if Recorder.pretends {
            let lines = PretendTranscript()
            transcribe = { _ in await lines.next() }
        } else {
            transcribe = { try await transcriber.hear($0) }
        }
    }

    #if DEBUG
    /// UI tests and the simulator: made-up speech instead of the microphone and the speech model,
    /// so the recording page can be seen working (spec-ipad.md). Never in a release build.
    nonisolated static let pretends = ProcessInfo.processInfo.environment["QUIRE_PRETEND_MIC"] != nil
    #else
    nonisolated static let pretends = false
    #endif

    /// A tone that stops and starts like speech, sent the way the microphone's sound arrives
    private func pretendToHear() {
        let format = format16k
        Task { [weak self] in
            var at = 0
            while let self, self.phase != .finishing, self.phase != .done, !self.cancelled {
                try? await Task.sleep(for: .milliseconds(100))
                guard self.phase == .recording, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 1600) else { continue }
                buffer.frameLength = 1600
                let speaking = at % 26 < 16
                let samples = (0..<1600).map { speaking ? Float(sin(Double($0) * 0.17)) * Float(0.12 + 0.08 * sin(Double(at))) : 0 }
                for (i, sample) in samples.enumerated() { buffer.floatChannelData![0][i] = sample }
                self.handle(Converted(buffer: buffer, samples: samples))
                at += 1
            }
        }
    }

    #if DEBUG
    /// Tests: stands in for starting the microphone again after a pause
    private var testMicrophone: (() throws -> Void)?
    /// Tests: the microphone starts and sends nothing
    var testSilent = false

    /// Tests: a recorder with a stand-in transcriber, already "recording" into `folder`, no microphone
    init(testTranscribe: @escaping @Sendable ([Float]) async throws -> String, folder: URL, microphone: (() throws -> Void)? = nil) {
        transcriber = nil
        testMicrophone = microphone
        transcribe = { Heard(text: try await testTranscribe($0)) }
        session = RecordingSession(folder: folder, title: "Test", started: Date(), deviceID: "dev-00000000", transcriptOnly: true)
        phase = .recording
    }

    /// Tests: a recording going on with Apple's model in a language, which `transcriber` stands in for
    init(testTranscriber: Transcriber, language: String, folder: URL) {
        transcriber = testTranscriber
        transcribe = { try await testTranscriber.hear($0) }
        session = RecordingSession(folder: folder, title: "Test", started: Date(), deviceID: "dev-00000000", transcriptOnly: true)
        (self.language, workingLanguage) = (language, language)
        phase = .recording
    }

    /// Tests: a recording whose sound goes to a stand-in for Soniox
    func testUse(_ stream: SonioxStream) { use(stream) }
    func testHear(_ samples: [Float]) {
        queue += segmenter.push(samples).map(held)
        if let soniox { soniox.hear(segmenter.openLine(from: soniox.sent)) }
        afterArrival()
    }

    /// Tests: the speech model still loading, and then not loading at all
    func testModelLoads() { preparingModel = true }
    func testModelFails() {
        preparingModel = false
        modelFailed(URLError(.cannotOpenFile))
    }
    func testIsCurrent() { Recorder.current = self }

    /// Tests: pieces of speech arriving, as from the microphone
    func testArrive(_ pieces: [AudioPiece]) {
        queue += pieces.map(held)
        afterArrival()
    }
    #endif

    /// Recorded time so far, without paused time (the same clock as the audio file and the lines)
    private var recordedSeconds: Double {
        let pausedNow = pausedAt.map { Date().timeIntervalSince($0) } ?? 0
        return max(0, Date().timeIntervalSince(startedAt) - pausedTotal - pausedNow)
    }

    /// Shows the notes of the meeting about to be continued, for the person to go on from.
    /// `unsaved`: words typed before that could not be saved; they count as typed now.
    func carryOver(_ text: String, unsaved: String? = nil) {
        notesBefore = text
        notes = unsaved ?? text
    }

    /// The screen closed before the recording got going: start stops at its next step and leaves nothing.
    func cancel() {
        cancelled = true
        // At once, not when the speech model is ready: it may be continued again before that
        if session == nil { release() }
    }

    /// Whether a recording's sound is still there once it has ended, to be transcribed later.
    /// A meeting being continued goes on as it began.
    nonisolated static func keepsSound(transcriptOnly: Bool, retention: Retention, resume: Note?) -> Bool {
        if let resume, resume.source != "typed" { return resume.mode == "audio" && resume.audio.retention != Retention.off.rawValue }
        return !transcriptOnly && retention != .off
    }

    private func release() {
        if let held { InProgress.remove(held) }
        held = nil
    }

    func start(title: String, transcriptOnly: Bool, modelDirectory: URL, retention: Retention, folderID: String?, kind: String? = nil, resume: VaultMeeting? = nil) async {
        guard phase == .idle, !starting else { return }
        starting = true
        held = resume?.id
        defer {
            starting = false
            if session == nil { release() }
        }
        var step = "microphone"
        do {
            let allowed = if Recorder.pretends { true } else { await AVAudioApplication.requestRecordPermission() }
            guard allowed else {
                phase = .failed("Chatterleaf needs the microphone to record. Turn on Microphone for Chatterleaf in Settings, then try again.")
                return
            }
            guard !cancelled else { return }
            // The model is prepared (loaded and warmed up once) before the microphone starts, so the
            // first lines are not held up by it. Usually it is ready already: the app prepares it
            // when it opens. If not, the screen says so while this waits for the same work.
            step = "speech model"
            onDevice = speechHere(AppleSpeech.language(of: modelDirectory) == nil ? LocalSpeech.parakeet.name : LocalSpeech.apple.name)
            transcribedBy = onDevice
            language = AppleSpeech.language(of: modelDirectory)
            workingLanguage = language
            // With Soniox, the recording starts at once; the model gets ready meanwhile, in case
            if let key = activeSonioxKey(), let transcriber, !Recorder.pretends {
                Task { try? await transcriber.prepare(from: modelDirectory) }
                prepareFallback = { try? await transcriber.prepare(from: modelDirectory) }
                use(SonioxStream(socket: SonioxConnection(key: key)))
            } else if let transcriber, !Recorder.pretends {
                // The first time after an update the model can take a few seconds to prepare. The
                // microphone no longer waits for it: speech is kept as it comes, and the first lines
                // are written once the model is ready (plan PAD10). A model that cannot be loaded
                // ends the recording as before, with a note. Where no sound would be left to
                // transcribe later, the microphone waits as it used to: a model that cannot be
                // loaded must not cost what was said meanwhile.
                if !(await transcriber.isReady), !Recorder.keepsSound(transcriptOnly: transcriptOnly, retention: retention, resume: resume?.note) {
                    preparingModel = true
                    defer { preparingModel = false }
                    try await transcriber.prepare(from: modelDirectory)
                } else if !(await transcriber.isReady) {
                    preparingModel = true
                    Task { [weak self] in
                        do {
                            try await transcriber.prepare(from: modelDirectory)
                            self?.preparingModel = false
                            self?.report("model-ready", await transcriber.timings)
                            self?.drain()
                        } catch {
                            self?.preparingModel = false
                            self?.modelFailed(error)
                        }
                    }
                }
                prepareFallback = { try? await transcriber.prepare(from: modelDirectory) }
            }
            step = "audio"
            guard !cancelled else { return }
            let audioSession = AVAudioSession.sharedInstance()
            if !Recorder.pretends {
                VoicePanel.close()
                // Headsets at full quality where they can (plan PAD12)
                try Microphone.configure(audioSession)
                // The microphone chosen last, or a headset for your thoughts; otherwise iOS chooses
                let inputs = audioSession.availableInputs ?? []
                let wanted = Microphone.preferred(among: inputs.map { ($0.uid, Microphone.isHeadset($0.portType)) },
                                                  thoughts: kind == thoughtsKind,
                                                  chosen: UserDefaults.standard.string(forKey: Microphone.chosenKey))
                try? audioSession.setPreferredInput(inputs.first { $0.uid == wanted })
                try audioSession.setActive(true)
            }

            startedAt = Date()
            let s: RecordingSession
            var audioSoFar: Double?
            startedSilence = nil
            if let resume, resume.note.source == "typed" {
                // A meeting typed first: this recording fills it (spec-ipad.md F-PAD-9)
                s = RecordingSession(recordingInto: resume.note, folder: localVaultFolder(), deviceID: phoneDeviceID(), transcriptOnly: transcriptOnly, retention: retention, now: startedAt)
                InProgress.add(s.id)
                if resume.folderID != nil || PendingFolders().get(s.id) == nil { PendingFolders().set(s.id, resume.folderID ?? folderID) }
            } else if let resume {
                // Continue recording: the meeting resumes in the app's own folder, keeps all it has,
                // and moves back over its vault copy when it ends (2026-12-01)
                let mainAudio = localVaultFolder().appendingPathComponent("\(resume.id).\(RecordingAudio.fileExtension)")
                // A part iOS cut off earlier, or audio that cannot be opened, is set aside: opening
                // its name for writing would empty it
                try Recorder.setAside(mainAudio.deletingPathExtension().appendingPathExtension("part.\(RecordingAudio.fileExtension)"))
                if resume.note.audio.state == "present", FileManager.default.fileExists(atPath: mainAudio.path), (try? AVAudioFile(forReading: mainAudio)) == nil {
                    try Recorder.setAside(mainAudio)
                }
                if resume.note.mode == "audio", FileManager.default.fileExists(atPath: mainAudio.path), let earlier = try? AVAudioFile(forReading: mainAudio) {
                    audioSoFar = Double(earlier.length) / earlier.fileFormat.sampleRate
                }
                s = RecordingSession(resuming: resume.note, segments: resume.segments ?? [], folder: localVaultFolder(), deviceID: phoneDeviceID(), now: startedAt, audioSeconds: audioSoFar)
                InProgress.add(s.id)
                // It goes back to the folder it is in
                if resume.folderID != nil || PendingFolders().get(s.id) == nil { PendingFolders().set(s.id, resume.folderID) }
            } else {
                s = RecordingSession(folder: localVaultFolder(), title: title, started: startedAt, deviceID: phoneDeviceID(), transcriptOnly: transcriptOnly, retention: retention, kind: kind)
                // Kept out of housekeeping until it ends, then moved into the chosen folder
                InProgress.add(s.id)
                PendingFolders().set(s.id, folderID)
            }
            session = s
            if notesChanged { session?.keepNotes(notes) }

            // A headset connecting just now can leave the microphone without a format for a moment
            for _ in 0..<10 where !Recorder.pretends && !Recorder.usable(engine.inputNode.outputFormat(forBus: 0)) {
                try? await Task.sleep(for: .milliseconds(100))
            }
            let inputFormat = Recorder.pretends ? format16k : engine.inputNode.outputFormat(forBus: 0)
            guard Recorder.usable(inputFormat), let tapConverter = TapConverter(from: inputFormat, to: format16k) else {
                throw URLError(.cannotDecodeRawData)
            }
            if let audioURL = s.audioURL {
                if resume != nil, audioSoFar != nil {
                    // The earlier audio is kept: this part is written beside it and appended at Stop
                    let part = audioURL.deletingPathExtension().appendingPathExtension("part.\(RecordingAudio.fileExtension)")
                    file = try RecordingAudio.makeFile(at: part)
                    appendPart = (part, audioURL)
                } else {
                    // AAC that stays playable up to the last second if the app is ended (PI9, PI23)
                    file = try RecordingAudio.makeFile(at: audioURL)
                    // Continuing a meeting whose audio was deleted: silence stands in for it
                    if resume != nil, let file {
                        startedSilence = audioURL
                        try RecordingAudio.writeSilence(s.partOffset, to: file)
                    }
                }
            }
            if Recorder.pretends {
                pretendToHear()
            } else {
                tapInstalled = true
                installTap(tapConverter)
                observe()
                try engine.start()
                startedInput = audioSession.currentRoute.inputs.first?.uid
            }
            try session?.save()
            // Notes refused earlier were carried over, so they are in the meeting's file from here on
            if let resume { UnsavedNotes().drop(resume.id) }
            meetingID = s.id
            Recorder.current = self
            phase = .recording
            CutShort.add(s.id)
            diary = RecordingDiary()
            lastBufferAt = Date()
            lastSoundAt = Date()
            lastTickAt = Date()
            report("start", "sample-rate=\(Int(inputFormat.sampleRate)) mode=\(s.mode) \(snapshot())")
            if cancelled {
                // Closed in the instant the microphone came on: save the empty start and stop
                await stop()
                return
            }
            await applyHeat(ProcessInfo.processInfo.thermalState)
            clockTask = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(250))
                    self?.tick()
                }
            }
        } catch {
            // Nothing was recorded: leave no empty meeting and no microphone in use
            if let id = session?.id { CutShort.remove(id) }
            if tapInstalled { engine.inputNode.removeTap(onBus: 0) }
            engine.stop()
            soniox?.finish()
            soniox = nil
            removeObservers()
            removeThermalObserver()
            file = nil
            if let s = session {
                if resume != nil {
                    // A meeting being continued is never touched: only the new part's own file goes.
                    // Silence written for deleted audio is just the new file, which never held anything
                    if let part = appendPart?.part { try? FileManager.default.removeItem(at: part) }
                    if let silence = startedSilence { try? FileManager.default.removeItem(at: silence) }
                    InProgress.remove(s.id)
                } else {
                    try? FileManager.default.removeItem(at: s.noteURL)
                    if let audio = s.audioURL { try? FileManager.default.removeItem(at: audio) }
                    PendingFolders().set(s.id, nil)
                    InProgress.remove(s.id)
                }
            }
            appendPart = nil
            session = nil
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            transcriptionLog.error("start failed at \(step, privacy: .public): \(failureKind(error), privacy: .public)")
            phase = .failed(Recorder.startFailureMessage(step: step, error: error))
        }
    }

    /// Renames audio that would be written over, to "<ID>.part-2.aac" and so on, where Settings,
    /// Audio on this iPhone still finds it
    nonisolated static func setAside(_ url: URL) throws {
        let fm = FileManager.default
        guard fm.fileExists(atPath: url.path) else { return }
        let id = url.lastPathComponent.prefix(26)
        var n = 2
        var free = url
        repeat {
            free = url.deletingLastPathComponent().appendingPathComponent("\(id).part-\(n).\(RecordingAudio.fileExtension)")
            n += 1
        } while fm.fileExists(atPath: free.path)
        try fm.moveItem(at: url, to: free)
    }

    /// Why a start failed, in plain words with the step and a short error label, so a failure can be
    /// told apart from the next one (it used to say only that the recording could not start).
    nonisolated static func startFailureMessage(step: String, error: Error) -> String {
        "The recording could not start. Close Chatterleaf and try again. If it keeps happening, report this: \(step), \(failureKind(error))."
    }

    /// The microphone sends sound all the time while recording, even in a silent room. Six seconds
    /// of nothing means it stopped without telling the app, and it is started again.
    nonisolated static func microphoneIsSilent(for seconds: Double) -> Bool { seconds >= 6 }

    nonisolated static let silentMicNote = "The recording stopped because the microphone stopped sending sound and could not be restarted. What was recorded is saved."

    /// What the empty transcript says while recording: that Chatterleaf is listening and why nothing is
    /// there yet, then that the first words were heard.
    nonisolated static func waitingForFirstLine(wordsWaiting: Bool) -> String {
        wordsWaiting ? "Writing down the first words\u{2026}" : "Listening. The first words take a few seconds to appear. After that, a new line comes each time someone pauses."
    }

    /// The line shown while speech waits for the model, or nil when nothing is behind. It stays
    /// quiet for the normal wait of one piece (a piece is cut at 14 s at the longest).
    nonisolated static func catchingUpNote(backlogSeconds: Double) -> String? {
        backlogSeconds >= 20 ? "Catching up: \(Int(backlogSeconds.rounded())) s of speech waiting to be transcribed." : nil
    }

    /// Whether the person can say which language is spoken: Apple's model listens for one at a time
    var choosesLanguage: Bool { language != nil && transcribedBy == onDevice }

    /// Another language from the next words on, for this recording only. The language before goes on
    /// until the new one is ready, and comes back when that one does not work. What was said before
    /// is written in the language it was said in, also when it is still waiting.
    func listen(for next: String) async {
        guard phase == .recording || phase == .paused, language != nil, next != language else { return }
        (language, languageNote) = (next, nil)
        guard let transcriber, !Recorder.pretends else { return }
        let place = AppleSpeech.place(next)
        switching += 1
        defer {
            switching -= 1
            drain()
        }
        // The piece being written down now is finished with its own language
        while working { try? await Task.sleep(for: .milliseconds(20)) }
        do {
            try await transcriber.prepare(from: place)
            if language == next {
                if let rest = segmenter.flush() { queue.append(held(rest)) }
                workingLanguage = next
            }
        } catch {
            // Another one was asked for meanwhile: that one is what counts
            guard language == next, let before = workingLanguage else { return }
            language = before
            languageNote = "That language could not be used, so the recording goes on in the one before."
            try? await transcriber.prepare(from: AppleSpeech.place(before))
        }
    }

    private func use(_ stream: SonioxStream) {
        soniox = stream
        cloudNote = "Sending audio to Soniox"
        transcribedBy = speechOverInternet
        stream.onWords = { [weak self] in self?.hearing = $0 }
        stream.onStop = { [weak self] in
            self?.cloudNote = "The connection to Soniox stopped. This iPhone transcribes the rest."
            self.map { $0.transcribedBy = $0.onDevice }
            self?.report("soniox-stopped")
        }
    }

    /// A finished piece, its sound sent to Soniox when that is on
    private func held(_ piece: AudioPiece) -> HeldPiece {
        var held = HeldPiece(piece)
        held.ticket = soniox?.close(piece)
        held.language = workingLanguage
        return held
    }

    private func report(_ kind: String, _ detail: String = "") {
        diary?.note(kind, detail, elapsed: recordedSeconds)
    }

    private var audioFileURL: URL? { appendPart?.part ?? session?.audioURL }

    private func currentInput() -> String {
        AVAudioSession.sharedInstance().currentRoute.inputs.first?.portType.rawValue ?? "none"
    }

    /// The phone's health and the recording's progress in one line of the report: no text, no names
    private func snapshot() -> String {
        let memory = RecordingDiary.memory()
        let audioSeconds = file.map { String(Int(Double($0.length) / 16_000)) + "s" } ?? "none"
        let bytes = audioFileURL.flatMap { try? $0.resourceValues(forKeys: [.fileSizeKey]).fileSize } ?? 0
        return "timeline=\(Int(Double(samplesReceived) / 16_000))s audio-file=\(audioSeconds) \(bytes)B write-failures=\(audioWriteFailures) buffers=\(buffersSinceBeat) "
            + "mem=\(memory.used)MB headroom=\(memory.headroom)MB heat=\(RecordingDiary.thermalName(ProcessInfo.processInfo.thermalState)) "
            + "low-power=\(ProcessInfo.processInfo.isLowPowerModeEnabled ? "yes" : "no") app=\(RecordingDiary.appState()) "
            + "engine=\(engine.isRunning ? "running" : "stopped") input=\(currentInput()) waiting=\(Int(backlogSeconds))s"
    }

    nonisolated static func usable(_ format: AVAudioFormat) -> Bool { format.sampleRate > 0 && format.channelCount > 0 }

    /// No format is named: one that has just changed would stop the app, and the converter follows
    /// whatever arrives
    private func installTap(_ converter: TapConverter) {
        tapNumber += 1
        let number = tapNumber
        engine.inputNode.installTap(onBus: 0, bufferSize: 4096, format: nil,
                                    block: Recorder.tapBlock(converter) { [weak self] converted in
                                        Task { @MainActor in self?.handle(converted, from: number) }
                                    })
        tapInstalled = true
    }

    /// The microphone went quiet or changed: a new engine and tap for whatever the microphone is now
    /// (the old engine can go on giving the old microphone's format). A short gap is left in the audio.
    private func restartMicrophone() -> Bool {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        tapInstalled = false
        do {
            let audio = AVAudioSession.sharedInstance()
            // Something played meanwhile may have left the session without a microphone
            if audio.category != .playAndRecord { try Microphone.configure(audio) }
            // A headset or car that connects nearby must not move the recording away from the people
            // in the room. When the first microphone is gone, iOS chooses
            // One the person picked in the microphone menu is theirs to keep (plan PAD12): the app
            // itself only ever prefers the first one
            if let picked = audio.preferredInput?.uid, picked != startedInput { startedInput = picked }
            try? audio.setPreferredInput(audio.availableInputs?.first { $0.uid == startedInput })
            try audio.setActive(true)
            engine = AVAudioEngine()
            let input = engine.inputNode
            let inputFormat = input.outputFormat(forBus: 0)
            // While a headset is still settling the two can differ, and a tap put in then stops the app
            guard Recorder.usable(inputFormat), input.inputFormat(forBus: 0).sampleRate == inputFormat.sampleRate,
                  let converter = TapConverter(from: inputFormat, to: format16k) else { return false }
            installTap(converter)
            tapInstalled = true
            engine.prepare()
            try engine.start()
            return true
        } catch {
            return false
        }
    }

    /// A call or another app taking the microphone pauses the recording until it ends; the
    /// microphone itself changing (a headset connected or removed) does not stop it.
    private func observe() {
        let center = NotificationCenter.default
        observers.append(center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt) == AVAudioSession.InterruptionType.began.rawValue
            let reason = (note.userInfo?[AVAudioSessionInterruptionReasonKey] as? UInt).map(String.init) ?? "none"
            let raw = note.userInfo?[AVAudioSessionInterruptionReasonKey] as? UInt
            let wasAsleep = (note.userInfo?[AVAudioSessionInterruptionWasSuspendedKey] as? Bool) == true
                || raw == AVAudioSession.InterruptionReason.appWasSuspended.rawValue
            let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            Task { @MainActor in
                self?.report(began ? "interruption-began" : "interruption-ended", "reason=\(reason)")
                // A headset that went away is no call
                if began, reason == String(AVAudioSession.InterruptionReason.routeDisconnected.rawValue) {
                    await self?.microphoneChanged()
                } else if began {
                    await self?.microphoneTaken("A call took the microphone.", wasAsleep: wasAsleep)
                } else {
                    await self?.callEnded(shouldResume: options.contains(.shouldResume))
                }
            }
        })
        // Things that do not stop the recording but may explain why it ended: the report keeps them
        let events: [(NSNotification.Name, String)] = [
            (AVAudioSession.mediaServicesWereLostNotification, "media-services-lost"),
            (AVAudioSession.mediaServicesWereResetNotification, "media-services-reset"),
            (UIApplication.didReceiveMemoryWarningNotification, "memory-warning"),
            (UIApplication.didEnterBackgroundNotification, "app-to-background"),
            (UIApplication.willEnterForegroundNotification, "app-to-front"),
            (UIApplication.protectedDataWillBecomeUnavailableNotification, "phone-locking"),
            (UIApplication.protectedDataDidBecomeAvailableNotification, "phone-unlocked"),
            (NSNotification.Name.NSProcessInfoPowerStateDidChange, "power-mode-changed"),
        ]
        observers.append(center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.cameToFront() }
        })
        for (name, kind) in events {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                Task { @MainActor in self?.report(kind, self?.snapshot() ?? "") }
            })
        }
        observers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
            let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt).map(String.init) ?? "none"
            Task { @MainActor in self?.report("route-change", "reason=\(reason) input=\(self?.currentInput() ?? "?")") }
        })
        // Heat is watched until the transcript is finished, not only while recording
        thermalObserver = center.addObserver(forName: ProcessInfo.thermalStateDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in await self?.applyHeat(ProcessInfo.processInfo.thermalState) }
        }
        observers.append(center.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in
                self?.report("engine-configuration-changed", "input=\(self?.currentInput() ?? "?")")
                // Late news of a change the new engine has already taken in
                if let self, !self.engine.isRunning { await self.microphoneChanged() }
            }
        })
    }

    /// The microphone went to a call or another app. While recording, the recording pauses and
    /// goes on once the call is over. While paused it takes nothing away: people pause to take a call.
    /// `wasAsleep`: news from while iOS had the app asleep, about an interruption already over.
    func microphoneTaken(_ note: String, wasAsleep: Bool = false) async {
        // The microphone may come back as another one (a call on a car's or headset's)
        if phase == .paused || phase == .recording { microphoneLost = true }
        guard !wasAsleep else { return }
        interruptions += 1
        interrupted = true
        guard phase == .recording else { return }
        pause()
        pausedByCall = true
        microphoneLost = true
        interruptionNote = Recorder.callPausedNote
        report("paused-for-call", snapshot())
    }

    nonisolated static let callPausedNote = "Paused for a call. It goes on by itself when the call ends; if it does not, tap Resume."
    /// Set while a pause is the call's and not the person's
    private var pausedByCall = false
    /// A call or another app has the microphone now
    private var interrupted = false
    /// Counts interruptions, so an older one's tries stop when a new one begins
    private var interruptions = 0
    /// The call is over, but iOS still keeps the microphone: the phone says so
    var sayItPaused: () -> Void = {}

    /// The call ended: the recording goes on if the pause was the call's. iOS can need a moment
    /// to give the microphone back. `shouldResume`: iOS says the microphone is free to take again;
    /// without it, taking it back would cut off the app that had it.
    func callEnded(shouldResume: Bool = true, waits: [Double] = [0, 0.5, 1, 2, 3]) async {
        interrupted = false
        guard pausedByCall, phase == .paused else { return }
        let mine = interruptions
        // Woken only to hear that the call ended: stay awake for the tries
        keepAwake("Resume after a call")
        defer { if phase == .paused, !working, queue.isEmpty { endBackgroundTask() } }
        var lastError: Error = URLError(.resourceUnavailable)
        if shouldResume {
            for wait in waits {
                if wait > 0 { try? await Task.sleep(for: .seconds(wait)) }
                guard pausedByCall, phase == .paused, interruptions == mine, !interrupted else { return }
                do {
                    try wakeMicrophone()
                    resumeAfterWake()
                    report("resumed-after-call", snapshot())
                    return
                } catch { lastError = error }
            }
        }
        guard pausedByCall, phase == .paused, interruptions == mine, !interrupted else { return }
        pausedByCall = false
        resumeRefused(lastError)
        sayItPaused()
    }

    /// The app is opened while a call's pause is still on: iOS may never have said that it ended
    private func cameToFront() {
        guard pausedByCall, phase == .paused else { return }
        Task { await callEnded() }
    }

    nonisolated static let changedMicNote = "The recording stopped because the microphone changed and could not be started again. What was recorded is saved."

    /// A headset or a car connected or went away, or the sound just stopped: the recording goes on,
    /// with the microphone it began with when that is still there. iOS can need a few seconds to
    /// settle. A start counts only once sound arrives; the time without sound counts as a pause, so
    /// the clock stays with the audio.
    func microphoneChanged(note: String = Recorder.changedMicNote, waits: [Double] = [0, 0.5, 1, 2, 3, 4], listen: Double = 2) async {
        if phase == .paused { microphoneLost = true }
        guard phase == .recording, !changingMicrophone else { return }
        changingMicrophone = true
        let mine = micGeneration
        // Without sound iOS may put the app to sleep
        keepAwake("Change the microphone")
        pausedAt = min(lastSoundAt, Date())
        // Words before the gap and after it are not one line
        if let rest = segmenter.flush() { queue.append(held(rest)) }
        drain()
        defer { changingMicrophone = false }
        for (attempt, wait) in waits.enumerated() {
            if wait > 0 { try? await Task.sleep(for: .seconds(wait)) }
            // Paused, resumed, stopped or taken by a call meanwhile: that has set things right itself
            guard micGeneration == mine, phase == .recording else { return }
            // Holding on to the first microphone may be what does not work
            if attempt >= 3 {
                startedInput = nil
                // Or the one asked for before would be read back as the person's choice
                try? AVAudioSession.sharedInstance().setPreferredInput(nil)
            }
            firstSoundAt = nil
            microphoneLost = true
            do {
                try wakeMicrophone()
            } catch {
                report("microphone-changed", "not yet: \(failureKind(error)) \(snapshot())")
                continue
            }
            let until = Date().addingTimeInterval(listen)
            while firstSoundAt == nil, Date() < until {
                try? await Task.sleep(for: .milliseconds(50))
                guard micGeneration == mine, phase == .recording else { return }
            }
            if let heard = firstSoundAt, microphoneRuns {
                if let pausedAt { pausedTotal += max(0, heard.timeIntervalSince(pausedAt)) }
                pausedAt = nil
                lastBufferAt = Date()
                endBackgroundTask()
                report("microphone-changed", "went on \(snapshot())")
                tellCard()
                return
            }
            report("microphone-changed", "started but no sound \(snapshot())")
        }
        await stop(note: note)
    }

    private var microphoneRuns: Bool {
        #if DEBUG
        if testMicrophone != nil { return true }
        #endif
        return engine.isRunning
    }

    private func removeObservers() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
    }

    private func removeThermalObserver() {
        if let thermalObserver { NotificationCenter.default.removeObserver(thermalObserver) }
        thermalObserver = nil
    }

    /// Reacts to the phone's heat (PI22). While recording: hold transcription at "serious", stop
    /// and save at "critical". While finishing: "serious" still finishes the last lines, "critical"
    /// waits until it cools. Takes the state as a value so tests can pass one.
    func applyHeat(_ state: ProcessInfo.ThermalState) async {
        let action = heatAction(state)
        report("heat", "now=\(RecordingDiary.thermalName(state)) action=\(action)")
        guard action != heat else { return }
        heat = action
        switch action {
        case .normal:
            heatNote = nil
            drain()
        case .hold:
            heatNote = phase == .finishing ? nil : heatHoldNote
            drain()
        case .stop:
            if phase == .recording || phase == .paused {
                await stop(note: heatStopNote)
            }
            heatNote = phase == .finishing ? heatFinishNote : nil
        }
    }

    private func tick() {
        let now = Date()
        let gap = now.timeIntervalSince(lastTickAt)
        lastTickAt = now
        soniox?.keepAlive()
        guard phase == .recording else { return }
        elapsed = recordedSeconds
        if gap > 3 {
            // This clock ticks every quarter second: a long gap means the app itself was not running
            report("app-was-frozen", "for \(Int(gap.rounded())) s \(snapshot())")
            lastBufferAt = now
        }
        if elapsed - lastBeatAt >= 30 {
            lastBeatAt = elapsed
            report("heartbeat", snapshot())
            tellCard()
            buffersSinceBeat = 0
        }
        if !changingMicrophone, Recorder.microphoneIsSilent(for: now.timeIntervalSince(lastBufferAt)) {
            report("microphone-silent", snapshot())
            Task { await microphoneChanged(note: Recorder.silentMicNote) }
        }
    }

    /// Keeps a converted buffer in the file (unless transcript only) and feeds the pieces. Buffers
    /// already on their way when pause is pressed still count.
    private func handle(_ converted: Converted, from number: Int? = nil) {
        guard phase == .recording || phase == .paused else { return }
        if number == nil || number == tapNumber {
            lastBufferAt = Date()
            lastSoundAt = lastBufferAt
            if firstSoundAt == nil { firstSoundAt = lastBufferAt }
        }
        buffersSinceBeat += 1
        do {
            try file?.write(from: converted.buffer)
        } catch {
            // Was silent: the audio file stopped growing with nothing said. Now counted, reported
            // once on screen, and kept in the report
            audioWriteFailures += 1
            if audioWriteFailures == 1 {
                report("audio-write-failed", "\(failureKind(error)) \(snapshot())")
                interruptionNote = interruptionNote ?? here("Chatterleaf could not save the audio from this point. The transcript continues. Check that the iPhone has free space.")
            }
        }
        let samples = converted.samples
        samplesReceived += samples.count
        var peak: Float = 0
        for s in samples { peak = max(peak, abs(s)) }
        level = level * 0.6 + peak * 0.4
        gate.hear(peak: peak)
        voice = phase == .recording ? gate.voice : 0
        queue += segmenter.push(samples).map(held)
        if let soniox { soniox.hear(segmenter.openLine(from: soniox.sent)) }
        afterArrival()
    }

    /// New pieces: transcribe them, unless the phone is warm; a hold that grows past half an hour
    /// stops the recording rather than keep growing in memory
    private func afterArrival() {
        if heat == .hold, phase == .recording || phase == .paused, backlogSeconds >= heatHoldLimitSeconds {
            Task { await stop(note: heatLongNote) }
            return
        }
        drain()
    }

    /// Whether pieces may be transcribed now: always when cool; while finishing also at "serious"
    private var mayTranscribe: Bool { !preparingModel && switching == 0 && ((queue.first?.ticket != nil && soniox?.stopped == false) || heat == .normal || (heat == .hold && phase == .finishing)) }

    /// The speech model could not be prepared after the microphone started: the recording ends,
    /// its audio kept, and says why, as a failed start did before (plan PAD10)
    private func modelFailed(_ error: Error) {
        report("model-failed", "speech model \(failureKind(error))")
        queue.removeAll()
        let note = "The speech model could not be loaded, so no transcript was written. The sound is saved. Close Chatterleaf, open it again, and use Transcribe again in the meeting. If it keeps happening, report this: \(failureKind(error))."
        // Stopped while the model was still loading: nothing else would end the saving
        if phase == .finishing {
            interruptionNote = note
            finishSave()
            return
        }
        Task { await stop(note: note) }
    }

    private func drain() {
        guard !working, !queue.isEmpty, mayTranscribe else { return }
        working = true
        let piece = queue.removeFirst()
        workingSeconds = piece.end - piece.start
        let samples = piece.samples
        let transcribe = transcribe
        let soniox = soniox
        let began = Date()
        Task {
            var heard: Heard?
            var speaker: Int64?
            if let ticket = piece.ticket, let soniox, let line = try? await soniox.line(ticket) {
                (heard, speaker) = (Heard(text: line.text, sure: line.sure), line.speaker)
            }
            if heard == nil {
                if let language = piece.language, let transcriber, !Recorder.pretends {
                    try? await transcriber.prepare(from: AppleSpeech.place(language))
                } else { await prepareFallback() }
                heard = try? await transcribe(samples)
            }
            // One retry: the Neural Engine can refuse a request while the phone is busy
            if heard == nil { heard = try? await transcribe(samples) }
            if !firstPieceLogged {
                firstPieceLogged = true
                let took = Date().timeIntervalSince(began)
                transcriptionLog.info("first piece: \(piece.end - piece.start, format: .fixed(precision: 1)) s of speech took \(took, format: .fixed(precision: 1)) s, \(heard == nil ? "failed" : "ok", privacy: .public)")
            }
            if let heard {
                do {
                    let before = lines.count
                    try session?.add(text: heard.text, start: piece.start, end: piece.end, speaker: speaker)
                    if let segs = session?.segments {
                        // Nothing is added for a piece without words
                        if segs.count > before, let line = segs.last { sure[line.id] = heard.sure }
                        lines = segs
                    }
                } catch {
                    interruptionNote = here("Chatterleaf could not save the latest line. Check that the iPhone has free space.")
                    report("line-not-saved", "at \(clock(piece.start))")
                }
            } else {
                interruptionNote = "A few seconds at \(clock(piece.start)) could not be transcribed."
                report("piece-not-transcribed", "at \(clock(piece.start)) \(Int(piece.end - piece.start)) s")
            }
            working = false
            workingSeconds = 0
            if queue.isEmpty && phase == .finishing {
                finishSave()
            } else {
                if phase == .paused, queue.isEmpty { endBackgroundTask() }
                if phase == .finishing { tellCard() }
                drain()
            }
        }
    }

    /// The person picked a microphone in the menu: the recording keeps it from here on (plan PAD12)
    func microphonePicked() {
        startedInput = AVAudioSession.sharedInstance().currentRoute.inputs.first?.uid ?? startedInput
    }

    func pause() {
        guard phase == .recording else { return }
        pausedByCall = false
        micGeneration += 1
        engine.pause()
        // Still without sound from a change of microphone: the pause began there
        pausedAt = pausedAt ?? Date()
        elapsed = recordedSeconds
        voice = 0
        if let rest = segmenter.flush() { queue.append(held(rest)) }
        drain()
        // Without sound coming in, iOS may put the app to sleep: the last words are written first
        if working || !queue.isEmpty { keepAwake("Write the last words") } else { endBackgroundTask() }
        refused = false
        phase = .paused
    }

    private func resumeRefused(_ error: Error) {
        report("resume-refused", "\(failureKind(error)) \(snapshot())")
        interruptionNote = Recorder.resumeRefusedNote
        refused = true
        tellCard()
    }

    private static let resumeRefusedNote = "The recording could not go on just now. What was recorded is saved. Try Resume again, or stop to finish it."

    /// What the Lock Screen card shows now
    private func tellCard() {
        let stage: CardState.Stage
        switch phase {
        case .idle, .failed: return
        case .recording: stage = .recording
        case .paused: stage = refused ? .refused : .paused
        case .finishing: stage = .saving
        case .done: stage = stoppedAlone ? .stopped : .over
        }
        let recorded = phase == .recording ? recordedSeconds : elapsed
        showCard(CardState(stage: stage, countsFrom: Date(timeIntervalSinceNow: -recorded), recorded: recorded))
    }

    private func wakeMicrophone() throws {
        #if DEBUG
        if let testMicrophone {
            try testMicrophone()
            microphoneLost = false
            if !testSilent { firstSoundAt = Date() }
            return
        }
        #endif
        guard !Recorder.pretends else { return }
        // iOS may have let the app's hold on the microphone go while it was paused
        try AVAudioSession.sharedInstance().setActive(true)
        if microphoneLost {
            guard restartMicrophone() else { throw URLError(.resourceUnavailable) }
            microphoneLost = false
        } else {
            try engine.start()
        }
    }

    func resume() {
        guard phase == .paused, pausedAt != nil else { return }
        do {
            try wakeMicrophone()
        } catch {
            // Still paused, and nothing about the pause has changed, so it can be tried again
            resumeRefused(error)
            return
        }
        resumeAfterWake()
    }

    /// The microphone is back: the pause ends
    private func resumeAfterWake() {
        guard let pausedAt else { return }
        micGeneration += 1
        pausedByCall = false
        pausedTotal += Date().timeIntervalSince(pausedAt)
        self.pausedAt = nil
        lastBufferAt = Date()
        lastSoundAt = Date()
        lastTickAt = Date()
        resumedAt = Date()
        refused = false
        endBackgroundTask()
        if interruptionNote == Recorder.resumeRefusedNote || interruptionNote == Recorder.callPausedNote { interruptionNote = nil }
        report("resumed", snapshot())
        phase = .recording
    }

    /// The bookmarks made in this recording, on the meeting's own times, as its lines are
    private(set) var bookmarks: [Double] = []

    /// Where the bookmark is, or nil when there is no recording to put it in
    @discardableResult func bookmark() -> Double? {
        guard session != nil else { return nil }
        // The recording keeps it even if this write fails, and writes it with its next line
        do { try session?.bookmark(at: recordedSeconds) } catch {
            interruptionNote = here("Chatterleaf could not save the bookmark yet. Check that the iPhone has free space.")
        }
        bookmarks = session?.bookmarks ?? []
        return bookmarks.last
    }

    func stop(note: String? = nil) async {
        guard phase == .recording || phase == .paused else { return }
        report("stop", "\(note ?? "stopped by you") \(snapshot())")
        micGeneration += 1
        stoppedAlone = note != nil
        // Finishing the last lines may take a few seconds; keep running if the app goes to the background
        keepAwake("Finish the transcript")
        elapsed = recordedSeconds
        if tapInstalled { engine.inputNode.removeTap(onBus: 0) }
        engine.stop()
        removeObservers()
        clockTask?.cancel()
        file = nil
        // A continued part's audio joins the meeting's now the file is closed
        if let (part, main) = appendPart {
            appendPart = nil
            do { try RecordingAudio.append(part, to: main) } catch {
                interruptionNote = "The new part's audio could not be joined to the meeting's, so it is kept beside it. The transcript is complete."
            }
        }
        if let rest = segmenter.flush() { queue.append(held(rest)) }
        phase = .finishing
        // Now, not once the transcript is done: iOS may put the app to sleep before that
        if note != nil { sayItStopped() }
        if let note { interruptionNote = note }
        if let transcriber { report("speech-model", await transcriber.timings) }
        // At "serious" the last lines are finished now; at "critical" they wait for the phone to cool
        heatNote = heat == .stop ? heatFinishNote : nil
        if !working && queue.isEmpty { finishSave() } else { drain() }
    }

    private func finishSave() {
        // Once: the last piece can end while Stop is still on its way here
        guard phase == .finishing else { return }
        soniox?.finish()
        soniox = nil
        hearing = ""
        do {
            try session?.finish(at: Date(), duration: elapsed)
        } catch {
            interruptionNote = here("Chatterleaf could not save the end of the recording. Check that the iPhone has free space.")
        }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        if let s = session {
            if let data = try? Data(contentsOf: s.noteURL), let note = try? parseNote(data) { saved = VaultMeeting(note: note, folderID: nil, segments: s.segments) }
            InProgress.remove(s.id)
            CutShort.remove(s.id)
        }
        report(RecordingDiary.endKind, "length=\(Int(elapsed))s lines=\(lines.count) \(snapshot())")
        removeThermalObserver()
        heatNote = nil
        phase = .done
        endBackgroundTask()
    }

    private func keepAwake(_ why: String) {
        endBackgroundTask()
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: why) { [weak self] in
            // iOS calls this on the main thread and wants the task ended before it returns
            MainActor.assumeIsolated { self?.endBackgroundTask() }
        }
    }

    private func endBackgroundTask() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    /// Transcribes a recording from Files or Voice Memos into a new meeting (F-IOS-REC-4). Runs
    /// away from the main thread, so a long file does not freeze the screen.
    nonisolated static func importRecording(from url: URL, transcriptOnly: Bool, transcriber: Transcriber, modelDirectory: URL, retention: Retention = .keep, folderID: String? = nil, title: String? = nil) async throws -> String {
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        try await transcriber.prepare(from: modelDirectory)
        let samples = try readSamples(from: url)
        let created = (try? url.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? Date()
        var session = RecordingSession(folder: localVaultFolder(), title: title ?? url.deletingPathExtension().lastPathComponent, started: created, deviceID: phoneDeviceID(), transcriptOnly: transcriptOnly, imported: true, retention: retention)
        InProgress.add(session.id)
        defer { InProgress.remove(session.id) }
        PendingFolders().set(session.id, folderID)
        if let audioURL = session.audioURL {
            // Kept as AAC beside the meeting, like a recording (PI9)
            try? await exportAAC(samples: samples, to: audioURL)
        }
        var segmenter = PauseSegmenter()
        var pieces = segmenter.push(samples)
        if let rest = segmenter.flush() { pieces.append(rest) }
        for piece in pieces {
            let text = try await transcriber.transcribe(piece.samples)
            try session.add(text: text, start: piece.start, end: piece.end)
        }
        try session.finish(at: Date(), duration: Double(samples.count) / 16_000)
        return session.id
    }

    nonisolated static func exportAAC(samples: [Float], to url: URL) async throws {
        let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false)!
        let out = try RecordingAudio.makeFile(at: url)
        var offset = 0
        while offset < samples.count {
            let n = min(16_384, samples.count - offset)
            let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n))!
            buffer.frameLength = AVAudioFrameCount(n)
            samples.withUnsafeBufferPointer { src in
                buffer.floatChannelData![0].update(from: src.baseAddress! + offset, count: n)
            }
            try out.write(from: buffer)
            offset += n
        }
    }
}

/// The made-up lines of a pretend recording, round and round
private actor PretendTranscript {
    private var at = 0
    private let lines = [
        "Welcome everyone, this is the pond committee.",
        "The water tap by the gate costs forty pounds to fix.",
        "We agreed to buy two benches for the pond.",
        "Sam will order the benches by Friday.",
        "The next meeting is on the first Tuesday of the month.",
    ]
    func next() -> Heard {
        defer { at += 1 }
        // The second line a little unsure, the fourth very
        return Heard(text: lines[at % lines.count], sure: [0.95, 0.65, 0.95, 0.4, 0.95][at % lines.count])
    }
}

/// How much someone is speaking, 0 to 1, over the room's own noise. The noise floor follows quieter
/// moments at once and louder ones only slowly, so a fan or hum becomes the floor and speech never
/// does; anything a little over it counts as a voice (plan PAD10).
struct VoiceGate {
    private(set) var voice: Float = 0
    private var floor: Float?

    mutating func hear(peak: Float) {
        let low = floor ?? peak
        let now = peak < low ? peak : low + (peak - low) * 0.01
        floor = now
        let over = max(0, peak - max(now * 2.5, 0.015))
        let target = min(over * 8, 1)
        // Rises quickly with a word, falls back within about half a second
        voice = target > voice ? voice + (target - voice) * 0.7 : voice * 0.55
        if voice < 0.01 { voice = 0 }
    }
}
