// A recording on iPad (spec-ipad.md IP6): the live transcript on the left in paper (PAD10), My notes
// on the right. The recording belongs to the root view, so other pages can be opened meanwhile.

import RecordingKit
import SwiftUI
import VaultKit

struct LivePage: View {
    private enum Pane: Hashable { case transcript, notes }

    @Environment(VaultStore.self) private var vault
    let live: LiveRecording
    @Bindable var workspace: Workspace
    /// Closes a recording that could not start
    var onClose: () -> Void
    @Environment(\.pageIsShort) private var short
    @Environment(\.dynamicTypeSize) private var textSize
    @State private var jump: Int?
    @State private var pane = Pane.transcript

    private var recorder: Recorder { live.recorder }
    private var running: Bool { recorder.phase == .recording || recorder.phase == .paused }

    var body: some View {
        GeometryReader { geo in
            if WorkspaceLayout.splits(geo.size.width, largeText: textSize.isAccessibilitySize) {
                SplitPanes(width: geo.size.width) { transcript } right: {
                    VStack(spacing: 0) {
                        if !short { heading }
                        notes
                    }
                }
            } else {
                VStack(spacing: 0) {
                    if !short { heading }
                    PillTabs(selection: $pane, tabs: [(.transcript, "Transcript"), (.notes, "My notes")])
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.bottom, 8)
                    if pane == .transcript { transcript } else { notes }
                }
            }
        }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(live.resume.map(\.note.title) ?? (live.thoughts ? "My thoughts" : "New recording")).font(.serifTitle(28)).foregroundStyle(Theme.ink)
                .lineLimit(2).accessibilityAddTraits(.isHeader)
            Text(live.transcriptOnly ? "\(destination) · Transcript only" : destination).font(.subheadline).foregroundStyle(Theme.inkMuted)
        }
        .frame(maxWidth: 760, alignment: .leading)
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24).padding(.top, 18).padding(.bottom, 10)
    }

    private var destination: String {
        let folder = vault.folders.first { $0.id == live.folderID }?.name
        guard vault.rootURL != nil else { return folder.map { here("On this iPhone") + " › \($0)" } ?? here("On this iPhone") }
        return folder ?? "Not in a folder"
    }

    private var notes: some View {
        VStack(spacing: 0) {
            LiveNotes(recorder: recorder)
            if let id = recorder.meetingID {
                AskBar {
                    AskPanel(meetingID: id, lines: recorder.lines, notes: recorder.notesText, backlog: recorder.backlogSeconds, heatHeld: recorder.heatHeld, startsOpen: true, onJump: { seconds in
                        pane = .transcript
                        jump = recorder.lines.lastIndex { $0.start <= seconds + 0.5 }
                    })
                }
            }
        }
    }

    // ===== Left =====

    private var status: String {
        switch recorder.phase {
        case .recording: "Recording"
        case .paused: "Paused"
        case .finishing, .done: "Finishing"
        case .failed: "Not recording"
        case .idle: "Getting ready"
        }
    }

    @ScaledMetric(relativeTo: .largeTitle) private var timeSize: CGFloat = 46

    /// The same paper as the iPhone's recording screen (plan PAD10): bands that move with the
    /// voice, a serif status and time, paper buttons, notes for the newest lines, a growing vine
    private var transcript: some View {
        VStack(spacing: 12) {
            if !short { LeafLine(voice: recorder.voice, moving: recorder.phase == .recording, leafSize: 92).frame(height: 104) }
            VStack(spacing: 12) {
                // An iPad held upright has a narrow column: the time then goes under the word
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: 14) {
                        phaseWord
                        time
                    }
                    VStack(spacing: 2) {
                        phaseWord
                        time
                    }
                }
                .lineLimit(1)
                if !short, recorder.phase == .recording || recorder.phase == .paused { RecordingWith(transcribedBy: recorder.transcribedBy, onPicked: recorder.microphonePicked) }
                controls
                BookmarksMade(times: recorder.bookmarks)
                lines
                messages
                if !short { GrowingVine(seconds: recorder.elapsed).frame(maxWidth: 720) }
            }
            .padding(.horizontal, 18).padding(.bottom, short ? 8 : 16)
        }
        .padding(.top, short ? 12 : 0)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
        .overlay(alignment: .bottom) {
            if workspace.reminderShown { ConsentReminder(shown: $workspace.reminderShown).padding(.bottom, 12) }
        }
    }

    private var phaseWord: some View {
        HStack(alignment: .firstTextBaseline, spacing: 14) {
            switch recorder.phase {
            case .recording: Circle().fill(Theme.accent).frame(width: 10, height: 10).accessibilityHidden(true)
            case .paused: Image(systemName: "pause.circle.fill").foregroundStyle(Theme.sage).accessibilityHidden(true)
            default: EmptyView()
            }
            Text(status).font(.serif(.title)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
        }
    }

    private var time: some View {
        Text(clock(recorder.elapsed)).font(.system(size: short ? timeSize * 0.6 : timeSize, design: .serif).monospacedDigit()).foregroundStyle(Theme.ink)
            .accessibilityLabel("Recorded \(clock(recorder.elapsed))")
    }

    @ViewBuilder private var messages: some View {
        if let note = recorder.cloudNote { Text(here(note)).font(.footnote).foregroundStyle(Theme.inkMuted) }
        if let note = recorder.interruptionNote { Text(here(note)).font(.footnote).foregroundStyle(Theme.warning) }
        if running, let behind = Recorder.catchingUpNote(backlogSeconds: recorder.backlogSeconds) {
            Label(behind, systemImage: "waveform").font(.footnote).foregroundStyle(Theme.inkMuted)
        }
        if let heat = recorder.heatNote {
            Label(recorder.phase == .finishing && recorder.minutesLeft > 0 ? here("\(heat) About \(recorder.minutesLeft) min left.") : here(heat), systemImage: "thermometer.medium")
                .font(.footnote).foregroundStyle(Theme.warning)
        }
    }

    private var lines: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if recorder.lines.isEmpty, recorder.hearing.isEmpty {
                        HStack(alignment: .top, spacing: 10) {
                            if recorder.phase == .recording || recorder.phase == .paused {
                                ListeningMark(moving: recorder.phase == .recording).frame(width: 44, height: 44)
                            }
                            Text(recorder.statusText).foregroundStyle(Theme.inkMuted)
                        }
                        MicrophoneButton(phase: recorder.phase)
                    }
                    // The newest few lines on torn notes, older ones plain and quieter (plan PAD10)
                    let notesFrom = max(0, recorder.lines.count - 3)
                    let marks = bookmarksByLine(recorder.bookmarks, in: recorder.lines)
                    ForEach(Array(recorder.lines.enumerated()), id: \.offset) { index, line in
                        Group {
                            if index >= notesFrom {
                                PaperNote(line: line, index: index, bookmarks: marks[index] ?? [], sure: recorder.sure[line.id])
                            } else {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text("[\(clock(line.start))]").font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                                    LineWords(text: line.text, sure: recorder.sure[line.id]).foregroundStyle(Theme.inkMuted).lineSpacing(4)
                                    BookmarkMarks(times: marks[index] ?? [])
                                }
                                .accessibilityElement(children: .combine)
                            }
                        }
                        .id(index)
                    }
                    if !recorder.hearing.isEmpty { Text(recorder.hearing).foregroundStyle(Theme.inkMuted).id("hearing") }
                }
                .frame(maxWidth: 720, alignment: .leading)
                .padding(.vertical, 4).padding(.horizontal, 2)
                .frame(maxWidth: .infinity)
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

    @ViewBuilder private var controls: some View {
        if case .failed = recorder.phase {
            Button("Close", action: onClose).foregroundStyle(Theme.onAccent).buttonStyle(.borderedProminent).tint(Theme.accentStrong)
        } else {
            // In a narrow column the pause button gives up its word, then Stop gets a line of its own
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) { pause(words: true); stop; bookmark }
                HStack(spacing: 12) { pause(words: false); stop; bookmark }
                VStack(spacing: 10) {
                    stop
                    HStack(spacing: 12) { pause(words: false); bookmark }
                }
            }
            .lineLimit(1)
            .disabled(!running)
        }
    }

    private func pause(words: Bool) -> some View {
        Button { recorder.phase == .paused ? recorder.resume() : recorder.pause() } label: {
            let label = Label(recorder.phase == .paused ? "Resume" : "Pause", systemImage: recorder.phase == .paused ? "play.fill" : "pause.fill")
            if words { label } else { label.labelStyle(.iconOnly) }
        }
        .buttonStyle(PaperButtonStyle())
    }

    private var stop: some View {
        Button { Task { await recorder.stop() } } label: { Label("Stop", systemImage: "stop.fill") }
            .buttonStyle(PaperButtonStyle(filled: true))
    }

    private var bookmark: some View {
        BookmarkButton(recorder: recorder)
    }
}

/// The editor on its own, so the page's many updates a second (the level, the clock) never
/// rebuild it under the person's cursor
private struct LiveNotes: View {
    @Bindable var recorder: Recorder
    var body: some View {
        // Once the last save is under way, typing would be lost
        NotesEditor(text: $recorder.notes).disabled(recorder.phase == .finishing || recorder.phase == .done)
    }
}
