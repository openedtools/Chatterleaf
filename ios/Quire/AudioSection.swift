// A meeting's audio on the phone (spec F-RET-8, 9; plan PI15, PI16): its status in words, "Keep
// this one" and "Delete audio now" for the phone's own meetings, and playback while the audio is
// kept. Desktop meetings show their status only (read-only, F-IOS-VAULT-4).

import AVFoundation
import Observation
import RecordingKit
import SwiftUI
import VaultKit

/// "Audio kept until 9 Nov", "Audio deleted on 8 Nov", "No audio saved" (F-RET-9). While this
/// iPhone still holds the file (waiting for the vault, paused, or a deletion to retry), it says
/// "deletion pending" rather than claiming it is gone (F-RET-6).
func audioStatusText(_ note: Note, now: Date = Date(), fileStillHere: Bool = false) -> String {
    let day = Date.FormatStyle(date: .abbreviated, time: .omitted)
    let status = audioStatus(note.audio, ended: note.ended, now: now)
    switch status {
    case .expired, .deleted: if fileStillHere { return "Audio deletion pending" }
    default: break
    }
    switch status {
    case .none: return "No audio saved"
    case let .kept(until): return until.map { "Audio kept until \($0.formatted(day))" } ?? "Audio kept"
    case let .expired(at): return "Audio deleted on \(at.formatted(day))"
    case let .deleted(at): return at.map { "Audio deleted on \($0.formatted(day))" } ?? "Audio deleted"
    }
}

/// "45 sec", "2 min"
func roughLength(_ seconds: Double) -> String { seconds < 55 ? "\(max(5, Int((seconds / 5).rounded()) * 5)) sec" : "\(max(1, Int((seconds / 60).rounded()))) min" }

@MainActor
@Observable
final class AudioPlayback {
    private var player: AVAudioPlayer?
    private var timer: Task<Void, Never>?
    private(set) var playing = false
    private(set) var duration: Double = 0
    var position: Double = 0
    /// The short version's moments, while only those play
    private(set) var moments: [Moment] = []
    var short: Bool { !moments.isEmpty }
    /// The moment being heard, or the next one
    var moment: Int? { if !short { nil } else { switch momentStep(moments, at: position) { case let .playing(i), let .skip(i): i; case .over: nil } } }
    var rate: Float = 1 {
        didSet { player?.rate = rate }
    }

    init(url: URL) {
        player = try? AVAudioPlayer(contentsOf: url)
        player?.enableRate = true
        // The player only guesses the length of an .aac file, and can be far off
        let counted = audioLength(url)
        duration = counted > 0 ? counted : player?.duration ?? 0
    }

    var available: Bool { player != nil }
    /// Play was tapped during a recording
    var refused = false

    func toggle() {
        guard let player else { return }
        if playing {
            player.pause()
            playing = false
            timer?.cancel()
        } else {
            // Playing takes the microphone from a recording going on
            guard !Recorder.busy else {
                refused = true
                return
            }
            if short { stayInMoments() }
            try? AVAudioSession.sharedInstance().setCategory(.playback)
            try? AVAudioSession.sharedInstance().setActive(true)
            refused = false
            player.rate = rate
            player.play()
            playing = true
            timer = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(250))
                    guard let self, let player = self.player else { return }
                    self.position = player.currentTime
                    if !player.isPlaying {
                        self.playing = false
                        if self.short { self.stayInMoments() }
                        return
                    }
                    if self.short, self.stayInMoments() == .over {
                        player.pause()
                        self.playing = false
                        return
                    }
                }
            }
        }
    }

    func seek(to seconds: Double) {
        player?.currentTime = seconds
        position = seconds
    }

    /// Moves on to the next moment when this one is over; after the last, back to the first
    @discardableResult private func stayInMoments() -> MomentStep {
        let step = momentStep(moments, at: position)
        switch step {
        case .playing: break
        case let .skip(i): seek(to: moments[i].from)
        case .over: if let first = moments.first { seek(to: first.from) }
        }
        return step
    }

    func playShort(_ moments: [Moment]) {
        guard let first = moments.first else { return }
        self.moments = moments
        seek(to: first.from)
        if !playing { toggle() }
    }

    /// The whole meeting again, from where it is
    func leaveShort() { moments = [] }

    /// Somewhere the person chose: the whole meeting plays on from there
    func go(to seconds: Double) {
        leaveShort()
        seek(to: seconds)
    }

    func stop() {
        player?.stop()
        playing = false
        timer?.cancel()
    }
}

struct AudioSection: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    let meeting: VaultMeeting
    private var note: Note { meeting.note }
    /// Within the audio there is: a bookmark past its end has nowhere to go
    private func bookmarks(_ playback: AudioPlayback) -> [Double] {
        bookmarkTimes(in: bodySections(note.body).notes).filter { $0 <= playback.duration }
    }
    /// One line, as in the desktop's transcript pane: the iPad's
    var compact = false
    @State private var confirmDelete = false
    @State private var playback: AudioPlayback?
    @State private var saved: SavedAudio?
    @State private var moments: [Moment] = []
    @Environment(\.dynamicTypeSize) private var textSize

    /// This iPhone's copy: `.aac` from I5 on, `.m4a` for recordings made before
    private var localAudio: URL? {
        [RecordingAudio.fileExtension, "m4a"].lazy.map { localVaultFolder().appendingPathComponent("\(note.id).\($0)") }
            .first { FileManager.default.fileExists(atPath: $0.path) }
    }

    @ViewBuilder private func waits(_ playback: AudioPlayback) -> some View {
        if playback.refused { Text("Playing waits until the recording is over.").font(.footnote).foregroundStyle(Theme.inkMuted) }
    }

    var body: some View {
        let status = audioStatus(note.audio, ended: note.ended, now: Date())
        let mine = housekeeper.isPhoneMeeting(note)
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label(audioStatusText(note, fileStillHere: localAudio != nil), systemImage: "waveform").font(.subheadline).foregroundStyle(Theme.inkMuted)
                if compact, mine, case let .kept(until) = status {
                    Menu {
                        if until != nil { Button("Keep this one", systemImage: "pin", action: keep) }
                        Button("Delete audio now", systemImage: "trash", role: .destructive) { confirmDelete = true }
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 44, height: 36).contentShape(.rect)
                    }
                    .tint(Theme.ink).accessibilityLabel("Audio options")
                }
            }
            if case let .kept(until) = status, mine, compact {
                if let playback, playback.available {
                    // On one line only while its words are small enough to share it
                    if textSize.isAccessibilitySize { player(playback) } else { line(playback) }
                    jumps(playback)
                    shortVersion(playback)
                    waits(playback)
                }
            } else if case let .kept(until) = status, mine {
                if let playback, playback.available {
                    player(playback)
                    jumps(playback)
                    shortVersion(playback)
                    waits(playback)
                }
                HStack(spacing: 12) {
                    if until != nil {
                        Button("Keep this one", action: keep)
                    }
                    Button("Delete audio now", role: .destructive) { confirmDelete = true }
                }
                .buttonStyle(.bordered)
                .font(.subheadline)
            }
            if mine, let saved, !isThoughts(note), !(meeting.segments ?? []).isEmpty {
                DetectSpeakersButton(meeting: meeting, audio: saved).font(.subheadline).tint(Theme.accentStrong)
            }
            if mine, let saved { TranscribeAgainButton(audio: saved, meeting: vault.meeting(note.id)).font(.subheadline).tint(Theme.accentStrong) }
        }
        .onAppear {
            if playback == nil, let url = localAudio, case .kept = status { playback = AudioPlayback(url: url) }
        }
        .task(id: note.id) {
            let id = note.id
            saved = await Task.detached { savedAudio(in: localVaultFolder()).first { $0.meetingID == id && !$0.isPart } }.value
        }
        .task(id: MomentsKey(id: note.id, rev: note.rev, lines: meeting.segments?.count ?? 0, length: playback?.duration ?? 0)) { await findMoments() }
        .onDisappear { playback?.stop() }
        .confirmationDialog("Delete the audio of this meeting?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete audio", role: .destructive) {
                playback?.stop()
                playback = nil
                saved = nil
                Task { await housekeeper.change(note.id, vault: vault) { deleteAudioNow(&$0, now: Date(), deviceID: phoneDeviceID()) } }
            }
        } message: {
            Text("The transcript and notes stay. iCloud's Recently Deleted and backups are outside Chatterleaf's control.")
        }
    }

    /// What the short version depends on
    private struct MomentsKey: Equatable { let id: String, rev: Int64, lines: Int, length: Double }

    /// Every line is compared with the summary, so away from the screen's own work
    private func findMoments() async {
        guard let playback, playback.available, let lines = meeting.segments, let end = lines.map(\.end).max() else { return moments = [] }
        let (length, summary) = (playback.duration, bodySections(note.body).summary)
        // Audio that stops well before the transcript does is not all there
        guard !isThoughts(note), length > end - 5 else { return moments = [] }
        let names = Dictionary(note.speakers.filter { $0.person != nil }.map { ($0.slot, vault.speakerName($0.slot, in: note)) }, uniquingKeysWith: { a, _ in a })
        let found = await Task.detached { RecordingKit.shortVersion(segments: lines, summary: summary, speakers: names, length: length) }.value
        guard !Task.isCancelled else { return }
        moments = isShort(found, length: length) ? found : []
        // Written again meanwhile: these are not the moments playing
        if playback.short, playback.moments != moments { playback.leaveShort() }
    }

    /// The button, and while it plays, what the summary says about the moment being heard
    @ViewBuilder private func shortVersion(_ playback: AudioPlayback) -> some View {
        if !moments.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                Button { if playback.short { playback.leaveShort() } else { playback.playShort(moments) } } label: {
                    Label(playback.short ? "Play the whole meeting" : "Short version, \(roughLength(momentsLength(moments)))", systemImage: playback.short ? "waveform" : "scissors")
                        .font(.subheadline.weight(.medium)).fixedSize(horizontal: false, vertical: true).padding(.horizontal, 14).padding(.vertical, 6).frame(minHeight: 44)
                        .foregroundStyle(Theme.accentStrong).background(Theme.accentTint, in: .capsule).contentShape(.capsule)
                }
                .buttonStyle(.plain)
                .accessibilityHint(playback.short ? "" : "Plays only what the summary is about")
                if let i = playback.moment, i < playback.moments.count {
                    // At the largest text sizes the buttons go under the words, not beside them
                    let layout = textSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(alignment: .top, spacing: 4))
                    layout {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Moment \(i + 1) of \(playback.moments.count)").font(.caption).foregroundStyle(Theme.inkMuted)
                            ForEach(playback.moments[i].says, id: \.self) { Text($0).font(.subheadline).foregroundStyle(Theme.ink) }
                        }
                        .accessibilityElement(children: .combine)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        HStack(spacing: textSize.isAccessibilitySize ? 24 : 4) {
                            step("backward.end.fill", "Previous moment", playback, to: i - 1)
                            step("forward.end.fill", "Next moment", playback, to: i + 1)
                        }
                    }
                    .padding(12)
                    .background(Theme.surface, in: .rect(cornerRadius: 12)).overlay(RoundedRectangle(cornerRadius: 12).stroke(Theme.line))
                }
            }
        }
    }

    private func step(_ symbol: String, _ label: String, _ playback: AudioPlayback, to i: Int) -> some View {
        Button { playback.seek(to: playback.moments[i].from) } label: { Image(systemName: symbol).dynamicTypeSize(...DynamicTypeSize.accessibility1).frame(width: 44, height: 44).contentShape(.rect) }
            .tint(Theme.accentStrong).disabled(!playback.moments.indices.contains(i)).accessibilityLabel(label)
    }

    @ViewBuilder private func jumps(_ playback: AudioPlayback) -> some View {
        let times = bookmarks(playback)
        if !times.isEmpty { BookmarkJumps(times: times) { playback.go(to: $0) } }
    }

    private func keep() {
        Task { await housekeeper.change(note.id, vault: vault) { keepAudio(&$0, now: Date(), deviceID: phoneDeviceID()) } }
    }

    /// The player on one line
    private func line(_ playback: AudioPlayback) -> some View {
        HStack(spacing: 8) {
            Button { playback.toggle() } label: { Image(systemName: playback.playing ? "pause.fill" : "play.fill").frame(width: 44, height: 44).contentShape(.rect) }
                .accessibilityLabel(playback.playing ? "Pause" : "Play")
            Slider(value: Binding(get: { playback.position }, set: { playback.go(to: $0) }), in: 0...max(playback.duration, 1))
                .tint(Theme.accent).accessibilityLabel("Position").accessibilityValue(clock(playback.position))
                .overlay(alignment: .bottom) { BookmarkTicks(times: bookmarks(playback), duration: playback.duration) }
            Text("\(clock(playback.position)) / \(clock(playback.duration))").font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted).fixedSize()
            Menu {
                ForEach([Float(1), 1.25, 1.5, 2], id: \.self) { r in Button("\(r.formatted())×") { playback.rate = r } }
            } label: {
                Text("\(playback.rate.formatted())×").font(.caption.weight(.medium)).frame(minWidth: 40, minHeight: 44)
            }
            .accessibilityLabel("Speed")
        }
        .tint(Theme.ink)
    }

    /// The concept's player: the scrubber with its times, then speed, a large play button and back 15 seconds
    private func player(_ playback: AudioPlayback) -> some View {
        VStack(spacing: 10) {
            Slider(value: Binding(get: { playback.position }, set: { playback.go(to: $0) }), in: 0...max(playback.duration, 1))
                .tint(Theme.accent)
                .accessibilityLabel("Position")
                .accessibilityValue(clock(playback.position))
                .overlay(alignment: .bottom) { BookmarkTicks(times: bookmarks(playback), duration: playback.duration) }
            HStack {
                Text(clock(playback.position))
                Spacer()
                Text(clock(playback.duration))
            }
            .font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
            HStack {
                Menu {
                    ForEach([Float(1), 1.25, 1.5, 2], id: \.self) { r in Button("\(r.formatted())×") { playback.rate = r } }
                } label: {
                    Text("\(playback.rate.formatted(.number.precision(.fractionLength(1))))×").font(.subheadline.weight(.medium))
                        .fixedSize().padding(.horizontal, 10).frame(minWidth: 56, minHeight: 44).background(Theme.surface, in: Capsule())
                }
                .accessibilityLabel("Speed")
                Spacer()
                Button { playback.toggle() } label: {
                    Image(systemName: playback.playing ? "pause.fill" : "play.fill").font(.title2)
                        .frame(width: 66, height: 66)
                        .background(Theme.surface, in: Circle())
                        .overlay(Circle().stroke(Theme.line))
                }
                .accessibilityLabel(playback.playing ? "Pause" : "Play")
                Spacer()
                Button { playback.go(to: max(0, playback.position - 15)) } label: {
                    Image(systemName: "gobackward.15").font(.title3).frame(width: 56, height: 44)
                }
                .accessibilityLabel("Back 15 seconds")
            }
        }
        .tint(Theme.ink)
        .padding(.vertical, 6)
    }
}
