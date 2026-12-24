// Live transcription with Soniox (desktop plan Q3, on the iPhone by the owner's request of
// 2026-12-16). Off until cloud services are on, Soniox is chosen, the person has agreed to send
// sound to it by name, and a key is saved. The sound of what is being said streams over one
// connection per recording; words come back as they are recognized, with a speaker number. If
// Soniox stops, the rest is transcribed on the device, so a meeting is never lost.

import Foundation
import RecordingKit
import SwiftUI

let transcriptionEngineKey = "transcriptionEngine"
let sonioxEngine = "soniox"
let sonioxAgreedKey = "agreedToSend.soniox"
let sonioxAccount = "soniox"

let sonioxConfirmation = here("While you record, Chatterleaf will send the sound of the meeting to Soniox, with your key, to turn it into text. Transcription is then no longer done only on this iPhone. Soniox says it does not store live audio or its text, or train on them. Its own terms and privacy policy apply, and it may charge you. Make sure the people you record are fine with this. You can turn it off at any time.")

/// The key, only when everything that has to be on is on: cloud services, Soniox, and the person's yes.
func activeSonioxKey() -> String? {
    let d = UserDefaults.standard
    guard cloudAllowed(), d.string(forKey: transcriptionEngineKey) == sonioxEngine, d.bool(forKey: sonioxAgreedKey) else { return nil }
    return Keychain.read(account: sonioxAccount)
}

/// The connection, so tests can stand in for it
protocol SonioxSocket: AnyObject, Sendable {
    func send(_ message: URLSessionWebSocketTask.Message, done: @escaping @Sendable (Bool) -> Void)
    func receive() async throws -> String
    func close()
}

final class SonioxConnection: SonioxSocket {
    private let task: URLSessionWebSocketTask

    /// The key goes with the connection, in its list of protocols. Soniox refuses a key sent in the
    /// first message from 15 January 2027. (iOS keeps the Authorization header for itself.)
    init(key: String, address: URL = URL(string: "wss://stt-rt.soniox.com/transcribe-websocket")!) {
        // net: cloud: streams speech to Soniox for live transcription; cloud switch on, Soniox chosen and agreed to
        task = URLSession(configuration: .ephemeral).webSocketTask(with: address, protocols: Self.protocols(key: key))
        task.resume()
    }

    /// A key with a character no connection can carry is left out: Soniox then refuses the stream,
    /// and the recording goes on with the device's own transcription, as with any wrong key
    static func protocols(key: String) -> [String] {
        let marks = "!#$%&'*+-.^_`|~"
        let fits = !key.isEmpty && key.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || marks.contains($0)) }
        return ["soniox-api-key"] + (fits ? [key] : [])
    }

    func send(_ message: URLSessionWebSocketTask.Message, done: @escaping @Sendable (Bool) -> Void) {
        task.send(message) { done($0 == nil) }
    }

    func receive() async throws -> String {
        switch try await task.receive() {
        case let .string(text): text
        case let .data(data): String(decoding: data, as: UTF8.self)
        @unknown default: ""
        }
    }

    func close() { task.cancel(with: .normalClosure, reason: nil) }
}

struct SonioxStopped: Error {}

/// One recording's stream. Everything is sent in the order it is called, so the nth "finalize"
/// answers the nth line: `close` gives that number and `line` waits for its words.
@MainActor
final class SonioxStream {
    private let socket: any SonioxSocket
    private let patience: Duration
    private var tokens = SonioxTokens()
    private var lines: [SonioxLine] = []
    private var tickets = 0
    /// Samples of the open line already sent
    private(set) var sent = 0
    private var lastSent = Date()
    private var reader: Task<Void, Never>?
    private(set) var stopped = false
    /// The words of the open line as Soniox hears them
    var onWords: (String) -> Void = { _ in }
    var onStop: () -> Void = {}

    init(socket: any SonioxSocket, patience: Duration = .seconds(10)) {
        self.socket = socket
        self.patience = patience
        let config: [String: Any] = [
            "model": "stt-rt-v6", "audio_format": "pcm_s16le", "sample_rate": PauseSegmenter.sampleRate,
            "num_channels": 1, "enable_speaker_diarization": true,
        ]
        send(.string(String(decoding: (try? JSONSerialization.data(withJSONObject: config)) ?? Data(), as: UTF8.self)))
        reader = Task { [weak self, socket] in
            while !Task.isCancelled {
                guard let text = try? await socket.receive() else { break }
                guard let self, let reply = try? JSONDecoder().decode(SonioxReply.self, from: Data(text.utf8)) else { continue }
                if reply.failed {
                    // The code only: a reply could name words of the meeting
                    transcriptionLog.error("Soniox refused the stream (\(reply.error_code ?? 0, privacy: .public))")
                    break
                }
                self.lines += self.tokens.apply(reply.tokens ?? [])
                self.onWords(self.tokens.preview)
            }
            self?.stop()
        }
    }

    private func send(_ message: URLSessionWebSocketTask.Message) {
        lastSent = Date()
        socket.send(message) { ok in if !ok { Task { @MainActor [weak self] in self?.stop() } } }
    }

    /// More of the line being spoken: the samples after the ones already sent
    func hear(_ more: [Float]) {
        guard !stopped else { return }
        guard cloudAllowed() else { return stop() }
        if !more.isEmpty {
            send(.data(pcm16(more)))
            sent += more.count
        } else if Date().timeIntervalSince(lastSent) > 8 {
            keepAlive()
        }
    }

    /// Soniox ends a stream after 20 s with nothing sent
    func keepAlive() {
        guard !stopped, Date().timeIntervalSince(lastSent) > 8 else { return }
        send(.string(#"{"type":"keepalive"}"#))
    }

    /// The line ended: sends what is left of it and asks for its final words. Nil once stopped.
    func close(_ piece: AudioPiece) -> Int? {
        hear(sent < piece.samples.count ? Array(piece.samples[sent...]) : [])
        sent = 0
        guard !stopped else { return nil }
        send(.string(#"{"type":"finalize"}"#))
        defer { tickets += 1 }
        return tickets
    }

    func line(_ ticket: Int) async throws -> SonioxLine {
        let start = ContinuousClock.now
        while ticket >= lines.count {
            if stopped { throw SonioxStopped() }
            if ContinuousClock.now - start > patience {
                stop()
                throw SonioxStopped()
            }
            try await Task.sleep(for: .milliseconds(40))
        }
        return lines[ticket]
    }

    /// The recording is over and every line is in.
    func finish() {
        onStop = {}
        if !stopped { socket.send(.string("")) { _ in } }
        stop()
    }

    private func stop() {
        guard !stopped else { return }
        stopped = true
        reader?.cancel()
        socket.close()
        onWords("")
        onStop()
    }
}

// ===== Settings =====

/// "Transcription" in Settings: on this device, or Soniox with the person's own key.
struct TranscriptionSection: View {
    @Binding var askCellular: Bool
    @AppStorage(cloudAllowedKey) private var allowed = false
    @AppStorage(transcriptionEngineKey) private var engine = ""
    @AppStorage(sonioxAgreedKey) private var agreed = false
    @State private var asking = false
    @State private var keyText = ""
    @FocusState private var typing: Bool
    @State private var hasKey = Keychain.read(account: sonioxAccount) != nil
    @State private var keyProblem: String?
    @Environment(\.openURL) private var openURL

    var body: some View {
        Section {
            Picker("Transcribe with", selection: $engine) {
                Text(here("This iPhone")).tag("")
                Text("Soniox, sends audio").tag(sonioxEngine)
            }
            // On this row, which is always here: on the section, choosing Soniox changes its rows and the question is lost
            .onChange(of: engine) { askIfNeeded() }
            .onChange(of: allowed) { askIfNeeded() }
            .alert("Send audio to Soniox?", isPresented: $asking) {
                Button("Don't allow", role: .cancel) { engine = "" }
                Button("Allow") { agreed = true }
            } message: { Text(sonioxConfirmation) }
            if engine == sonioxEngine {
                if !allowed {
                    Text(here("Soniox needs \"Allow sending data to cloud services\" in Settings. Until it is on, this iPhone transcribes.")).font(.footnote).foregroundStyle(Theme.warning)
                } else if !agreed {
                    Button("Allow sending audio to Soniox") { asking = true }
                    Text(here("Until you allow it, this iPhone transcribes.")).font(.footnote).foregroundStyle(Theme.warning)
                } else {
                    Button("Stop sending audio to Soniox", role: .destructive) { agreed = false; engine = "" }
                }
                key
                Link("Soniox's privacy policy", destination: URL(string: "https://soniox.com/policies/privacy-policy")!)
            }
            ModelRow(askCellular: $askCellular)
        } header: {
            Text("Transcription")
        } footer: {
            Text(footer)
        }
    }

    private func askIfNeeded() { if allowed, engine == sonioxEngine, !agreed { asking = true } }

    private var footer: String {
        guard engine == sonioxEngine, allowed, agreed else { return here("Your recordings are turned into text on this iPhone.") }
        if !hasKey { return here("Add your Soniox key. Until then this iPhone transcribes.") }
        return here("The sound of new recordings is sent to Soniox as you record, about $0.12 an hour. It tells speakers apart. If the connection stops, this iPhone carries on. Recordings you import are transcribed on this iPhone.")
    }

    @ViewBuilder private var key: some View {
        SecureField(hasKey ? "A key is saved. Type a new one to replace it" : "Paste your Soniox API key", text: $keyText)
            .textContentType(nil).autocorrectionDisabled().textInputAutocapitalization(.never)
            .focused($typing).accessibilityLabel("Soniox API key").disabled(!allowed)
        HStack {
            Button("Save Soniox key") {
                typing = false
                do {
                    try Keychain.save(keyText, account: sonioxAccount)
                    (keyText, hasKey, keyProblem) = ("", true, nil)
                } catch { keyProblem = error.localizedDescription }
            }
            .disabled(!allowed || keyText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty).buttonStyle(.borderless)
            Spacer()
            if hasKey {
                Button("Remove Soniox key", role: .destructive) { Keychain.remove(account: sonioxAccount); hasKey = false }.buttonStyle(.borderless)
            } else {
                Button("Get a Soniox key") { openURL(URL(string: "https://console.soniox.com")!) }.buttonStyle(.borderless)
            }
        }
        if let keyProblem { Text(keyProblem).font(.footnote).foregroundStyle(Theme.warning) }
        Text(here("Kept in this iPhone's Keychain only, never shown again.")).font(.footnote).foregroundStyle(Theme.inkMuted)
    }
}
