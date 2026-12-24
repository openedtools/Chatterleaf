// The built-in summary model in the app: a small open model run on this device, for summaries, Ask
// and names where Apple Intelligence is not available. It is loaded for a job and let go right
// after, never works during a recording, and starts a step again when the app comes back from the
// background, where iOS allows no graphics work. Nothing is sent anywhere.

import Foundation
import Metal
import os
import RecordingKit
import UIKit

/// The value of `summaryEngineKey` when the person chose this over Apple's model
let builtInEngine = "builtin"

struct BuiltInModel: TextModel {
    let file: BuiltInFile
    let location: URL
    /// Tests pass their own; the app has one
    var host: BuiltInHost?

    var name: String { "\(file.id)-on-device" }
    var contextTokens: Int { get async { builtInWindow } }

    func respond(instructions: String, prompt: String) async throws -> String {
        let shared = await BuiltInHost.shared
        let text = try await (host ?? shared).answer(builtInChat(instructions: instructions, prompt: prompt), with: file, at: location)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { throw TextModelError.emptyAnswer }
        return text
    }
}

// ===== Choosing =====

/// The model on this device that writes when no cloud provider does.
func localModel() -> any TextModel {
    let installed = BuiltInStore.installed()
    let chosen = UserDefaults.standard.string(forKey: summaryEngineKey) == builtInEngine
    guard let installed,
          localWriter(builtInChosen: chosen, builtInReady: true, appleWorks: AppleModel.unavailableReason == nil) == .builtIn else { return AppleModel() }
    return BuiltInModel(file: installed.file, location: installed.location)
}

/// A model that warms this device: it waits while the device is hot (PI22).
func worksOnDevice(_ model: any TextModel) -> Bool { model is AppleModel || model is BuiltInModel }

/// Whether a note's summary was made by a model on this device, by the name written in the note.
func madeOnDevice(_ name: String?) -> Bool {
    name == AppleModel().name || builtInModels.contains { "\($0.id)-on-device" == name }
}

/// Why the model on this device cannot write now, or nil when it can.
@MainActor func localUnavailableReason() -> String? {
    // Read here, so what is shown changes when a download ends
    let ready = BuiltInStore.shared.state == .ready
    if localModel() is BuiltInModel { return BuiltInHost.recordingNow() ? BuiltInHost.recordingFirst : nil }
    guard let reason = AppleModel.unavailableReason else { return nil }
    guard !ready, BuiltInStore.shared.offer != nil else { return reason }
    return reason + " You can download Chatterleaf's own model in Settings, Summaries and Ask."
}

// ===== Running =====

/// Runs one job at a time and owns the loaded model.
@MainActor
final class BuiltInHost {
    typealias Writer = ([ChatPart], StopFlag) throws -> String

    static let shared = BuiltInHost()
    static var recordingFirst: String { here("The built-in model does not work during a recording, so that the recording is safe. Try again when it has ended.") }

    /// The loaded model. Only touched on `queue`.
    private final class Shelf: @unchecked Sendable { var writer: Writer? }

    private let queue = DispatchQueue(label: "quire.built-in-model", qos: .userInitiated)
    private let shelf = Shelf()
    private let open: @Sendable (URL) throws -> Writer
    private let holdNow: @MainActor (_ needed: Int64) -> BuiltInHold?
    private let keepFor: Duration
    private var busy = false
    private(set) var isLoaded = false
    private var letGo: Task<Void, Never>?
    private var stop: StopFlag?
    private var heldBy: BuiltInHold?
    private var observer: NSObjectProtocol?

    /// Tests pass their own model and conditions.
    init(keepFor: Duration = .seconds(3), holdNow: @escaping @MainActor (Int64) -> BuiltInHold? = BuiltInHost.conditions,
         open: @escaping @Sendable (URL) throws -> Writer = BuiltInHost.openEngine) {
        self.keepFor = keepFor
        self.holdNow = holdNow
        self.open = open
        observer = NotificationCenter.default.addObserver(forName: UIApplication.didReceiveMemoryWarningNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.memoryWarning() }
        }
    }

    isolated deinit { observer.map(NotificationCenter.default.removeObserver) }

    nonisolated static let openEngine: @Sendable (URL) throws -> Writer = { url in
        #if targetEnvironment(simulator)
        let engine = try BuiltInEngine(file: url, graphics: false)
        #else
        let engine = try BuiltInEngine(file: url)
        #endif
        return { parts, stop in
            let text = try engine.answer(parts, stop: stop)
            let t = engine.timing
            // Numbers only
            builtInLog.info("read \(t.promptTokens) in \(t.reading, format: .fixed(precision: 1)) s, wrote \(t.answerTokens) in \(t.writing, format: .fixed(precision: 1)) s, \(RecordingDiary.memory().used) MB used, \(RecordingDiary.memory().headroom) MB left")
            return text
        }
    }

    static func recordingNow() -> Bool {
        guard let phase = Recorder.current?.phase else { return false }
        return [.recording, .paused, .finishing].contains(phase)
    }

    static let conditions: @MainActor (Int64) -> BuiltInHold? = { needed in
        builtInHold(recording: recordingNow(), background: UIApplication.shared.applicationState == .background,
                    memoryFree: Int64(memoryFree()), needed: needed)
    }

    /// What iOS still lets this app take. The simulator has no such limit.
    nonisolated static func memoryFree() -> Int {
        #if targetEnvironment(simulator)
        Int(ProcessInfo.processInfo.physicalMemory)
        #else
        os_proc_available_memory()
        #endif
    }

    func answer(_ parts: [ChatPart], with file: BuiltInFile, at location: URL) async throws -> String {
        while busy { try await Task.sleep(for: .milliseconds(50)) }
        busy = true
        defer { busy = false }
        letGo?.cancel()
        while true {
            try Task.checkCancellation()
            if let hold = holdNow(isLoaded ? 0 : file.memory) {
                await unload()
                guard hold == .background else { throw Self.problem(hold) }
                try await Task.sleep(for: .milliseconds(250))
                continue
            }
            do {
                let text = try await attempt(parts, at: location)
                letGo = Task { [keepFor] in
                    // The next part of the same meeting follows at once; anything later loads again
                    try? await Task.sleep(for: keepFor)
                    if !Task.isCancelled { await self.unloadIfIdle() }
                }
                return text
            } catch {
                let hold = heldBy ?? holdNow(0)
                await unload()
                try Task.checkCancellation()
                switch hold {
                // Stopped by iOS or by us because the app left the screen: this step again, later
                case .background?: continue
                case let hold?: throw Self.problem(hold)
                case nil: throw Self.problem(error)
                }
            }
        }
    }

    /// One try, stopped when the person cancels, a recording starts or the app leaves the screen.
    private func attempt(_ parts: [ChatPart], at location: URL) async throws -> String {
        let flag = StopFlag()
        stop = flag
        heldBy = nil
        isLoaded = true
        let watch = Task {
            while !Task.isCancelled {
                if let hold = holdNow(0) { heldBy = hold; flag.raise() }
                try? await Task.sleep(for: .milliseconds(200))
            }
        }
        defer {
            watch.cancel()
            stop = nil
        }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                queue.async { [shelf, open] in
                    continuation.resume(with: Result {
                        if flag.isRaised { throw EngineError.stopped }
                        let writer = try shelf.writer ?? open(location)
                        shelf.writer = writer
                        return try writer(parts, flag)
                    })
                }
            }
        } onCancel: { flag.raise() }
    }

    /// Between jobs. A job that comes meanwhile waits, so it never counts memory still being given back.
    private func unloadIfIdle() async {
        guard !busy else { return }
        busy = true
        await unload()
        busy = false
    }

    private func unload() async {
        await withCheckedContinuation { done in
            queue.async { [shelf] in
                shelf.writer = nil
                done.resume()
            }
        }
        isLoaded = false
    }

    private func memoryWarning() {
        if let stop {
            heldBy = .memory
            stop.raise()
        } else if isLoaded, !busy {
            Task { await self.unloadIfIdle() }
        }
    }

    private static func problem(_ hold: BuiltInHold) -> TextModelError {
        switch hold {
        case .recording: .unavailable(recordingFirst)
        case .memory, .background: .unavailable(here("There is not enough memory free on this iPhone for the built-in model right now. Close Chatterleaf, open it again and try once more."))
        }
    }

    private static func problem(_ error: Error) -> Error {
        switch error as? EngineError {
        case .tooLong?: TextModelError.tooLong
        case .noMemory?: problem(BuiltInHold.memory)
        case .notLoaded?: TextModelError.unavailable("The built-in model could not be opened. Delete it in Settings, Summaries and Ask, and download it again.")
        case .stopped?, .failed?: TextModelError.unavailable("The built-in model stopped partway. Try again.")
        case nil: error
        }
    }
}

private let builtInLog = Logger(subsystem: "Quire", category: "built-in-model")
