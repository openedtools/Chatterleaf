// The recording screen from the concept (plan I2): title and folder, a level waveform, the
// timer, pause, stop and bookmark, the live transcript, and the consent reminder at the start.

import AVFAudio
import RecordingKit
import SwiftUI
import UniformTypeIdentifiers
import VaultKit

/// The desktop's reminder wording (spec F-CON-1 to F-CON-4), word for word.
let consentReminderText = """
Rules about recording and transcribing conversations differ by place, and some can apply even when no audio is saved. \
A good habit: tell everyone, get a clear yes, and follow your organization's policy. This is general guidance, not legal advice.
"""

let reminderKey = "show_recording_notification"

func reminderEnabled() -> Bool { UserDefaults.standard.object(forKey: reminderKey) as? Bool ?? true }

struct ConsentReminder: View {
    private var reminderText: some View {
        Text(consentReminderText).font(.footnote).foregroundStyle(Theme.inkMuted)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    @Binding var shown: Bool
    @State private var never = false
    @State private var readMore = false
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Tell people you're recording").font(.subheadline.weight(.semibold)).foregroundStyle(Theme.ink)
                Spacer()
                Button { shown = false } label: { Image(systemName: "xmark") }.accessibilityLabel("Close").tint(Theme.ink)
            }
            // As tall as the text needs; it scrolls only when large text would not fit
            ViewThatFits(in: .vertical) {
                reminderText
                ScrollView { reminderText }.frame(maxHeight: 320)
            }
            Toggle("Never show this again", isOn: $never).font(.footnote).tint(Theme.accentStrong)
            HStack {
                Button("Read more") { readMore = true }.font(.subheadline).tint(Theme.accentStrong)
                Spacer()
                Button("Got it") {
                    if never { UserDefaults.standard.set(false, forKey: reminderKey) }
                    shown = false
                }
                .foregroundStyle(Theme.onAccent).buttonStyle(.borderedProminent).tint(Theme.accentStrong)
            }
        }
        .padding(16)
        .background(Theme.paper, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.lineStrong))
        .padding(.horizontal, 16)
        .accessibilityElement(children: .contain)
        .sheet(isPresented: $readMore) { NavigationStack { ConsentGuideView() } }
    }
}

struct RecordingView: View {
    @Environment(ModelStore.self) private var models
    @Environment(VaultStore.self) private var vault
    @Environment(\.dismiss) private var dismiss
    @State var recorder: Recorder
    let transcriptOnly: Bool
    let folderID: String?
    /// A recording of your own thoughts (PN4): no reminder, since it is just you
    var thoughts = false
    /// Continue recording: the meeting this recording is added to (2026-12-01)
    var resume: VaultMeeting? = nil
    /// Whether this recording goes on after its screen closes (the window became wide on iPad)
    var stillLive: () -> Bool = { false }
    @State private var showReminder = reminderEnabled()
    @State private var jump: Int?

    /// Recording or paused: the bands move, the vine grows
    private var live: Bool { recorder.phase == .recording }
    private var going: Bool { recorder.phase == .recording || recorder.phase == .paused }
    /// The large time, growing with the person's text size
    @ScaledMetric(relativeTo: .largeTitle) private var timeSize: CGFloat = 50

    private enum Pane: Hashable { case transcript, notes }
    @State private var pane = Pane.transcript
    /// The keyboard is up for the notes: the words being written get the room
    @State private var typing = false
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        Group {
            // At the largest sizes the page scrolls, so every button can be reached
            if textSize.isAccessibilitySize { ScrollView { page(scrolls: true) } } else { page(scrolls: false) }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in typing = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in typing = false }
        .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
        .background(Theme.paper.ignoresSafeArea())
        .overlay(alignment: .bottom) {
            if showReminder { ConsentReminder(shown: $showReminder).padding(.bottom, 12) }
        }
        .task {
            if thoughts { showReminder = false }
            await recorder.start(
                title: thoughts ? defaultThoughtsTitle(Date()) : defaultRecordingTitle(Date()), transcriptOnly: transcriptOnly,
                modelDirectory: models.directory, retention: currentRetention(), folderID: folderID, kind: thoughts ? thoughtsKind : nil, resume: resume)
        }
        .onDisappear { if !stillLive() { recorder.cancel() } }
    }

    private var writing: Bool { typing && pane == .notes }

    /// The editor stays the same one while the page around it makes room: a new one would lose the cursor
    private func page(scrolls: Bool) -> some View {
        VStack(spacing: 0) {
            if !writing {
                // The paper scene, moving with the voice (plan PAD10)
                LeafLine(voice: recorder.voice, moving: live)
                    .frame(height: 118)
                    .overlay(alignment: .topLeading) { closeButton.padding(.leading, 14) }
            }
            VStack(spacing: 14) {
                if writing {
                    writingBar.padding(.top, 8)
                } else {
                    heading
                    time
                    if going { RecordingWith(recorder: recorder) }
                    controls
                    BookmarksMade(times: recorder.bookmarks)
                    PillTabs(selection: $pane, tabs: [(.transcript, "Transcript"), (.notes, "My notes")])
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if pane == .notes {
                    // The editor has its own margins
                    notes.frame(height: scrolls ? 420 : nil).padding(.horizontal, -20)
                } else {
                    transcript.frame(height: scrolls ? 420 : nil)
                    if let id = recorder.meetingID {
                        AskPanel(meetingID: id, lines: recorder.lines, notes: recorder.notesText, backlog: recorder.backlogSeconds, heatHeld: recorder.heatHeld) { seconds in
                            jump = recorder.lines.lastIndex { $0.start <= seconds + 0.5 }
                        }
                    }
                }
                if !writing {
                    messages
                    // The meeting's vine, a leaf a minute
                    GrowingVine(seconds: recorder.elapsed)
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 8)
        }
    }

    /// While writing, the line about saving steps aside, as on a short iPad page
    private var notes: some View { LiveNotes(recorder: recorder).environment(\.pageIsShort, writing) }

    /// While the keyboard is up: that it still records, for how long, and the way to stop or go back
    private var writingBar: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Circle().fill(live ? Theme.accent : Theme.sage).frame(width: 9, height: 9).accessibilityHidden(true)
                // At the largest sizes there is room for one of the two: the time while it records, and
                // that it is paused or saving when it does not
                let one = textSize.isAccessibilitySize
                if !one || !live { Text(state).font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink).lineLimit(1).minimumScaleFactor(0.6) }
                if !one || live {
                    Text(clock(recorder.elapsed)).font(.subheadline.monospacedDigit()).foregroundStyle(Theme.inkMuted).lineLimit(1).minimumScaleFactor(0.6)
                        .accessibilityLabel(one ? "\(state), \(clock(recorder.elapsed))" : "Recorded \(clock(recorder.elapsed))")
                }
                Spacer(minLength: 0)
                Button("Hide keyboard", systemImage: "keyboard.chevron.compact.down") {
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                }
                .labelStyle(.iconOnly).frame(width: 44, height: 44).tint(Theme.ink)
                Button { Task { await recorder.stop() } } label: { Label("Stop", systemImage: "stop.fill") }
                    .buttonStyle(PaperButtonStyle(filled: true)).disabled(!going)
                    // Whole, whatever else has to give
                    .fixedSize().layoutPriority(1)
            }
            .lineLimit(1)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            // What must not be missed while the page is out of sight
            if let note = recorder.interruptionNote { Text(here(note)).font(.footnote).foregroundStyle(Theme.warning).lineLimit(2) }
        }
    }

    private var time: some View {
        Text(clock(recorder.elapsed)).font(.system(size: timeSize, design: .serif).monospacedDigit()).foregroundStyle(Theme.ink)
            .lineLimit(1).minimumScaleFactor(0.5)
            .accessibilityLabel("Recorded \(clock(recorder.elapsed))")
    }

    @ViewBuilder private var messages: some View {
        if let note = recorder.cloudNote { Text(here(note)).font(.footnote).foregroundStyle(Theme.inkMuted) }
        if let note = recorder.interruptionNote { Text(here(note)).font(.footnote).foregroundStyle(Theme.warning) }
        if going, let behind = Recorder.catchingUpNote(backlogSeconds: recorder.backlogSeconds) {
            Label(behind, systemImage: "waveform").font(.footnote).foregroundStyle(Theme.inkMuted)
        }
        if let heat = recorder.heatNote {
            Label(recorder.phase == .finishing && recorder.minutesLeft > 0 ? here("\(heat) About \(recorder.minutesLeft) min left.") : here(heat), systemImage: "thermometer.medium")
                .font(.footnote).foregroundStyle(Theme.warning)
        }
    }

    private var closeButton: some View {
        Button {
            // Stopping saves; when nothing was recorded (it failed to start) it just closes
            if going {
                Task { await recorder.stop() }
            } else if recorder.phase != .finishing {
                recorder.cancel()
                dismiss()
            }
        } label: {
            Image(systemName: "xmark").font(.body.weight(.semibold)).foregroundStyle(Theme.ink)
                .frame(width: 40, height: 40)
                .background(Theme.paper.opacity(0.85), in: Circle())
        }
        .accessibilityLabel("Stop and close")
    }

    /// What is happening, in the page's serif, then the meeting and where it goes
    private var heading: some View {
        VStack(spacing: 4) {
            HStack(spacing: 10) {
                switch recorder.phase {
                case .recording: Circle().fill(Theme.accent).frame(width: 11, height: 11).accessibilityHidden(true)
                case .paused: Image(systemName: "pause.circle.fill").foregroundStyle(Theme.sage).accessibilityHidden(true)
                default: EmptyView()
                }
                Text(state).font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
            }
            Text(resume.map { "Continuing \u{201C}\($0.note.title)\u{201D}" } ?? "New Recording").font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink)
                .multilineTextAlignment(.center).lineLimit(2)
            Text(transcriptOnly ? "\(destination) · Transcript only" : destination).font(.footnote).foregroundStyle(Theme.inkMuted)
        }
    }

    private var state: String {
        switch recorder.phase {
        case .recording: "Recording"
        case .paused: "Paused"
        case .finishing: "Saving"
        case .failed: "Not recording"
        default: "Starting"
        }
    }

    /// Where the recording goes, like the concept's breadcrumb
    private var destination: String {
        let folder = vault.folders.first { $0.id == folderID }?.name
        guard vault.rootURL != nil else { return folder.map { here("On this iPhone") + " › \($0)" } ?? here("On this iPhone") }
        return folder ?? "Not in a folder"
    }

    /// Quiet paper buttons (plan PAD10)
    private var controls: some View {
        // As on the iPad: Stop gets a line of its own when the three do not fit on one
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) { pause; stop; BookmarkButton(recorder: recorder) }
            VStack(spacing: 10) {
                stop
                HStack(spacing: 12) { pause; BookmarkButton(recorder: recorder) }
            }
            VStack(spacing: 10) { stop; pause; BookmarkButton(recorder: recorder) }
        }
        .lineLimit(1)
        .disabled(!going)
    }

    private var pause: some View {
        Button {
            recorder.phase == .paused ? recorder.resume() : recorder.pause()
        } label: {
            Label(recorder.phase == .paused ? "Resume" : "Pause", systemImage: recorder.phase == .paused ? "play.fill" : "pause.fill")
        }
        .buttonStyle(PaperButtonStyle())
    }

    private var stop: some View {
        Button {
            Task { await recorder.stop() }
        } label: {
            Label("Stop", systemImage: "stop.fill")
        }
        .buttonStyle(PaperButtonStyle(filled: true))
    }

    private var transcript: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    if recorder.lines.isEmpty, recorder.hearing.isEmpty {
                        HStack(alignment: .top, spacing: 10) {
                            if recorder.phase == .recording || recorder.phase == .paused {
                                ListeningMark(moving: recorder.phase == .recording).frame(width: 44, height: 44)
                            }
                            Text(recorder.statusText).foregroundStyle(Theme.inkMuted)
                        }
                        MicrophoneButton(phase: recorder.phase)
                    }
                    // The newest few lines sit on torn notes; older ones fade to plain text (plan PAD10)
                    let notesFrom = max(0, recorder.lines.count - 3)
                    let marks = bookmarksByLine(recorder.bookmarks, in: recorder.lines)
                    ForEach(Array(recorder.lines.enumerated()), id: \.offset) { index, line in
                        Group {
                            if index >= notesFrom {
                                PaperNote(line: line, index: index, bookmarks: marks[index] ?? [], sure: recorder.sure[line.id])
                            } else {
                                HStack(alignment: .top, spacing: 8) {
                                    Text(clock(line.start)).font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                                    VStack(alignment: .leading, spacing: 4) {
                                        LineWords(text: line.text, sure: recorder.sure[line.id]).foregroundStyle(Theme.inkMuted)
                                        BookmarkMarks(times: marks[index] ?? [])
                                    }
                                }
                                .accessibilityElement(children: .combine)
                            }
                        }
                        .id(index)
                    }
                    if !recorder.hearing.isEmpty { Text(recorder.hearing).foregroundStyle(Theme.inkMuted).id("hearing") }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 4).padding(.horizontal, 2)
            }
            .scrollIndicators(.hidden)
            .onChange(of: recorder.lines.count, initial: true) { _, count in if count > 0 { proxy.scrollTo(count - 1, anchor: .bottom) } }
            .onChange(of: jump) { _, index in
                guard let index else { return }
                withAnimation { proxy.scrollTo(index, anchor: .center) }
                jump = nil
            }
        }
    }
}

/// After a recording could not start because the microphone is off for Chatterleaf: the way to turn it on.
struct MicrophoneButton: View {
    let phase: Recorder.Phase
    @Environment(\.openURL) private var openURL

    var body: some View {
        if case .failed = phase, AVAudioApplication.shared.recordPermission == .denied, let url = URL(string: UIApplication.openSettingsURLString) {
            Button("Open Settings") { openURL(url) }.foregroundStyle(Theme.onAccent).buttonStyle(.borderedProminent).tint(Theme.accentStrong)
        }
    }
}

extension Recorder {
    /// What the empty transcript says
    var statusText: String {
        switch phase {
        case let .failed(message): return message
        case .finishing: return "Finishing the transcript"
        default:
            if preparingModel {
                return "Getting ready to transcribe. The first time after an update this can take a few seconds. You are being recorded meanwhile, and your words appear once it is ready."
            }
            return Recorder.waitingForFirstLine(wordsWaiting: backlogSeconds > 0)
        }
    }
}

/// Starting a recording: the transcript-only choice, and the model download when it is missing.
struct RecordStartView: View {
    @Environment(ModelStore.self) private var models
    @Environment(VaultStore.self) private var vault
    /// The folder used last, as one-tap record uses (plan PN3)
    @State private var folderID: String? = UserDefaults.standard.string(forKey: lastFolderKey)
    @Environment(\.dismiss) private var dismiss
    @AppStorage("transcriptOnly") private var transcriptOnly = false
    var onStart: (Bool, String?) -> Void
    var onImport: (URL, Bool, String?) -> Void
    @State private var importing = false

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    // The first time, the one thing that has to happen comes first
                    if models.state != .ready {
                        Section { SpeechChoices() } header: { Text("Before your first recording") }
                    }
                    Section {
                        MicrophoneChoice()
                        LabeledContent("Voice Isolation") { VoiceIsolation() }
                    } footer: {
                        Text("Voice Isolation is Apple's setting that lifts voices out of the room; only you can turn it on. Choose it here and not in the microphone menu, where it does not always stay. AirPods and other headsets record at full quality where they can. Record my thoughts uses them whenever they are connected.")
                    }
                    Section {
                        Toggle("Transcript only: do not save audio", isOn: $transcriptOnly).tint(Theme.accentStrong)
                    } footer: {
                        Text("Transcript only saves no audio file. Whether you need people's consent depends on where you and they are, and it does not change with this setting.")
                    }
                    Section {
                        if vault.rootURL != nil || !vault.folders.isEmpty {
                            Picker("Save in", selection: $folderID) {
                                Text("Not in a folder").tag(String?.none)
                                ForEach(vault.folders, id: \.id) { Text($0.name).tag(Optional($0.id)) }
                            }
                        } else {
                            Text(here("On this iPhone")).foregroundStyle(Theme.ink)
                        }
                    } header: {
                        Text("Where")
                    } footer: {
                        Text(vault.rootURL != nil
                            ? "The meeting moves into your Chatterleaf folder when it ends. " + (transcriptOnly ? "" : "\(retentionSentence(currentRetention())) Change this in Settings.")
                            : here("Your meetings stay on this iPhone. ") + (transcriptOnly ? "" : "\(retentionSentence(currentRetention())) Change this in Settings."))
                    }
                    if models.state == .ready {
                        Section("Transcription") {
                            NavigationLink { SpeechModelPage() } label: { LabeledContent("Speech model", value: speechInUse(models)) }
                        }
                    }
                    Section {
                        Button("Import a recording") { importing = true }.disabled(models.state != .ready)
                    } footer: {
                        Text((activeSonioxKey() == nil ? here("Recording and transcription happen on this iPhone.") : "The sound is sent to Soniox to be transcribed.") + " Tell everyone you're recording and get a clear yes first.")
                    }
                }
                .listRowBackground(Theme.surface)
            }
            // Always in sight: on an iPad the sheet is shorter than its options
            .safeAreaInset(edge: .bottom, spacing: 0) {
                Button {
                    onStart(transcriptOnly, folderID)
                    dismiss()
                } label: {
                    Text("Start recording").fontWeight(.semibold).foregroundStyle(Theme.onAccent).frame(maxWidth: .infinity, minHeight: 34)
                }
                .buttonStyle(.borderedProminent).tint(Theme.accentStrong)
                .disabled(models.state != .ready)
                .padding(.horizontal, 20).padding(.vertical, 12)
                .background(Theme.paper)
                .overlay(alignment: .top) { Theme.line.frame(height: 1) }
            }
            .scrollContentBackground(.hidden).background(Theme.paper)
            .navigationTitle("Record")
            .onAppear {
                // A folder that has gone since is not offered
                if vault.state == .ready || vault.rootURL == nil, let id = folderID, !vault.folders.contains(where: { $0.id == id }) { folderID = nil }
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.audio]) { result in
                if case let .success(url) = result {
                    onImport(url, transcriptOnly, folderID)
                    dismiss()
                }
            }
        }
    }
}
