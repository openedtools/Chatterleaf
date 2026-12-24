// The Parakeet v3 model for transcription: only the files needed, from a pinned revision, each
// checked by size and SHA-256 before it is used (plan PI8). The only network request the app
// makes, and only when the person asks for it.

import CryptoKit
import Foundation
import Network
import Observation
import UIKit

struct ModelFile: Decodable, Sendable {
    let path: String
    let bytes: Int64
    let sha256: String
}

struct ModelManifest: Decodable, Sendable {
    let repo: String
    let revision: String
    let files: [ModelFile]

    static let parakeet: ModelManifest = {
        let url = Bundle.main.url(forResource: "ParakeetModel", withExtension: "json")!
        return try! JSONDecoder().decode(ModelManifest.self, from: Data(contentsOf: url))
    }()

    var totalBytes: Int64 { files.reduce(0) { $0 + $1.bytes } }
}

/// SHA-256 of a file read in 1 MB pieces (the encoder alone is about 450 MB).
func sha256(of url: URL) throws -> String {
    let handle = try FileHandle(forReadingFrom: url)
    defer { try? handle.close() }
    var hasher = SHA256()
    while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty {
        hasher.update(data: chunk)
    }
    return hasher.finalize().map { String(format: "%02x", $0) }.joined()
}

@MainActor
@Observable
final class ModelStore {
    enum State: Equatable {
        case missing
        case downloading(Double)
        case ready
        case failed(String)
    }

    /// How the speech model in use stands
    var state: State { speech == .parakeet ? parakeet : apple }
    /// What to load for the model in use
    var directory: URL { speech == .parakeet ? parakeetFolder : AppleSpeech.place(language) }

    /// The model that turns speech into text on this device, and the language Apple's listens for
    var speech = LocalSpeech.chosen {
        didSet {
            UserDefaults.standard.set(speech.rawValue, forKey: speechModelKey)
            if speech == .apple { Task { await checkApple() } }
        }
    }
    var language = AppleSpeech.chosenLanguage {
        didSet {
            UserDefaults.standard.set(language, forKey: appleSpeechLanguageKey)
            apple = .missing
            Task { await checkApple() }
        }
    }
    private(set) var parakeet: State = .missing
    private(set) var apple: State = .missing
    /// False where this device has no such model
    private(set) var appleExists = false
    private(set) var languages: [(id: String, name: String)] = []
    /// Whether this device has been asked yet
    private(set) var appleChecked = false

    func checkApple() async {
        if languages.isEmpty { languages = await AppleSpeech.languages() }
        appleChecked = true
        // Asked for in a language it does not know, such as the device's own: the nearest it does
        if !languages.isEmpty, !languages.contains(where: { $0.id == language }) {
            let same = languages.first { $0.id.prefix(2) == language.prefix(2) } ?? languages.first { $0.id == "en-US" } ?? languages[0]
            language = same.id
            return
        }
        let asked = language
        let now = await AppleSpeech.readiness(asked)
        guard asked == language else { return }
        appleExists = now != .unavailable
        if case .downloading = apple { return }
        apple = now == .ready ? .ready : .missing
        // A choice that cannot work here must never leave the app unable to record
        if now == .unavailable, speech == .apple { speech = .parakeet }
    }

    func installApple() {
        guard apple != .ready, appleTask == nil else { return }
        apple = .downloading(0)
        let asked = language
        appleTask = Task {
            defer { appleTask = nil }
            do {
                try await AppleSpeech.install(asked) { done in
                    Task { @MainActor in if case let .downloading(shown) = self.apple, done > shown { self.apple = .downloading(done) } }
                }
                apple = .missing
                await checkApple()
            } catch {
                apple = .failed("Apple's speech model could not be fetched. Check the internet connection and try again.")
            }
        }
    }
    private var appleTask: Task<Void, Never>?
    let manifest = ModelManifest.parakeet
    private var task: Task<Void, Never>?

    /// Tests and the simulator point at a folder that already holds the files.
    private var parakeetFolder: URL {
        if let path = ProcessInfo.processInfo.environment["QUIRE_MODEL_DIR"] { return URL(fileURLWithPath: path) }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("models/parakeet-v3/\(manifest.revision)")
    }

    private var verifiedMarker: URL { parakeetFolder.appendingPathComponent(".verified") }

    init() {
        if FileManager.default.fileExists(atPath: verifiedMarker.path) || ProcessInfo.processInfo.environment["QUIRE_MODEL_DIR"] != nil {
            parakeet = .ready
        }
        Task { await checkApple() }
    }

    var sizeText: String { ByteCountFormatter.string(fromByteCount: manifest.totalBytes, countStyle: .file) }

    /// True on mobile data or a hotspot, where the person is asked again (PI8).
    static func onExpensiveNetwork() async -> Bool {
        await withCheckedContinuation { continuation in
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { path in
                monitor.cancel()
                continuation.resume(returning: path.isExpensive)
            }
            monitor.start(queue: DispatchQueue(label: "quire.network-check"))
        }
    }

    /// Bytes free for something the person asked for
    nonisolated static func freeSpace() -> Int64? {
        (try? URL.applicationSupportDirectory.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage
    }

    func cancelDownload() { task?.cancel() }

    func download() {
        guard task == nil else { return }
        // The files still missing, and some room to work in
        let directory = parakeetFolder
        let needed = manifest.files.reduce(Int64(200_000_000)) { total, file in
            let size = (try? FileManager.default.attributesOfItem(atPath: directory.appendingPathComponent(file.path).path)[.size] as? Int64) ?? 0
            return size == file.bytes ? total : total + file.bytes
        }
        if let free = Self.freeSpace(), free < needed {
            let more = ByteCountFormatter.string(fromByteCount: needed - free, countStyle: .file)
            parakeet = .failed(here("There is not enough space on this iPhone. Free up \(more) more and try again."))
            return
        }
        parakeet = .downloading(0)
        // A locked phone would stop the download
        UIApplication.shared.isIdleTimerDisabled = true
        let manifest = manifest
        task = Task {
            do {
                try await Self.fetch(manifest: manifest, into: directory) { done in
                    Task { @MainActor in if case let .downloading(shown) = self.parakeet, done > shown { self.parakeet = .downloading(done) } }
                }
                try Data().write(to: directory.appendingPathComponent(".verified"))
                parakeet = .ready
            } catch {
                parakeet = Task.isCancelled ? .missing : .failed(Self.problem(error))
            }
            UIApplication.shared.isIdleTimerDisabled = false
            task = nil
        }
    }

    nonisolated static func problem(_ error: Error) -> String {
        switch (error as? URLError)?.code {
        case .notConnectedToInternet?, .networkConnectionLost?, .timedOut?, .cannotFindHost?, .cannotConnectToHost?, .dataNotAllowed?:
            "The download stopped because the connection was lost. Try again and it carries on with the files still missing."
        case .cannotDecodeContentData?: "The download arrived damaged, so it was not used. Try again."
        default: "The download could not finish. Try again in a moment."
        }
    }

    /// Downloads each missing or wrong file and checks it; a file that does not match is deleted.
    nonisolated static func fetch(manifest: ModelManifest, into directory: URL, progress: @escaping @Sendable (Double) -> Void) async throws {
        let fm = FileManager.default
        var done: Int64 = 0
        for file in manifest.files {
            let target = directory.appendingPathComponent(file.path)
            try fm.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            let size = (try? fm.attributesOfItem(atPath: target.path)[.size] as? Int64) ?? -1
            if size != file.bytes || (try? sha256(of: target)) != file.sha256 {
                try? fm.removeItem(at: target)
                let url = URL(string: "https://huggingface.co/\(manifest.repo)/resolve/\(manifest.revision)/\(file.path)")!
                try Task.checkCancellation()
                let before = done
                let watcher = DownloadWatcher { fraction in
                    progress((Double(before) + fraction * Double(file.bytes)) / Double(manifest.totalBytes))
                }
                defer { watcher.stop() }
                // net: the speech model, only when the person taps Download
                let (temp, response) = try await URLSession.shared.download(from: url, delegate: watcher)
                guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
                try fm.moveItem(at: temp, to: target)
                let bytes = (try fm.attributesOfItem(atPath: target.path)[.size] as? Int64) ?? -1
                guard bytes == file.bytes, try sha256(of: target) == file.sha256 else {
                    try? fm.removeItem(at: target)
                    throw URLError(.cannotDecodeContentData)
                }
            }
            done += file.bytes
            progress(Double(done) / Double(manifest.totalBytes))
        }
    }
}

/// How far one file has come: most of the model is a single file, so progress counted by the file
/// would stand still for minutes.
private final class DownloadWatcher: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private let report: @Sendable (Double) -> Void
    private let lock = NSLock()
    private var watching: NSKeyValueObservation?

    init(_ report: @escaping @Sendable (Double) -> Void) { self.report = report }

    func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) {
        let report = report
        let observation = task.progress.observe(\.fractionCompleted) { progress, _ in report(progress.fractionCompleted) }
        lock.withLock { watching = observation }
    }

    func stop() { lock.withLock { watching?.invalidate(); watching = nil } }
}
