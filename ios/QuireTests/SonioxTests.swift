// Soniox on the iPhone: what it takes to be on, the order things are sent in, and that the
// device carries on when the connection stops. No network: a stand-in socket.

import Foundation
import Network
import Testing
@testable import Quire
import RecordingKit

private final class FakeSocket: SonioxSocket, @unchecked Sendable {
    private let lock = NSLock()
    private var log: [String] = []
    private var bytes = 0
    private let replies: AsyncStream<String>
    private let reply: AsyncStream<String>.Continuation
    /// Answers each "finalize" with the next of these lines
    private var answers: [String]

    init(answers: [String]) {
        self.answers = answers
        (replies, reply) = AsyncStream.makeStream()
    }

    var sent: [String] { lock.withLock { log } }
    var samples: Int { lock.withLock { bytes / 2 } }
    func drop() { reply.finish() }

    func send(_ message: URLSessionWebSocketTask.Message, done: @escaping @Sendable (Bool) -> Void) {
        lock.withLock {
            switch message {
            case let .string(text):
                log.append(text)
                if text.contains("finalize"), !answers.isEmpty { reply.yield(answers.removeFirst()) }
            case let .data(data):
                if log.last != "audio" { log.append("audio") }
                bytes += data.count
            @unknown default: break
            }
        }
        done(true)
    }

    func receive() async throws -> String {
        for await text in replies { return text }
        throw URLError(.networkConnectionLost)
    }

    func close() { reply.finish() }
}

/// A small server on this computer that reads how a connection opens, then refuses it
private final class Handshake: @unchecked Sendable {
    private let listener: NWListener
    private let lock = NSLock()
    private var text = ""
    var request: String { lock.withLock { text } }
    var address: URL { URL(string: "ws://127.0.0.1:\(listener.port?.rawValue ?? 0)/")! }

    init() async throws {
        listener = try NWListener(using: .tcp, on: .any)
        listener.newConnectionHandler = { [weak self] connection in
            connection.start(queue: .global())
            connection.receive(minimumIncompleteLength: 1, maximumLength: 8_192) { data, _, _, _ in
                guard let self, let data else { return }
                self.lock.withLock { self.text = String(decoding: data, as: UTF8.self) }
                connection.send(content: Data("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n".utf8), completion: .contentProcessed { _ in connection.cancel() })
            }
        }
        await withCheckedContinuation { (ready: CheckedContinuation<Void, Never>) in
            nonisolated(unsafe) var told = false
            listener.stateUpdateHandler = { if case .ready = $0, !told { told = true; ready.resume() } }
            listener.start(queue: .global())
        }
    }

    deinit { listener.cancel() }
}

private func said(_ text: String, _ speaker: Int) -> String {
    #"{"tokens":[{"text":"\#(text)","is_final":true,"speaker":"\#(speaker)"},{"text":"<fin>","is_final":true}]}"#
}

private func tone(_ seconds: Double) -> [Float] { (0..<Int(seconds * 16_000)).map { 0.2 * sin(Float($0) * 0.08) } }
private func quiet(_ seconds: Double) -> [Float] { [Float](repeating: 0.0005, count: Int(seconds * 16_000)) }

@MainActor private func until(_ done: () -> Bool) async {
    for _ in 0..<200 where !done() { try? await Task.sleep(for: .milliseconds(20)) }
}

@Suite(.serialized) @MainActor struct SonioxOnThePhone {
    private let d = UserDefaults.standard

    private func withCloud(_ on: Bool, _ body: () async throws -> Void) async rethrows {
        let before = d.object(forKey: cloudAllowedKey)
        d.set(on, forKey: cloudAllowedKey)
        defer { d.set(before, forKey: cloudAllowedKey) }
        try await body()
    }

    private func recorder() -> Recorder {
        Recorder(testTranscribe: { _ in "from the phone" }, folder: FileManager.default.temporaryDirectory.appendingPathComponent("son-\(UUID().uuidString)"))
    }

    @Test func linesComeFromSonioxInOrderAndEverySampleIsSentOnce() async {
        await withCloud(true) {
            let socket = FakeSocket(answers: [said("Two benches.", 1), said("Agreed.", 2)])
            let r = recorder()
            r.testUse(SonioxStream(socket: socket))
            let sound = tone(3) + quiet(1) + tone(2) + quiet(1)
            for at in stride(from: 0, to: sound.count, by: 1365) { r.testHear(Array(sound[at..<min(at + 1365, sound.count)])) }
            await until { r.lines.count == 2 }
            #expect(r.lines.map(\.text) == ["Two benches.", "Agreed."])
            #expect(r.lines.map(\.speaker) == [1, 2])
            // Soniox refuses a key in the first message from 15 January 2027: it goes with the connection
            #expect(socket.sent.first?.contains("stt-rt-v6") == true)
            #expect(!socket.sent.contains { $0.contains("api_key") || $0.contains("made-up") })
            #expect(Array(socket.sent.dropFirst()).prefix(4) == ["audio", #"{"type":"finalize"}"#, "audio", #"{"type":"finalize"}"#])
            #expect(socket.samples <= sound.count && socket.samples > 5 * 16_000)
        }
    }

    @Test func theKeyGoesWithTheConnection() async throws {
        let server = try await Handshake()
        let connection = SonioxConnection(key: "made-up-key", address: server.address)
        await until { !server.request.isEmpty }
        let line = server.request.components(separatedBy: "\r\n").first { $0.lowercased().hasPrefix("sec-websocket-protocol:") }
        #expect(line?.contains("soniox-api-key, made-up-key") == true)
        #expect(server.request.hasPrefix("GET / "), "and never in the address")
        connection.close()
        #expect(SonioxConnection.protocols(key: "two words") == ["soniox-api-key"])
        #expect(SonioxConnection.protocols(key: "") == ["soniox-api-key"])
    }

    @Test func whenTheConnectionStopsThePhoneCarriesOn() async {
        await withCloud(true) {
            let socket = FakeSocket(answers: [said("Two benches.", 1)])
            let r = recorder()
            r.testUse(SonioxStream(socket: socket))
            r.testHear(tone(3) + quiet(1))
            await until { r.lines.count == 1 }
            socket.drop()
            await until { r.cloudNote?.contains("stopped") == true }
            r.testHear(tone(2) + quiet(1))
            await until { r.lines.count == 2 }
            #expect(r.lines.map(\.text) == ["Two benches.", "from the phone"])
            #expect(r.cloudNote?.contains("stopped") == true)
        }
    }

    @Test func aLineSonioxNeverAnswersIsTranscribedHere() async {
        await withCloud(true) {
            let r = recorder()
            r.testUse(SonioxStream(socket: FakeSocket(answers: []), patience: .milliseconds(200)))
            r.testHear(tone(3) + quiet(1))
            await until { !r.lines.isEmpty }
            #expect(r.lines.map(\.text) == ["from the phone"])
        }
    }

    @Test func turningCloudServicesOffStopsTheSoundAtOnce() async {
        let socket = FakeSocket(answers: [])
        let r = recorder()
        await withCloud(true) { r.testUse(SonioxStream(socket: socket)) }
        await withCloud(false) {
            r.testHear(tone(2))
            #expect(socket.samples == 0)
        }
    }

    @Test func everythingHasToBeOnBeforeAKeyIsUsed() async throws {
        let engine = d.object(forKey: transcriptionEngineKey), yes = d.object(forKey: sonioxAgreedKey)
        let account = sonioxAccount
        try Keychain.save("made-up-key", account: account)
        defer { Keychain.remove(account: account); d.set(engine, forKey: transcriptionEngineKey); d.set(yes, forKey: sonioxAgreedKey) }
        await withCloud(true) {
            d.set(sonioxEngine, forKey: transcriptionEngineKey)
            d.set(false, forKey: sonioxAgreedKey)
            #expect(activeSonioxKey() == nil, "not agreed")
            d.set(true, forKey: sonioxAgreedKey)
            #expect(activeSonioxKey() == "made-up-key")
            d.set("", forKey: transcriptionEngineKey)
            #expect(activeSonioxKey() == nil, "not chosen")
            d.set(sonioxEngine, forKey: transcriptionEngineKey)
        }
        await withCloud(false) { #expect(activeSonioxKey() == nil, "cloud services off") }
    }
}
