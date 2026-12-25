// The built-in summary model in the app: a job can be cancelled, never runs during a recording,
// starts again after the background, and is let go afterwards; its download goes on where it
// stopped and is never used unless it matches its pin. No model and no network are needed.

import CryptoKit
import Foundation
import RecordingKit
import Testing
import VaultKit
@testable import Quire

private let small = BuiltInFile(id: "made-up", label: "Made up", repo: "a/b", revision: "c", path: "d.gguf", bytes: 10, sha256: "")
private let here = URL(fileURLWithPath: "/nowhere/d.gguf")

/// What the stand-in model is told and does, shared with the host's own queue
private final class Script: @unchecked Sendable {
    private let lock = NSLock()
    private var values: [String: Int] = [:]
    subscript(_ key: String) -> Int {
        get { lock.withLock { values[key] ?? 0 } }
        set { lock.withLock { values[key] = newValue } }
    }
    func add(_ key: String) { lock.withLock { values[key, default: 0] += 1 } }
}

/// Counts when the "loaded model" goes away
private final class Loaded {
    let script: Script
    init(_ script: Script) { self.script = script; script.add("opened") }
    deinit { script.add("closed") }
}

/// A host whose model writes for as long as `endless` is 1, and otherwise answers at once
@MainActor private func host(_ script: Script, hold: @escaping @MainActor (Int64) -> BuiltInHold? = { _ in nil }) -> BuiltInHost {
    BuiltInHost(keepFor: .milliseconds(50), holdNow: hold) { _ in
        let loaded = Loaded(script)
        return { _, stop in
            loaded.script.add("asked")
            while loaded.script["endless"] == 1 {
                if stop.isRaised { throw EngineError.stopped }
                usleep(2_000)
            }
            return " An answer. "
        }
    }
}

@MainActor private func until(_ what: String, _ done: () -> Bool) async {
    for _ in 0..<500 where !done() { try? await Task.sleep(for: .milliseconds(10)) }
    #expect(done(), "\(what)")
}

@MainActor @Suite struct BuiltInHostTests {
    @Test func theModelIsLoadedForAJobAndLetGoAfter() async throws {
        let script = Script(), host = host(script)
        let model = BuiltInModel(file: small, location: here, host: host)
        #expect(try await model.respond(instructions: "I", prompt: "P") == "An answer.")
        #expect(try await model.respond(instructions: "I", prompt: "P") == "An answer.")
        #expect(script["opened"] == 1, "the parts of one meeting share it")
        await until("its memory is given back") { script["closed"] == 1 && !host.isLoaded }
    }

    @Test func cancellingStopsTheModelAndGivesItsMemoryBack() async throws {
        let script = Script(), host = host(script)
        script["endless"] = 1
        let job = Task { try await host.answer([], with: small, at: here) }
        await until("it is writing") { script["asked"] == 1 }
        job.cancel()
        await #expect(throws: CancellationError.self) { _ = try await job.value }
        #expect(script["closed"] == 1 && !host.isLoaded)
    }

    @Test func aJobWaitingItsTurnCanBeCancelledToo() async throws {
        let script = Script(), host = host(script)
        script["endless"] = 1
        let first = Task { try await host.answer([], with: small, at: here) }
        await until("the first is writing") { script["asked"] == 1 }
        let second = Task { try await host.answer([], with: small, at: here) }
        second.cancel()
        await #expect(throws: CancellationError.self) { _ = try await second.value }
        script["endless"] = 0
        #expect(try await first.value == " An answer. ")
        #expect(script["asked"] == 1)
    }

    @Test func aRecordingStopsAJobAndNoneStartsDuringOne() async throws {
        let script = Script()
        let host = host(script) { _ in script["recording"] == 1 ? .recording : nil }
        script["endless"] = 1
        let job = Task { try await host.answer([], with: small, at: here) }
        await until("it is writing") { script["asked"] == 1 }
        script["recording"] = 1
        await #expect(throws: TextModelError.unavailable(BuiltInHost.recordingFirst)) { _ = try await job.value }
        #expect(script["closed"] == 1)
        await #expect(throws: TextModelError.unavailable(BuiltInHost.recordingFirst)) { _ = try await host.answer([], with: small, at: here) }
        #expect(script["opened"] == 1)
    }

    @Test func aStepTheBackgroundStoppedStartsAgain() async throws {
        let script = Script()
        let host = host(script) { _ in script["away"] == 1 ? .background : nil }
        script["endless"] = 1
        let job = Task { try await host.answer([], with: small, at: here) }
        await until("it is writing") { script["asked"] == 1 }
        script["away"] = 1
        await until("it is let go while away") { script["closed"] == 1 }
        script["endless"] = 0
        script["away"] = 0
        #expect(try await job.value == " An answer. ")
        #expect(script["asked"] == 2)
    }

    @Test func tooLittleMemoryIsSaidAndNothingIsLoaded() async throws {
        let script = Script()
        let host = host(script) { needed in needed > 0 ? .memory : nil }
        do {
            _ = try await host.answer([], with: small, at: here)
            Issue.record("it must not run")
        } catch let TextModelError.unavailable(reason) {
            #expect(reason.contains("not enough memory"))
        }
        #expect(script["opened"] == 0)
    }

    @Test func aFileThatIsNoModelIsSaidPlainly() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("not-a-model-\(UUID().uuidString).gguf")
        try Data("not a model".utf8).write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let host = BuiltInHost(holdNow: { _ in nil })
        do {
            _ = try await host.answer(builtInChat(instructions: "I", prompt: "P"), with: small, at: url)
            Issue.record("it must not run")
        } catch let TextModelError.unavailable(reason) {
            #expect(reason.contains("download it again") && !reason.contains("/"))
        }
    }
}

// ===== The real engine, only where a model file is named (TEST_RUNNER_QUIRE_SUMMARY_MODEL) =====

@Test(.enabled(if: ProcessInfo.processInfo.environment["QUIRE_SUMMARY_MODEL"] != nil, "no model file named"), .timeLimit(.minutes(15)))
@MainActor func aRealSummaryComesBackFromTheBuiltInModel() async throws {
    let installed = try #require(BuiltInStore.installed())
    let model = BuiltInModel(file: installed.file, location: installed.location)
    let segments = [
        Segment(id: "seg-1", start: 2, end: 6, speaker: nil, text: "We agreed to buy two benches for the pond."),
        Segment(id: "seg-2", start: 7, end: 11, speaker: nil, text: "Sam will order them by Friday."),
    ]
    let summary = try await Summarizer(model: model).summarize(segments: segments, notes: nil)
    #expect(summary.lowercased().contains("bench"))
    #expect(summary.contains("Sam"))
    print("BUILT-IN SUMMARY\n\(summary)")
}

// ===== The download =====

/// Stands in for the website: serves `body`, from an offset when asked, and can break off
private final class Website: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var body = Data()
    nonisolated(unsafe) static var breakAfter: Int?
    nonisolated(unsafe) static var honoursRange = true
    nonisolated(unsafe) static var status: Int?
    nonisolated(unsafe) static var ranges: [String?] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let range = request.value(forHTTPHeaderField: "Range")
        Self.ranges.append(range)
        let from = Self.honoursRange ? range.flatMap { Int($0.dropFirst(6).dropLast()) } ?? 0 : 0
        let status = Self.status ?? (from > 0 ? 206 : 200)
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        let rest = Self.body[from...]
        if let count = Self.breakAfter {
            client?.urlProtocol(self, didLoad: Data(rest.prefix(count)))
            // What arrived is handed over before the connection drops
            Thread.sleep(forTimeInterval: 0.2)
            client?.urlProtocol(self, didFailWithError: URLError(.networkConnectionLost))
        } else {
            client?.urlProtocol(self, didLoad: Data(rest))
            client?.urlProtocolDidFinishLoading(self)
        }
    }
    override func stopLoading() {}
}

@Suite(.serialized) struct BuiltInDownloadTests {
    let body = Data((0..<5000).map { UInt8($0 % 251) })
    let target: URL
    let site = URL(string: "https://models.invalid/d.gguf")!

    init() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("built-in-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        target = folder.appendingPathComponent("d.gguf")
        Website.body = body
        Website.breakAfter = nil
        Website.honoursRange = true
        Website.status = nil
        Website.ranges = []
    }

    private func fetch(sha256: String? = nil) async throws {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [Website.self]
        let expected = sha256 ?? SHA256.hash(data: body).map { String(format: "%02x", $0) }.joined()
        try await fetchFile(site, bytes: Int64(body.count), sha256: expected, to: target, using: configuration) { _ in }
    }

    @Test func aDownloadGoesOnWhereItStopped() async throws {
        Website.breakAfter = 2000
        await #expect(throws: URLError.self) { try await fetch() }
        #expect(!FileManager.default.fileExists(atPath: target.path) && fileSize(partial(target)) == 2000)
        Website.breakAfter = nil
        try await fetch()
        #expect(Website.ranges == [nil, "bytes=2000-"])
        #expect(try Data(contentsOf: target) == body)
        #expect(!FileManager.default.fileExists(atPath: partial(target).path))
    }

    @Test func aWebsiteThatSendsItAllAgainIsFine() async throws {
        try Data([9, 9, 9]).write(to: partial(target))
        Website.honoursRange = false
        try await fetch()
        #expect(try Data(contentsOf: target) == body)
    }

    @Test func aFileThatDoesNotMatchItsPinIsNeverKept() async throws {
        await #expect(throws: URLError(.cannotDecodeContentData)) { try await fetch(sha256: String(repeating: "0", count: 64)) }
        #expect(!FileManager.default.fileExists(atPath: target.path) && !FileManager.default.fileExists(atPath: partial(target).path))
    }

    @Test func aLongerFileThanPinnedIsRefused() async throws {
        Website.body = body + Data([1])
        await #expect(throws: URLError.self) { try await fetch() }
        #expect(!FileManager.default.fileExists(atPath: target.path))
    }

    @Test func anErrorPageIsNotWrittenIntoTheFile() async throws {
        try body.prefix(100).write(to: partial(target))
        Website.status = 503
        await #expect(throws: URLError.self) { try await fetch() }
        #expect(fileSize(partial(target)) == 100, "what was there stays, to go on from")
    }
}
