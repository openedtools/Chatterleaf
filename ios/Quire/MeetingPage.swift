// A saved meeting on iPad (spec-ipad.md IP5): the transcript on the left, My notes and Summary on
// the right, Ask along the foot, as on the desktop. One at a time when the page is too narrow.

import RecordingKit
import SwiftUI
import VaultKit

/// Finds the meeting and keeps showing it while its file moves into the vault, when for a moment
/// neither place has it.
struct MeetingPage: View {
    @Environment(VaultStore.self) private var vault
    let id: String
    let workspace: Workspace
    /// Some recording is going on, so another cannot start
    let recording: Bool
    @State private var last: VaultMeeting?
    @State private var looked = false

    private var found: VaultMeeting? { vault.meeting(id) ?? workspace.draft.flatMap { $0.id == id ? $0 : nil } }

    var body: some View {
        Group {
            if let meeting = found ?? last {
                MeetingWorkspace(current: meeting, workspace: workspace, recording: recording)
            } else if looked {
                EmptyPage(title: "This meeting is not here any more", detail: "It may have been removed or renamed on another device.")
            } else {
                ProgressView("Opening the meeting")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear { last = found }
        .onChange(of: found?.note) { _, _ in if let found { last = found } }
        .onChange(of: found?.segments?.count) { _, _ in if let found { last = found } }
        .task {
            // Just recorded: its file is there before the next read of the folder shows it
            if found == nil, let meeting = await loadMeeting(id, vaultRoot: vault.rootURL) { last = meeting }
            looked = true
        }
    }
}

private struct MeetingWorkspace: View {
    private enum Pane: Hashable { case transcript, notes, summary }

    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    @Environment(ContinueRequest.self) private var request
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage(copyTimestampsKey) private var copyTimestamps = true
    @AppStorage(copySpeakersKey) private var copySpeakers = true
    @AppStorage(copyParagraphsKey) private var copyParagraphs = true
    @AppStorage("transcriptHidden") private var transcriptHidden = false
    @State private var correcting = false
    @Environment(\.pageIsShort) private var short
    @Environment(\.dynamicTypeSize) private var textSize
    let current: VaultMeeting
    let workspace: Workspace
    let recording: Bool
    @State private var pane: Pane
    @State private var draft: NotesDraft?
    /// The notes with boxes to tick, not the editor
    @State private var reading: Bool
    @State private var jump: Int?
    @State private var starting = false
    @State private var deleting: VaultMeeting?
    @State private var newName: String?
    @State private var suggesting = false
    /// The words a search opened this for, tinted for a moment
    @State private var sought: Sought?
    /// Notes without boxes stay as text after that, until "Edit notes"
    @State private var opened = false
    @Environment(\.accessibilityReduceMotion) private var still

    init(current: VaultMeeting, workspace: Workspace, recording: Bool) {
        self.current = current
        self.workspace = workspace
        self.recording = recording
        let (summary, notes) = bodySections(current.note.body)
        _pane = State(initialValue: summary == nil ? .notes : .summary)
        _reading = State(initialValue: hasBoxes(notes ?? ""))
    }

    private var mine: Bool { housekeeper.isPhoneMeeting(current.note) }
    private var notes: String { bodySections(current.note.body).notes ?? "" }
    private var typedOnly: Bool { current.note.source == "typed" }
    private var parts: [(offset: Double, started: String)] { RecordingSession.continuedParts(of: current.note) }
    private var folderName: String? { vault.home(of: current).flatMap { id in vault.folders.first { $0.id == id }?.name } ?? workspaceFolder }
    private var workspaceFolder: String? { current.folderID.flatMap { id in vault.folders.first { $0.id == id }?.name } }

    var body: some View {
        GeometryReader { geo in
            let split = WorkspaceLayout.splits(geo.size.width, largeText: textSize.isAccessibilitySize)
            Group {
                if split, !transcriptHidden {
                    SplitPanes(width: geo.size.width) { transcriptPane(hideButton: true) } right: { workPane(split: true) }
                } else {
                    workPane(split: split)
                }
            }
            .onChange(of: split, initial: true) { _, split in if split, pane == .transcript { pane = .notes } }
            .onChange(of: workspace.sought, initial: true) { _, found in if let found, found.meeting == current.id { show(found.words, split: split) } }
        }
        .task(id: sought) {
            guard sought != nil else { return }
            try? await Task.sleep(for: Sought.shownFor)
            if !Task.isCancelled { withAnimation(still ? nil : .easeOut(duration: 0.6)) { sought = nil } }
        }
        .onAppear { if draft == nil, mine { draft = OpenDrafts.shared.draft(current.id, make: makeDraft) } }
        .onChange(of: current.note.rev) { _, rev in draft?.take(notes, rev: rev) }
        // Someone added before anything was typed makes it a file too
        .onChange(of: vault.meeting(current.id) != nil) { _, there in if there, workspace.draft?.id == current.id { workspace.draft = nil } }
        .onChange(of: scenePhase) { _, phase in if phase != .active { saveBeforeSleep() } }
        .onDisappear(perform: leave)
        // Here, not on the transcript: that goes when the window gets narrow
        .sheet(isPresented: $correcting) { TranscriptEditor(meeting: current) }
        .alert("Meeting name", isPresented: Binding(get: { newName != nil }, set: { if !$0 { newName = nil } })) {
            TextField("Name", text: Binding(get: { newName ?? "" }, set: { newName = $0 }))
            Button("Cancel", role: .cancel) {}
            Button("Save") { if let name = newName { rename(name) } }
        }
    }

    /// Opened from a search: the side that has the words, scrolled to them
    private func show(_ words: Sought, split: Bool) {
        workspace.sought = nil
        sought = words
        switch words.place {
        case .notes:
            pane = .notes
            // Read, not edited: only there can the line be shown
            (reading, opened) = (true, true)
        case .summary: pane = .summary
        case let .transcript(line):
            if split { transcriptHidden = false } else { pane = .transcript }
            jump = line
        }
    }

    // ===== Saving =====

    /// About to be recorded into: a change now would miss the recording and be written over by it
    private var opening: Bool { starting || request.opening }

    private func makeDraft() -> NotesDraft {
        let (id, vault, workspace) = (current.id, vault, workspace)
        // Held here: another new meeting may take the workspace's place for one before this is saved
        let unwritten = workspace.draft.flatMap { $0.id == id ? $0 : nil }
        return notesDraft(of: current, unwritten: unwritten, vault: vault, housekeeper: housekeeper) {
            if vault.meeting(id) != nil, workspace.draft?.id == id { workspace.draft = nil }
        }
    }

    /// Saves as the app leaves the screen, asking iOS for the moment that takes
    private func saveBeforeSleep() {
        guard let draft else { return }
        let task = UIApplication.shared.beginBackgroundTask(withName: "Save the notes")
        Task {
            await draft.flush()
            if task != .invalid { UIApplication.shared.endBackgroundTask(task) }
        }
    }

    /// Leaving the page saves what is left, then files a meeting still in the app's own folder
    private func leave() {
        let (id, draft, vault, housekeeper) = (current.id, draft, vault, housekeeper)
        Task {
            await draft?.flush()
            if vault.rootURL != nil, vault.local.meetings.contains(where: { $0.id == id }), !InProgress.contains(id) { await housekeeper.run(vault: vault) }
        }
    }

    private func rename(_ name: String) {
        let (id, new) = (current.id, workspace.draft.flatMap { $0.id == current.id ? $0 : nil })
        guard mine else {
            let (meeting, name) = (current, name.trimmingCharacters(in: .whitespacesAndNewlines))
            if !name.isEmpty { Task { await housekeeper.rename(meeting, to: name, vault: vault) } }
            return
        }
        Task {
            await draft?.flush()
            let still = vault.meeting(id) == nil ? new : nil
            _ = await housekeeper.edit(id, draft: still?.note, folderID: still?.folderID, vault: vault) {
                setTitle(&$0, title: name, onlyIfDefault: false, now: Date(), deviceID: phoneDeviceID())
            }
            if vault.meeting(id) != nil, workspace.draft?.id == id { workspace.draft = nil }
        }
    }

    private func record() {
        starting = true
        Task {
            await draft?.flush()
            // Not over notes that are not in the meeting yet; the notice says why
            if draft?.notSaved != true { request.meetingID = current.id }
            starting = false
        }
    }

    private func suggestName() {
        suggesting = true
        let (meeting, folder) = (current, folderName ?? "")
        Task {
            defer { suggesting = false }
            do {
                if let name = try await assistant.suggestName(meeting, folder: folder) { newName = name }
                else { housekeeper.notice = "No name could be suggested from this transcript." }
            } catch { housekeeper.notice = assistProblem(error) }
        }
    }

    // ===== Left: the transcript =====

    private var transcriptCopy: String {
        transcriptText(current.segments ?? [], timestamps: copyTimestamps, speakers: copySpeakers, paragraphs: copyParagraphs, breaks: parts.map(\.offset)) {
            $0 == nil ? nil : vault.speakerName($0, in: current.note)
        }
    }

    private func transcriptPane(hideButton: Bool) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                if hideButton {
                    Button { transcriptHidden = true } label: { Image(systemName: "sidebar.leading").frame(width: 44, height: 44) }
                        .tint(Theme.inkMuted).accessibilityLabel("Hide the transcript").hoverEffect()
                }
                Spacer(minLength: 0)
                if !(current.segments ?? []).isEmpty {
                    if mine { EditTranscriptButton { correcting = true }.disabled(recording) }
                    CopyChoices()
                    ViewThatFits(in: .horizontal) {
                        CopyButton(text: transcriptCopy, what: "transcript")
                        CopyButton(text: transcriptCopy, what: "transcript", iconOnly: true)
                    }
                }
                if mine, !typedOnly {
                    Button(action: record) { Image(systemName: "mic").frame(width: 44, height: 44) }
                        .tint(Theme.ink).accessibilityLabel("Continue recording").hoverEffect()
                        .disabled(recording || starting)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10).padding(.top, 8)
            if !typedOnly {
                AudioSection(meeting: current, compact: true).padding(.horizontal, 18).padding(.vertical, 8)
                Rectangle().fill(Theme.line).frame(height: 1).padding(.horizontal, 18)
            }
            if typedOnly { noRecording } else { lines }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var noRecording: some View {
        VStack(spacing: 12) {
            if !short { Image(systemName: "mic").font(.title).foregroundStyle(Theme.inkMuted).accessibilityHidden(true) }
            Text("No recording yet").font(.headline).foregroundStyle(Theme.ink)
            if !short { Text("Record to see the transcript here, beside your notes.").font(.subheadline).foregroundStyle(Theme.inkMuted).multilineTextAlignment(.center) }
            if mine {
                Button(action: record) {
                    Label("Record", systemImage: "mic").font(.body.weight(.semibold)).padding(.horizontal, 18).frame(minHeight: 46)
                        .foregroundStyle(Theme.onAccent).background(Theme.accentStrong, in: .rect(cornerRadius: 8))
                }
                .buttonStyle(.plain).disabled(recording || starting).opacity(recording ? 0.5 : 1)
                if recording { Text("Another meeting is being recorded.").font(.footnote).foregroundStyle(Theme.inkMuted) }
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var lines: some View {
        let segments = current.segments ?? []
        let parts = parts
        let groups = paragraphs(of: segments, breaks: parts.map(\.offset))
        let marks = bookmarksByLine(bookmarkTimes(in: bodySections(current.note.body).notes), in: segments)
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if segments.isEmpty {
                        Text(current.segments == nil ? "The transcript is still syncing from iCloud." : "No transcript.").foregroundStyle(Theme.inkMuted)
                    }
                    ForEach(groups, id: \.first) { group in
                        let first = segments[group[0]]
                        VStack(alignment: .leading, spacing: 5) {
                            if let part = parts.first(where: { first.start >= $0.offset - 0.001 && (group[0] == 0 || segments[group[0] - 1].start < $0.offset - 0.001) }) {
                                ContinuedDivider(started: part.started)
                            }
                            HStack(spacing: 8) {
                                Text("[\(clock(first.start))]").font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                                // With nobody told apart, "Speaker" over every paragraph says nothing
                                if hasSpeakers(current) { SpeakerChip(name: vault.speakerName(first.speaker, in: current.note), slot: first.speaker) }
                            }
                            Text(group.count == 1 ? first.text : joinedText(group.map { segments[$0] }))
                                .foregroundStyle(Theme.ink).lineSpacing(4).textSelection(.enabled)
                            BookmarkMarks(times: group.flatMap { marks[$0] ?? [] })
                        }
                        .sought(isSought(group))
                        .id(group[0])
                        .accessibilityElement(children: .combine)
                    }
                }
                .padding(18)
                .frame(maxWidth: 720, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .onChange(of: jump, initial: true) { _, line in
                guard let line else { return }
                jump = nil
                withAnimation { proxy.scrollTo(groups.first { $0.contains(line) }?[0] ?? line, anchor: .center) }
            }
        }
    }

    // ===== Right: notes, summary, Ask =====

    private func tabs(split: Bool) -> [(id: Pane, name: String)] {
        let work: [(id: Pane, name: String)] = [(.notes, "My notes"), (.summary, isThoughts(current.note) ? "Prompt" : "Summary")]
        return split ? work : [(id: .transcript, name: "Transcript")] + work
    }

    private func workPane(split: Bool) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if split, transcriptHidden {
                    Button { transcriptHidden = false } label: { Image(systemName: "sidebar.leading").frame(width: 44, height: 44) }
                        .tint(Theme.inkMuted).accessibilityLabel("Show the transcript").hoverEffect()
                }
                PillTabs(selection: $pane, tabs: tabs(split: split)).layoutPriority(1)
                Spacer(minLength: 0)
                ViewThatFits(in: .horizontal) {
                    CopyAll(text: notesAndTranscript, short: false)
                    CopyAll(text: notesAndTranscript, short: true)
                }
                if mine || vault.meeting(current.id) != nil { more }
            }
            .padding(.horizontal, 16).padding(.top, 8)
            if pane == .transcript, !split {
                transcriptPane(hideButton: false)
            } else {
                if !short { heading }
                if pane == .summary { summary } else { notesPane }
            }
            askBar(split: split)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func askBar(split: Bool) -> some View {
        AskBar {
            AskPanel(
                meetingID: current.id, lines: current.segments ?? [], speakers: speakers, notes: draft?.text ?? notes, startsOpen: true,
                onJump: { seconds in
                    if split { transcriptHidden = false } else { pane = .transcript }
                    jump = (current.segments ?? []).lastIndex { $0.start <= seconds + 0.5 }
                },
                onAdd: mine && !opening ? { addAnswer($0) } : nil)
        }
    }

    private var speakers: [Int64: String] {
        Dictionary(current.note.speakers.map { ($0.slot, vault.speakerName($0.slot, in: current.note)) }, uniquingKeysWith: { a, _ in a })
    }

    /// For any AI chat, with the desktop's prompt; empty when there is nothing to copy
    private var notesAndTranscript: String {
        let (typed, said) = (draft?.text ?? notes, transcriptCopy)
        guard !(typed + said).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return "" }
        var names: [String] = []
        for line in current.segments ?? [] where copySpeakers && line.speaker != nil {
            let name = vault.speakerName(line.speaker, in: current.note)
            if !names.contains(name) { names.append(name) }
        }
        let date = parseTimestamp(current.note.started ?? current.note.created)
        return copyForAI(
            title: current.note.title, date: date?.formatted(date: .long, time: .shortened) ?? "", speakers: names, notes: typed, transcript: said)
    }

    private func addAnswer(_ turn: AskTurn) {
        guard let draft else { return }
        // Into the editor itself, after what is typed there, so neither can replace the other
        var note = current.note
        setNotes(&note, text: draft.text, now: Date(), deviceID: phoneDeviceID())
        addToNotes(&note, question: turn.question, answer: turn.answer ?? "", now: Date(), deviceID: phoneDeviceID())
        draft.text = bodySections(note.body).notes ?? draft.text
        Task { await draft.flush() }
    }

    private var more: some View {
        Menu {
            Button("Rename", systemImage: "pencil") { newName = current.note.title }.disabled(opening)
            Button("Suggest a name", systemImage: "character.cursor.ibeam", action: suggestName)
                .disabled(suggesting || opening || assistUnavailableReason() != nil || (current.segments ?? []).isEmpty)
            GiveToAIMenu(meetings: [current])
            if vault.meeting(current.id) != nil { MoveMenu(meeting: current) }
            if mine, !typedOnly { Button("Continue recording", systemImage: "mic", action: record).disabled(recording || starting) }
            if mine, vault.meeting(current.id) != nil {
                Button("Delete meeting", systemImage: "trash", role: .destructive) { deleting = current }.disabled(opening)
            }
        } label: {
            Image(systemName: "ellipsis.circle").font(.title3).frame(width: 44, height: 44)
        }
        .tint(Theme.ink).accessibilityLabel("More")
        .deleteMeeting($deleting) { _ in workspace.page = .home }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .top, spacing: 12) {
                MeetingLeaf(meeting: current, size: 32)
                Text(current.note.title).font(.serif(.title2)).foregroundStyle(Theme.ink).lineLimit(2).accessibilityAddTraits(.isHeader)
            }
            Text([subtitle(current.note), folderName].compactMap(\.self).joined(separator: " · ")).font(.subheadline).foregroundStyle(Theme.inkMuted)
            WhoWasThere(meeting: current, mine: mine && !opening && !recording, unwritten: workspace.draft.flatMap { $0.id == current.id ? $0 : nil })
            if !mine {
                Label(editThere(vault.recordedOn(current.note) ?? "another device"), systemImage: "lock").font(.footnote).foregroundStyle(Theme.sage)
            }
        }
        .frame(maxWidth: 760, alignment: .leading)
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24).padding(.top, 14).padding(.bottom, 10)
    }

    private func isSought(_ group: [Int]) -> Bool { if case let .transcript(line) = sought?.place { group.contains(line) } else { false } }

    private var summary: some View {
        SoughtScroll(sought: sought, place: .summary) {
            VStack(alignment: .leading, spacing: 12) {
                SummarySection(meeting: current, copies: true, unsavedNotes: draft?.text)
            }
            .frame(maxWidth: 760, alignment: .leading)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 24).padding(.bottom, 24)
        }
    }

    @ViewBuilder private var notesPane: some View {
        if let draft {
            let boxes = hasBoxes(draft.text)
            if reading, boxes || opened {
                SoughtScroll(sought: sought, place: .notes) {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Button("Edit notes", systemImage: "square.and.pencil") { (reading, opened) = (false, false) }.font(.subheadline.weight(.medium)).frame(minHeight: 44)
                            Spacer()
                            CopyButton(text: draft.text, what: "notes")
                        }
                        NotesReading(text: draft.text) { box, done in await tickLine(box.line, box.nth, done, in: current, vault: vault, housekeeper: housekeeper) }
                    }
                    .frame(maxWidth: 760, alignment: .leading)
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, 24).padding(.bottom, 24)
                }
                .disabled(opening)
            } else {
                NotesEditor(
                    text: Binding(get: { draft.text }, set: { draft.text = $0 }), problem: draft.notSaved, people: vault.peopleThere(current.note),
                    read: boxes ? { reading = true } : nil).disabled(opening)
            }
        } else {
            SoughtScroll(sought: sought, place: .notes) {
                Group {
                    if notes.isEmpty { Text("No notes.").foregroundStyle(Theme.inkMuted) } else { NotesReading(text: notes) }
                }
                .frame(maxWidth: 760, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 24).padding(.bottom, 24)
            }
        }
    }
}

// ===== Pieces shared with the recording page =====

/// Two panes with a divider between them that can be dragged, or moved with VoiceOver, and stays
/// where it was put.
struct SplitPanes<Left: View, Right: View>: View {
    let width: Double
    @ViewBuilder var left: Left
    @ViewBuilder var right: Right
    @AppStorage("paneRatio") private var stored = defaultPaneRatio
    @State private var dragged: Double?

    init(width: Double, @ViewBuilder _ left: () -> Left, @ViewBuilder right: () -> Right) {
        self.width = width
        self.left = left()
        self.right = right()
    }

    var body: some View {
        let ratio = paneRatio(dragged ?? stored, width: width)
        HStack(spacing: 0) {
            left.frame(width: (width * ratio).rounded())
            Rectangle().fill(dragged == nil ? Theme.line : Theme.accentStrong).frame(width: dragged == nil ? 1 : 3).frame(width: 3)
                .ignoresSafeArea()
                .overlay { Capsule().fill(Theme.lineStrong).frame(width: 5, height: 44) }
                // Wider to touch than it looks
                .overlay { Color.clear.frame(width: 28).contentShape(.rect).gesture(drag).hoverEffect() }
                .accessibilityElement()
                .accessibilityLabel("Divider between the transcript and your notes")
                .accessibilityValue("Transcript \(Int((ratio * 100).rounded())) percent")
                .accessibilityAdjustableAction { direction in
                    stored = paneRatio(ratio + (direction == .increment ? 0.05 : -0.05), width: width)
                }
                .zIndex(1)
            right
        }
        .coordinateSpace(.named("panes"))
    }

    private var drag: some Gesture {
        DragGesture(minimumDistance: 2, coordinateSpace: .named("panes"))
            .onChanged { dragged = paneRatio($0.location.x / max(width, 1), width: width) }
            .onEnded { _ in
                if let dragged { stored = dragged }
                dragged = nil
            }
    }
}

struct SpeakerChip: View {
    let name: String
    let slot: Int64?
    var body: some View {
        let pair = slot.flatMap { $0 > 0 ? Theme.speakers[Int($0 - 1) % Theme.speakers.count] : nil } ?? (fill: Theme.surface, ink: Theme.inkMuted)
        Text(name).font(.caption.weight(.semibold)).foregroundStyle(pair.ink).lineLimit(1)
            .padding(.horizontal, 9).padding(.vertical, 4)
            .background(pair.fill, in: .rect(cornerRadius: 5))
            .overlay(RoundedRectangle(cornerRadius: 5).stroke(pair.ink.opacity(0.35)))
    }
}

/// "My notes | Summary", as on the desktop
struct PillTabs<Tab: Hashable>: View {
    @Binding var selection: Tab
    let tabs: [(id: Tab, name: String)]
    var body: some View {
        // Like the system's own bars, the tabs stop growing at some size; past the page's edge they scroll
        ViewThatFits(in: .horizontal) {
            pills
            ScrollView(.horizontal, showsIndicators: false) { pills }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private var pills: some View {
        HStack(spacing: 2) {
            ForEach(tabs, id: \.id) { tab in
                let on = tab.id == selection
                Button { selection = tab.id } label: {
                    Text(tab.name).font(.subheadline.weight(.medium)).foregroundStyle(on ? Theme.accentStrong : Theme.inkMuted)
                        .lineLimit(1).fixedSize()
                        .padding(.horizontal, 14).frame(minHeight: 38)
                        .background(on ? Theme.accentTint : .clear, in: .capsule).contentShape(.capsule)
                }
                .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(3).overlay(Capsule().stroke(Theme.line))
    }
}

private struct CopyAll: View {
    let text: String
    let short: Bool
    @State private var copied = false
    var body: some View {
        Button {
            UIPasteboard.general.string = text
            copied = true
            Task { try? await Task.sleep(for: .seconds(2)); copied = false }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: copied ? "checkmark" : "doc.on.clipboard")
                if !short { Text(copied ? "Copied" : "Copy notes + transcript").fixedSize() }
            }
            .font(.footnote.weight(.medium)).frame(minWidth: 44, minHeight: 44)
        }
        .tint(Theme.ink).disabled(text.isEmpty).hoverEffect()
        .accessibilityLabel(copied ? "Copied" : "Copy notes and transcript")
        .accessibilityHint("With a summary prompt, to paste into any AI chat")
    }
}

/// My notes: plain Markdown text, saved as it is typed
/// How long the text was before a key was pressed. Not state: nothing is drawn from it
private final class TypedLength { var length = 0 }

struct NotesEditor: View {
    @Binding var text: String
    var problem = false
    /// Who was there, to name in a promise
    var people: [String] = []
    /// Back to the notes as they read, with their boxes
    var read: (() -> Void)?
    @State private var selection: TextSelection?
    @State private var typed = TypedLength()
    @Environment(\.isEnabled) private var enabled
    @Environment(\.dynamicTypeSize) private var textSize
    @Environment(\.pageIsShort) private var short

    /// Marks the line the cursor is on, or the last one before anything was typed here
    private func mark(_ mark: LineMark) {
        var at = (text as NSString).length
        if case let .selection(range)? = selection?.indices, range.lowerBound <= text.endIndex { at = range.lowerBound.utf16Offset(in: text) }
        let change = markLine(text, at: at, as: mark, people: people)
        let new = (text as NSString).replacingCharacters(in: change.range, with: change.text)
        guard new != text else { return }
        // Let go of first: a place in the old text means nothing in the new
        selection = nil
        text = new
        typed.length = (new as NSString).length
        let end = String.Index(utf16Offset: change.range.location + (change.text as NSString).length, in: new)
        selection = TextSelection(insertionPoint: end)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            // At the largest sizes the words being written need the room
            if !(short || textSize.isAccessibilitySize) || problem { HStack {
                Label(problem ? "Not saved yet. Chatterleaf tries again as you type." : "Saved as you type. The summary builds on them.", systemImage: problem ? "exclamationmark.triangle" : "square.and.pencil")
                    .font(.footnote).foregroundStyle(problem ? Theme.warning : Theme.inkMuted)
                Spacer()
                CopyButton(text: text, what: "notes")
            } }
            if enabled {
                HStack(spacing: 10) {
                    MarkButtons(people: people, mark: mark)
                    if let read { Button("Done", action: read).font(.subheadline.weight(.medium)).frame(minWidth: 44, minHeight: 44).accessibilityHint("Shows the notes with boxes to tick") }
                }
            }
            TextEditor(text: $text, selection: $selection)
                .scrollContentBackground(.hidden).foregroundStyle(Theme.ink).lineSpacing(4).tint(Theme.accentStrong)
                .accessibilityLabel("My notes")
                // A tap in the empty space under the notes can leave the cursor before the first
                // word; typing then goes on at the end, where the person tapped
                .onReceive(NotificationCenter.default.publisher(for: UITextView.textDidBeginEditingNotification)) { note in
                    guard let view = note.object as? UITextView else { return }
                    typed.length = view.textStorage.length
                    Task {
                        try? await Task.sleep(for: .milliseconds(60))
                        if view.selectedRange == NSRange(location: 0, length: 0) { view.selectedRange = NSRange(location: view.textStorage.length, length: 0) }
                    }
                }
                // Return goes on with a list; as typing, so undo takes it back
                .onReceive(NotificationCenter.default.publisher(for: UITextView.textDidChangeNotification)) { note in
                    guard let view = note.object as? UITextView, view.accessibilityLabel == nil || view.accessibilityLabel == "My notes" else { return }
                    let (length, before) = (view.textStorage.length, typed.length)
                    typed.length = length
                    // Not while a word is being composed, and not for what Undo puts back
                    guard view.markedTextRange == nil, view.undoManager?.isUndoing != true, view.undoManager?.isRedoing != true else { return }
                    // One letter more, in these notes and not in Ask's field beside them
                    guard length == before + 1, abs((text as NSString).length - length) <= 1 else { return }
                    guard let more = afterReturn(view.text, at: view.selectedRange.location),
                          let from = view.position(from: view.beginningOfDocument, offset: more.range.location),
                          let to = view.position(from: from, offset: more.range.length), let range = view.textRange(from: from, to: to) else { return }
                    view.replace(range, withText: more.text)
                }
                // Words that came another way (a sync, an answer added) count too, once the key just
                // pressed has been seen to
                .onChange(of: text) { Task { typed.length = (text as NSString).length } }
                .overlay(alignment: .topLeading) {
                    if text.isEmpty {
                        Text("Write your notes...").italic().foregroundStyle(Theme.inkMuted).padding(.leading, 5).padding(.top, 8)
                            .allowsHitTesting(false).accessibilityHidden(true)
                    }
                }
        }
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .padding(.horizontal, 24)
    }
}

/// "Ask about this meeting" along the foot, opening upwards
struct AskBar<Content: View>: View {
    @ViewBuilder var content: Content
    @Environment(\.pageIsShort) private var short
    @State private var open = false
    @State private var height: CGFloat = 120
    var body: some View {
        // Open, it stays: the keyboard that made the page short may be for the question
        if open || !short { bar }
    }

    private var bar: some View {
        VStack(spacing: 0) {
            Rectangle().fill(Theme.line).frame(height: 1)
            Button { withAnimation(.easeOut(duration: 0.18)) { open.toggle() } } label: {
                HStack {
                    Label("Ask about this meeting", systemImage: "text.bubble").font(.subheadline)
                    Spacer()
                    Image(systemName: open ? "chevron.down" : "chevron.up").font(.footnote.weight(.semibold)).accessibilityHidden(true)
                }
                .foregroundStyle(Theme.ink).padding(.horizontal, 24).frame(minHeight: 46).contentShape(.rect)
            }
            .buttonStyle(.plain).accessibilityValue(open ? "Open" : "Closed")
            if open {
                // As tall as the answers need, up to a share of the page. One view whatever the
                // height: swapped for another when the keyboard comes, it would lose the question
                ScrollView {
                    content.padding(.horizontal, 24).padding(.bottom, 14)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                }
                .defaultScrollAnchor(.bottom).scrollBounceBehavior(.basedOnSize)
                .frame(height: min(height, short ? 190 : 320))
            }
        }
        .background(Theme.paper)
    }
}
