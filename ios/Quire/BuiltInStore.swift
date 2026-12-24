// The built-in summary model's file: offered only where it fits, downloaded only when the person
// asks, carried on where it stopped, checked by size and SHA-256 before it is used, and deleted
// from Settings (the rules of ModelStore.swift, for one large file).

import Foundation
import Metal
import Observation
import RecordingKit
import SwiftUI
import UIKit

@MainActor
@Observable
final class BuiltInStore {
    static let shared = BuiltInStore()

    private(set) var state: ModelStore.State = .missing
    /// The model for this device, or nil when none fits
    let offer: BuiltInFile?
    private var task: Task<Void, Never>?

    init() {
        let used = Int64(max(0, RecordingDiary.memory().used)) * 1_048_576
        offer = builtInModel(memoryLimit: used + Int64(BuiltInHost.memoryFree()), fastGraphics: Self.fastGraphics())
        if Self.installed() != nil { state = .ready }
    }

    /// An A14 or newer: llama.cpp hands older ones' work back to the processor
    private static func fastGraphics() -> Bool {
        #if targetEnvironment(simulator)
        true
        #else
        MTLCreateSystemDefaultDevice()?.supportsFamily(.apple7) ?? false
        #endif
    }

    nonisolated static func folder(_ file: BuiltInFile) -> URL {
        URL.applicationSupportDirectory.appendingPathComponent("models/summary/\(file.revision)")
    }

    nonisolated private static func marker(_ file: BuiltInFile) -> URL { folder(file).appendingPathComponent(".verified") }

    /// The downloaded and checked model, if there is one.
    nonisolated static func installed() -> (file: BuiltInFile, location: URL)? {
        #if DEBUG
        // Tests and the simulator name a model file that is already there
        if let path = ProcessInfo.processInfo.environment["QUIRE_SUMMARY_MODEL"] { return (builtInModels[0], URL(fileURLWithPath: path)) }
        #endif
        return builtInModels.first { FileManager.default.fileExists(atPath: marker($0).path) }.map { ($0, folder($0).appendingPathComponent($0.path)) }
    }

    func cancelDownload() { task?.cancel() }

    func download() {
        guard task == nil, let file = offer else { return }
        let folder = Self.folder(file), target = folder.appendingPathComponent(file.path)
        let needed = file.bytes - fileSize(partial(target)) + 200_000_000
        if let free = ModelStore.freeSpace(), free < needed {
            let more = ByteCountFormatter.string(fromByteCount: needed - free, countStyle: .file)
            state = .failed(here("There is not enough space on this iPhone. Free up \(more) more and try again."))
            return
        }
        state = .downloading(0)
        // A locked phone would stop the download
        UIApplication.shared.isIdleTimerDisabled = true
        task = Task {
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                // It can be downloaded again, so it has no place in a backup
                var unsaved = folder
                var values = URLResourceValues()
                values.isExcludedFromBackup = true
                try unsaved.setResourceValues(values)
                try await fetchFile(file.url, bytes: file.bytes, sha256: file.sha256, to: target) { done in
                    Task { @MainActor in if case let .downloading(shown) = self.state, done > shown { self.state = .downloading(done) } }
                }
                try Data().write(to: Self.marker(file))
                state = .ready
            } catch {
                state = Task.isCancelled ? .missing : .failed(Self.problem(error))
            }
            UIApplication.shared.isIdleTimerDisabled = false
            task = nil
        }
    }

    /// Removes the model and any part of a download.
    func delete() {
        guard task == nil else { return }
        for file in builtInModels { try? FileManager.default.removeItem(at: Self.folder(file)) }
        state = Self.installed() == nil ? .missing : .ready
        if UserDefaults.standard.string(forKey: summaryEngineKey) == builtInEngine { UserDefaults.standard.set(appleEngine, forKey: summaryEngineKey) }
    }

    nonisolated static func problem(_ error: Error) -> String {
        if case .networkConnectionLost? = (error as? URLError)?.code { return "The download stopped because the connection was lost. Try again and it carries on where it was." }
        return ModelStore.problem(error)
    }
}

// ===== One large file, carried on where it stopped =====

func partial(_ target: URL) -> URL { target.appendingPathExtension("part") }

func fileSize(_ url: URL) -> Int64 { (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? Int64) ?? 0 }

/// Downloads `url` beside `target`, going on from what an earlier try left there, checks it and
/// only then puts it in place. A file that does not match its pin is deleted.
func fetchFile(_ url: URL, bytes: Int64, sha256 expected: String, to target: URL, using configuration: URLSessionConfiguration = .ephemeral,
               progress: @escaping @Sendable (Double) -> Void) async throws {
    let part = partial(target)
    if fileSize(part) > bytes { try FileManager.default.removeItem(at: part) }
    if !FileManager.default.fileExists(atPath: part.path) { try Data().write(to: part) }
    if fileSize(part) < bytes {
        let writer = try PartWriter(part, bytes: bytes, progress: progress)
        let session = URLSession(configuration: configuration, delegate: writer, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        var request = URLRequest(url: url)
        if writer.had > 0 { request.setValue("bytes=\(writer.had)-", forHTTPHeaderField: "Range") }
        // net: the built-in summary model, only when the person taps Download
        try await writer.run(session.dataTask(with: request))
    }
    try Task.checkCancellation()
    guard fileSize(part) == bytes, try sha256(of: part) == expected else {
        try? FileManager.default.removeItem(at: part)
        throw URLError(.cannotDecodeContentData)
    }
    try? FileManager.default.removeItem(at: target)
    try FileManager.default.moveItem(at: part, to: target)
}

/// Writes what arrives to the end of the part file. Its methods run one at a time, on the session's queue.
private final class PartWriter: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    /// What was there from an earlier try
    let had: Int64
    private var done: Int64
    private let bytes: Int64
    private let handle: FileHandle
    private let progress: @Sendable (Double) -> Void
    private var ending: CheckedContinuation<Void, Error>?
    private var problem: Error?

    init(_ part: URL, bytes: Int64, progress: @escaping @Sendable (Double) -> Void) throws {
        handle = try FileHandle(forWritingTo: part)
        had = Int64(try handle.seekToEnd())
        done = had
        self.bytes = bytes
        self.progress = progress
    }

    func run(_ task: URLSessionDataTask) async throws {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation {
                ending = $0
                task.resume()
            }
        } onCancel: { task.cancel() }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse) async -> URLSession.ResponseDisposition {
        do {
            switch (response as? HTTPURLResponse)?.statusCode {
            case 206? where had > 0: break
            case 200?:
                // The whole file again: from the start
                try handle.truncate(atOffset: 0)
                done = 0
            default: throw URLError(.badServerResponse)
            }
            return .allow
        } catch {
            problem = error
            return .cancel
        }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        do {
            done += Int64(data.count)
            guard done <= bytes else { throw URLError(.cannotDecodeContentData) }
            try handle.write(contentsOf: data)
            progress(Double(done) / Double(bytes))
        } catch {
            if problem == nil { problem = error }
            dataTask.cancel()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        try? handle.close()
        if let error = problem ?? error { ending?.resume(throwing: error) } else { ending?.resume() }
        ending = nil
    }
}

// ===== Settings =====

/// "Built-in model" in Settings: what it is, its size, and a download that asks first.
struct BuiltInModelSection: View {
    @State private var store = BuiltInStore.shared
    @State private var askDownload = false
    @State private var askCellular = false
    @State private var askDelete = false

    private var size: String { ByteCountFormatter.string(fromByteCount: store.offer?.bytes ?? 0, countStyle: .file) }

    var body: some View {
        Section {
            if let offer = store.offer {
                VStack(alignment: .leading, spacing: 6) {
                    Text(offer.label).foregroundStyle(Theme.ink)
                    Text(here("Writes summaries, answers and names on this iPhone, without Apple Intelligence. A long meeting can take several minutes. Keep Chatterleaf open while it works.")).font(.footnote).foregroundStyle(Theme.inkMuted)
                    controls
                }
                .alert("Download the built-in model?", isPresented: $askDownload) {
                    Button("Cancel", role: .cancel) {}
                    Button("Download") {
                        Task {
                            if await ModelStore.onExpensiveNetwork() { askCellular = true } else { store.download() }
                        }
                    }
                } message: {
                    Text("\(size) from Hugging Face, checked before use. Nothing else is sent.")
                }
            } else {
                Text(here("This iPhone does not have the memory or speed for the built-in model. You can use your own key for a cloud service instead."))
                    .font(.footnote).foregroundStyle(Theme.inkMuted)
            }
        } header: {
            Text("Built-in model")
        }
        .alert("You are on mobile data", isPresented: $askCellular) {
            Button("Wait for Wi-Fi", role: .cancel) {}
            Button("Download anyway") { store.download() }
        } message: {
            Text("The model is \(size). Downloading it may use your data plan.")
        }
    }

    @ViewBuilder private var controls: some View {
        switch store.state {
        case .ready:
            Label("Downloaded and checked", systemImage: "checkmark.seal").font(.footnote).foregroundStyle(Theme.sage)
            Button("Delete the model", role: .destructive) { askDelete = true }.font(.footnote).buttonStyle(.borderless)
                .alert("Delete the built-in model?", isPresented: $askDelete) {
                    Button("Cancel", role: .cancel) {}
                    Button("Delete", role: .destructive) { store.delete() }
                } message: { Text("This frees \(size). Your summaries stay, and you can download it again.") }
        case let .downloading(done):
            ProgressView(value: done) { Text("Downloading \(Int(done * 100))% of \(size). Keep Chatterleaf open.").font(.footnote) }
            Button("Cancel download") { store.cancelDownload() }.font(.footnote).buttonStyle(.borderless)
        case let .failed(message):
            Text(message).font(.footnote).foregroundStyle(Theme.warning)
            Button("Try again") { askDownload = true }.buttonStyle(.borderless)
        case .missing:
            Button("Download (\(size))") { askDownload = true }.buttonStyle(.borderless)
        }
    }
}
