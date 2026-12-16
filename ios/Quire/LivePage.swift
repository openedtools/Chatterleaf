// A recording on iPad (spec-ipad.md IP6): the live transcript on the left over the hills, My notes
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
    @State private var jump: Int?
    @State private var pane = Pane.transcript

    private var recorder: Recorder { live.recorder }
    private var running: Bool { recorder.phase == .recording || recorder.phase == .paused }

    var body: some View {
        GeometryReader { geo in
            if WorkspaceLayout.splits(geo.size.width) {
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

    private var transcript: some View {
        VStack(spacing: 14) {
            HStack(spacing: 12) {
                Circle().fill(recorder.phase == .recording ? Theme.danger : Theme.inkMuted).frame(width: 9, height: 9).accessibilityHidden(true)
                Text(status).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.ink)
                Text(clock(recorder.elapsed)).font(.serif(.title3).monospacedDigit()).foregroundStyle(Theme.ink)
                    .accessibilityLabel("Recorded \(clock(recorder.elapsed))")
            }
            .padding(.horizontal, 18).frame(minHeight: 46).background(Theme.surface, in: .rect(cornerRadius: 8))
            if !short { LevelBars(level: recorder.level).frame(minWidth: 0, maxWidth: .infinity).frame(height: 56).clipped().accessibilityHidden(true) }
            lines
            messages
            controls.padding(.bottom, short ? 8 : 22)
        }
        .padding(.top, 18).padding(.horizontal, 18)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // Down to the screen's real edge: the container reaches past the safe area, the hills sit at its foot
        .background {
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                RecordingHills()
            }
            .ignoresSafeArea(edges: .bottom)
        }
        .overlay(alignment: .bottom) {
            if workspace.reminderShown { ConsentReminder(shown: $workspace.reminderShown).padding(.bottom, 12) }
        }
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
                            if recorder.preparingModel { ProgressView() } else if recorder.phase == .recording || recorder.phase == .paused {
                                ListeningMark(moving: recorder.phase == .recording).frame(width: 44, height: 44)
                            }
                            Text(recorder.statusText).foregroundStyle(Theme.inkMuted)
                        }
                        MicrophoneButton(phase: recorder.phase)
                    }
                    ForEach(Array(recorder.lines.enumerated()), id: \.offset) { index, line in
                        VStack(alignment: .leading, spacing: 3) {
                            Text("[\(clock(line.start))]").font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                            Text(line.text).foregroundStyle(Theme.ink).lineSpacing(4)
                        }
                        .id(index).accessibilityElement(children: .combine)
                    }
                    if !recorder.hearing.isEmpty { Text(recorder.hearing).foregroundStyle(Theme.inkMuted).id("hearing") }
                }
                .frame(maxWidth: 720, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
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
            HStack(spacing: 12) {
                Button { recorder.phase == .paused ? recorder.resume() : recorder.pause() } label: {
                    Image(systemName: recorder.phase == .paused ? "play.fill" : "pause.fill").font(.title3).frame(width: 48, height: 48)
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.lineStrong, lineWidth: 1.5)).contentShape(.rect)
                }
                .accessibilityLabel(recorder.phase == .paused ? "Resume" : "Pause")
                Button { Task { await recorder.stop() } } label: {
                    Image(systemName: "stop.fill").font(.title3).foregroundStyle(Theme.onAccent).frame(width: 48, height: 48)
                        .background(Theme.danger, in: .rect(cornerRadius: 8))
                }
                .accessibilityLabel("Stop")
                Button { recorder.bookmark() } label: { Image(systemName: "bookmark").font(.title3).frame(width: 48, height: 48).contentShape(.rect) }
                    .accessibilityLabel("Bookmark this moment")
            }
            .buttonStyle(.plain).foregroundStyle(Theme.ink)
            .padding(.horizontal, 16).padding(.vertical, 9)
            .background(Theme.paper, in: .capsule).overlay(Capsule().stroke(Theme.line))
            .disabled(!running).opacity(running ? 1 : 0.6)
        }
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
