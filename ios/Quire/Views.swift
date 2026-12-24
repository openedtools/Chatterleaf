// The I1 screens: Home (record button and folders), Transcripts, Library (people), a meeting,
// and Settings: the vault folder, audio retention and the model. Desktop meetings are read-only.

import RecordingKit
import SwiftUI
import UniformTypeIdentifiers
import VaultKit

// ===== Formatting =====

func displayDate(_ iso: String) -> String {
    guard let date = try? Date(iso, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) else { return "" }
    return date.formatted(date: .abbreviated, time: .omitted)
}

func clock(_ seconds: Double) -> String {
    // Never trust a number from the vault: non-finite or huge values show as 00:00
    guard seconds.isFinite, seconds >= 0, seconds <= maxSeconds else { return "00:00" }
    let s = Int(seconds.rounded(.down))
    return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60) : String(format: "%02d:%02d", s / 60, s % 60)
}

/// Markdown from the vault, shown as text: inline styles only, links never live (untrusted input).
func safeMarkdown(_ text: String) -> AttributedString {
    var attributed = (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(text)
    for run in attributed.runs where run.link != nil {
        attributed[run.range].link = nil
    }
    return attributed
}

/// Markdown blocks from the vault or the model, drawn safely: headings, bold section lines,
/// lists and table rows become plain styled text; inline styles stay; links are never live;
/// images and HTML never render (untrusted input).
struct MarkdownBlocks: View {
    let text: String

    private enum Block: Hashable {
        case heading(String, Int)
        case bullet(String)
        case row([String])
        case paragraph(String)
    }

    private var blocks: [Block] {
        var out: [Block] = []
        var paragraph: [String] = []
        func flush() {
            if !paragraph.isEmpty { out.append(.paragraph(paragraph.joined(separator: " "))) }
            paragraph = []
        }
        for raw in text.components(separatedBy: .newlines) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty { flush(); continue }
            if let hashes = line.firstIndex(where: { $0 != "#" }), line.hasPrefix("#"), line[hashes] == " " {
                flush()
                out.append(.heading(String(line[hashes...]).trimmingCharacters(in: .whitespaces), line.distance(from: line.startIndex, to: hashes)))
            } else if line.hasPrefix("**"), line.hasSuffix("**"), line.count > 4, !line.dropFirst(2).dropLast(2).contains("**") {
                flush()
                out.append(.heading(String(line.dropFirst(2).dropLast(2)), 3))
            } else if line.hasPrefix("- ") || line.hasPrefix("* ") || line.hasPrefix("+ ") {
                flush()
                out.append(.bullet(String(line.dropFirst(2))))
            } else if line.hasPrefix("|") {
                flush()
                let cells = line.split(separator: "|").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                // The separator row under a table header carries no content
                if !cells.allSatisfy({ $0.allSatisfy { "-: ".contains($0) } }) { out.append(.row(cells)) }
            } else {
                paragraph.append(line)
            }
        }
        flush()
        return out
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                switch block {
                case let .heading(title, level):
                    Text(safeMarkdown(title)).font(level <= 1 ? .title3.weight(.semibold) : .headline).padding(.top, 4)
                        .accessibilityAddTraits(.isHeader)
                case let .bullet(item):
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("•").accessibilityHidden(true)
                        Text(safeMarkdown(item))
                    }
                case let .row(cells):
                    Text(safeMarkdown(cells.joined(separator: " · "))).font(.subheadline)
                case let .paragraph(body):
                    Text(safeMarkdown(body))
                }
            }
        }
        .foregroundStyle(Theme.ink)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

// ===== The app =====

let startedBeforeKey = "startedARecordingBefore"
let lastFolderKey = "lastRecordingFolderID"

/// A recording and how it was started. Held by the root view, so it goes on whatever page or
/// layout is showing.
struct LiveRecording {
    let recorder: Recorder
    let transcriptOnly: Bool
    let folderID: String?
    var thoughts = false
    /// The meeting this recording is added to: continued, or typed first
    var resume: VaultMeeting?
    /// `resume` is a new meeting with no file yet
    var unwritten = false
}

struct RootView: View {
    @Environment(VaultStore.self) private var vault
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var workspace = Workspace()
    @Environment(ModelStore.self) private var models
    private enum PhoneTab { case home, meetings, people, settings }
    @State private var tab = PhoneTab.home
    @State private var showStart = false
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    @State private var recording: LiveRecording?
    @State private var continueRequest = ContinueRequest()
    @State private var importNote: String?
    /// Recordings shared to Chatterleaf, waiting to be transcribed in turn
    @State private var shared: [URL] = []
    @State private var importingShared = false
    @State private var importing = false
    /// A typed meeting that Record was tapped in before the speech model was there
    @State private var recordInto: String?
    /// Kept as state, so a redraw never makes a second one with a model of its own to load
    @State private var transcriber: Transcriber
    @State private var retranscriber: Retranscriber

    init() {
        let transcriber = Transcriber()
        _transcriber = State(initialValue: transcriber)
        _retranscriber = State(initialValue: Retranscriber(transcriber: transcriber))
    }

    /// A window wide enough for the desktop's format; narrow iPad windows get the iPhone layout
    private var wide: Bool { deviceName == "iPad" && sizeClass == .regular }

    /// Shows the recording: its own screen on iPhone; a page of the workspace on iPad, where it
    /// starts here rather than with the page, so leaving the page does not touch it.
    private func begin(_ live: LiveRecording) {
        // Two taps, or a tap while a meeting was being opened: the first recording goes on
        guard recording == nil else {
            if let id = live.resume?.id { InProgress.remove(id) }
            return
        }
        let before = live.resume.flatMap { bodySections($0.note.body).notes } ?? ""
        live.recorder.carryOver(before, unsaved: live.resume.flatMap { UnsavedNotes().text($0.id, now: before) })
        recording = live
        guard wide else { return }
        workspace.page = .live
        workspace.reminderShown = reminderEnabled() && !live.thoughts
        Task {
            await live.recorder.start(
                title: live.thoughts ? defaultThoughtsTitle(Date()) : defaultRecordingTitle(Date()), transcriptOnly: live.transcriptOnly,
                modelDirectory: models.directory, retention: currentRetention(), folderID: live.folderID, kind: live.thoughts ? thoughtsKind : nil, resume: live.resume)
        }
    }

    /// Once a recording is saved: into the vault, then a name and a summary (PL1, PI19), unless turned off.
    private func finished(_ recorder: Recorder) {
        Task {
            await housekeeper.run(vault: vault)
            guard let id = recorder.meetingID, !recorder.lines.isEmpty else { return }
            await assistant.nameAfterRecording(id, vault: vault, housekeeper: housekeeper)
            if autoSummaryOn() { assistant.summarize(id, vault: vault, housekeeper: housekeeper) }
        }
    }

    /// Closing a recording that never started (no microphone, no model) keeps what was typed.
    private func closeFailed(_ live: LiveRecording) {
        live.recorder.cancel()
        recording = nil
        let typed = live.recorder.notes
        if let resume = live.resume {
            workspace.page = .meeting(resume.id)
            guard live.recorder.notesChanged else { return }
            // Kept first and dropped once written, so a vault out of reach loses nothing
            let unsaved = UnsavedNotes()
            unsaved.keep(resume.id, text: typed, over: bodySections(resume.note.body).notes ?? "")
            Task {
                // Only a meeting never written yet is written new. One that cannot be reached right
                // now stays kept: a second copy without its transcript could never be filed
                if await housekeeper.edit(resume.id, draft: live.unwritten ? resume.note : nil, folderID: resume.folderID, vault: vault, { setNotes(&$0, text: typed, now: Date(), deviceID: phoneDeviceID()) }) != nil {
                    unsaved.drop(resume.id)
                }
            }
        } else if !typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let note = typedMeeting(title: defaultMeetingTitle(Date()), now: Date(), deviceID: phoneDeviceID())
            workspace.page = .home
            Task {
                if await housekeeper.edit(note.id, draft: note, folderID: live.folderID, vault: vault, { setNotes(&$0, text: typed, now: Date(), deviceID: phoneDeviceID()) }) != nil {
                    workspace.page = .meeting(note.id)
                }
            }
        } else {
            workspace.page = .home
        }
    }

    /// One tap records (plan PN3): with the choices used last, once the speech model is ready and
    /// the choices have been seen once. Otherwise the options open first.
    private func record() {
        guard recording == nil else { return }
        let defaults = UserDefaults.standard
        guard defaults.bool(forKey: startedBeforeKey), models.state == .ready else {
            showStart = true
            return
        }
        // A folder that has gone since falls back to no folder; while the vault is still being
        // read the folder is kept, and the move into the vault copes if it has gone
        let folderID = defaults.string(forKey: lastFolderKey).flatMap { id in
            (vault.rootURL != nil && vault.state != .ready) || vault.folders.contains { $0.id == id } ? id : nil
        }
        begin(LiveRecording(recorder: Recorder(transcriber: transcriber), transcriptOnly: defaults.bool(forKey: "transcriptOnly"), folderID: folderID))
    }

    /// Continues one of the phone's own meetings: the recording screen resumes it.
    private func continueMeeting(_ id: String) {
        guard models.state == .ready else {
            if wide { recordInto = id }
            showStart = true
            return
        }
        guard recording == nil, !continueRequest.opening, !InProgress.contains(id) else { return }
        continueRequest.opening = true
        Task {
            defer { continueRequest.opening = false }
            // Words still on their way to the file go first
            await OpenDrafts.shared.unsettled(id)?.flush()
            // A new meeting nothing was typed in yet is not a file, only the workspace's draft
            let draft = workspace.draft.flatMap { $0.id == id ? $0 : nil }
            let written = await housekeeper.open(toContinue: id, vault: vault)
            guard let meeting = written ?? draft else {
                InProgress.remove(id)
                housekeeper.notice = "That meeting could not be read, so it was not continued."
                return
            }
            let typed = meeting.note.source == "typed"
            begin(LiveRecording(
                recorder: Recorder(transcriber: transcriber), transcriptOnly: typed ? UserDefaults.standard.bool(forKey: "transcriptOnly") : meeting.note.mode == "transcript_only",
                folderID: vault.home(of: meeting), thoughts: isThoughts(meeting.note), resume: meeting, unwritten: written == nil))
        }
    }

    /// The phone's most recent meeting, for "Continue" on Home.
    private var latestOwn: VaultMeeting? {
        let all = vault.local.meetings + vault.contents.meetings.filter { housekeeper.phoneIDs.contains($0.id) }
        return newestFirst(all).first { $0.note.source == "recorded" }
    }

    /// "Record my thoughts" (plan PN4): at once, filed in a Thoughts folder, made if needed.
    private func recordThoughts() {
        guard recording == nil else { return }
        guard models.state == .ready else {
            showStart = true
            return
        }
        Task {
            var folderID = thoughtsFolder()
            if folderID == nil {
                // The new folder's ID, not a reread of the vault, which may not have finished
                let device = phoneDeviceID()
                folderID = await housekeeper.folderWork(vault: vault) { writer in
                    try writer.createFolder(named: thoughtsFolderName, deviceID: device, now: Date()).id
                }
            }
            begin(LiveRecording(recorder: Recorder(transcriber: transcriber), transcriptOnly: UserDefaults.standard.bool(forKey: "transcriptOnly"), folderID: folderID, thoughts: true))
        }
    }

    private func removeSharedCopy(_ url: URL) {
        if isSharedCopy(url) { try? FileManager.default.removeItem(at: url) }
    }

    /// Transcribes a recording from Files into a new meeting (F-IOS-REC-4).
    private func importAudio(_ url: URL, transcriptOnly: Bool, folderID: String?) {
        importNote = "Transcribing the imported recording"
        Task {
            let directory = models.directory
            do {
                _ = try await Recorder.importRecording(
                    from: url, transcriptOnly: transcriptOnly, transcriber: transcriber, modelDirectory: directory,
                    retention: currentRetention(), folderID: folderID)
                importNote = nil
            } catch {
                importNote = "That recording could not be imported."
            }
            await housekeeper.run(vault: vault)
        }
    }

    /// Share → Chatterleaf: shared recordings are transcribed one at a time, never during a recording
    /// (the speech model is busy then). Each gets the default name, so it is named and summarized
    /// afterwards like a recording, and its copy is removed once imported.
    private func importNextShared() {
        guard !importingShared, recording == nil, !shared.isEmpty else { return }
        let url = shared.removeFirst()
        importingShared = true
        importNote = shared.isEmpty ? "Transcribing the shared recording" : "Transcribing the shared recordings (\(shared.count + 1) to go)"
        Task {
            defer {
                removeSharedCopy(url)
                importingShared = false
                importNextShared()
            }
            let directory = models.directory
            let started = (try? url.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? Date()
            do {
                let id = try await Recorder.importRecording(
                    from: url, transcriptOnly: UserDefaults.standard.bool(forKey: "transcriptOnly"), transcriber: transcriber,
                    modelDirectory: directory, retention: currentRetention(), folderID: nil, title: defaultRecordingTitle(started))
                importNote = nil
                await housekeeper.run(vault: vault)
                await assistant.nameAfterRecording(id, vault: vault, housekeeper: housekeeper)
                if autoSummaryOn() { assistant.summarize(id, vault: vault, housekeeper: housekeeper) }
            } catch {
                importNote = "That recording could not be imported. Chatterleaf takes audio files such as call recordings and voice memos."
                await housekeeper.run(vault: vault)
            }
        }
    }

    private func thoughtsFolder() -> String? {
        vault.folders.first { $0.name.compare(thoughtsFolderName, options: .caseInsensitive) == .orderedSame }?.id
    }

    private var phone: some View {
        TabView(selection: $tab) {
            Tab("Home", systemImage: "house", value: PhoneTab.home) { NavigationStack { HomeView(onSettings: { tab = .settings }, showStart: $showStart, importNote: importNote, onRecord: record, onThoughts: recordThoughts, latest: latestOwn, onContinue: continueMeeting) } }
            Tab("Meetings", systemImage: "folder", value: PhoneTab.meetings) { NavigationStack { MeetingsView() } }
            // People come from a computer's library; with none there is nothing to see
            if !vault.contents.people.isEmpty {
                Tab("People", systemImage: "person.2", value: PhoneTab.people) { NavigationStack { PeopleView() } }
            }
            // A tab, so it is in the same place on every screen
            Tab("Settings", systemImage: "gearshape", value: PhoneTab.settings) { SettingsView() }
        }
    }

    var body: some View {
        Group {
            if wide {
                WorkspaceView(
                    workspace: workspace, live: recording, importNote: importNote, latest: latestOwn,
                    onRecord: record, onOptions: { showStart = true }, onThoughts: recordThoughts,
                    onImport: { if models.state == .ready { importing = true } else { showStart = true } }, onCloseFailed: closeFailed)
            } else {
                phone
            }
        }
        // Heard here, not on the recording's own screen, so it counts whichever page or layout shows
        .onChange(of: recording?.recorder.phase) { _, phase in
            guard phase == .done, let live = recording else { return }
            recording = nil
            if let saved = live.recorder.saved {
                // The page that opens must start from what was just saved, not an older copy
                vault.show(recorded: saved)
                if workspace.draft?.id == saved.id { workspace.draft = nil }
            }
            housekeeper.recordingNote = live.recorder.interruptionNote
            finished(live.recorder)
            if workspace.page == .live { workspace.page = live.recorder.meetingID.map(Page.meeting) ?? .home }
        }
        // The window was made wider or narrower during a recording: it goes on, shown the other way
        .onChange(of: wide) { _, wide in if wide, recording != nil { workspace.page = .live } }
        .tint(Theme.accentStrong)
        .environment(continueRequest)
        .environment(retranscriber)
        .onChange(of: continueRequest.recordFolderID) { _, id in
            guard let id else { return }
            continueRequest.recordFolderID = nil
            // The folder becomes the one used last, so the one-tap record (or the options, the
            // first time) files the meeting there
            UserDefaults.standard.set(id, forKey: lastFolderKey)
            record()
        }
        .onChange(of: continueRequest.meetingID) { _, id in
            guard let id else { return }
            continueRequest.meetingID = nil
            continueMeeting(id)
        }
        // Prepare the speech model as soon as it is available, so the slow first run after an
        // update happens here and not at the start of a meeting
        .task(id: models.state == .ready) {
            guard models.state == .ready else { return }
            try? await transcriber.prepare(from: models.directory)
        }
        .sheet(isPresented: $showStart, onDismiss: { recordInto = nil }) {
            RecordStartView { transcriptOnly, folderID in
                UserDefaults.standard.set(true, forKey: startedBeforeKey)
                UserDefaults.standard.set(folderID, forKey: lastFolderKey)
                if let id = recordInto { return continueMeeting(id) }
                begin(LiveRecording(recorder: Recorder(transcriber: transcriber), transcriptOnly: transcriptOnly, folderID: folderID))
            } onImport: { url, transcriptOnly, folderID in
                importAudio(url, transcriptOnly: transcriptOnly, folderID: folderID)
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio]) { result in
            if case let .success(url) = result {
                importAudio(url, transcriptOnly: UserDefaults.standard.bool(forKey: "transcriptOnly"), folderID: nil)
            }
        }
        // Share → Chatterleaf: a recording sent from another app (a call recording in Notes, a voice
        // memo, Files) arrives here as a copy and is transcribed on this iPhone
        .onOpenURL { url in
            // The Lock Screen card was tapped: iPhone already shows the recording, iPad goes to it
            if url == recordingCardLink {
                if wide, recording != nil { workspace.page = .live }
                return
            }
            guard url.isFileURL else { return }
            guard models.state == .ready else {
                importNote = "Download the transcription model first (Record, then Transcription), then share the recording again."
                removeSharedCopy(url)
                return
            }
            shared.append(url)
            importNextShared()
        }
        // A share that came in during a recording waits for it to end
        .onChange(of: recording == nil) { _, idle in if idle { importNextShared() } }
        .fullScreenCover(isPresented: Binding(get: { recording != nil && !wide }, set: { shown in
            guard !shown, !wide, let live = recording else { return }
            // Closed before it recorded: notes typed while the window was wide are kept
            closeFailed(live)
        })) {
            if let live = recording {
                RecordingView(
                    recorder: live.recorder, transcriptOnly: live.transcriptOnly, folderID: live.folderID, thoughts: live.thoughts, resume: live.resume,
                    stillLive: { recording?.recorder === live.recorder })
            }
        }
        .alert("Delete audio for \(housekeeper.heldBack.count) recordings?", isPresented: Binding(
            get: { !housekeeper.heldBack.isEmpty }, set: { _ in })
        ) {
            Button("Not now", role: .cancel) { housekeeper.postpone() }
            Button("Delete", role: .destructive) {
                let asked = Set(housekeeper.heldBack)
                Task { await housekeeper.run(vault: vault, confirmed: asked) }
            }
        } message: {
            Text("Their retention time has passed. This many at once can mean the clock or a file is wrong, so Chatterleaf asks first. Transcripts stay.")
        }
    }
}

struct HomeView: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.dynamicTypeSize) private var textSize
    var onSettings: () -> Void
    @Binding var showStart: Bool
    var importNote: String?
    var onRecord: () -> Void = {}
    var onThoughts: () -> Void = {}
    /// The phone's most recent recording, and continuing it (2026-12-01)
    var latest: VaultMeeting?
    var onContinue: (String) -> Void = { _ in }
    /// How far the page has scrolled, up to the point where the title has shrunk (PAD8)
    @State private var scrolled: CGFloat = 0
    /// A new meeting being typed
    @State private var written: VaultMeeting?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                // Room for the header above, which stays put while the page scrolls under it
                HomeHeader(shrink: 0).hidden().accessibilityHidden(true)
                // The paper scene, its leaf the record button (plan PAD2, PAD3)
                PaperBand(height: 290) {
                    Button(action: onRecord) {
                        RecordLeaf(size: 150).contentShape(LeafOutline())
                    }
                    .buttonStyle(PressableStyle())
                    .accessibilityLabel("Record")
                    .accessibilityHint("Starts recording at once with your last choices")
                    // A long press, or the link below, opens the choices (plan PN3)
                    .simultaneousGesture(LongPressGesture(minimumDuration: 0.5).onEnded { _ in showStart = true })
                    .accessibilityAction(named: "Recording options") { showStart = true }
                }
                VStack(spacing: 18) {
                    Text(importNote ?? "Tap the leaf to record").font(.subheadline).foregroundStyle(Theme.inkMuted)
                        .frame(maxWidth: .infinity)
                    AnyLayout(textSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 14)) : AnyLayout(HStackLayout(spacing: 28))) {
                        Button("Recording options") { showStart = true }
                        Button("Record my thoughts", action: onThoughts)
                    }
                    .font(.subheadline).underline().foregroundStyle(Theme.ink)
                    // The iPad's New meeting: notes, and who was there, with nothing recorded
                    Button("Write without recording") {
                        written = VaultMeeting(note: typedMeeting(title: defaultMeetingTitle(Date()), now: Date(), deviceID: phoneDeviceID()), folderID: nil, segments: [])
                    }
                    .font(.subheadline).underline().foregroundStyle(Theme.ink)
                    if let latest {
                        Button {
                            onContinue(latest.id)
                        } label: {
                            Text("Continue \u{201C}\(latest.note.title)\u{201D}").lineLimit(1)
                        }
                        .font(.footnote).foregroundStyle(Theme.inkMuted)
                        .frame(maxWidth: .infinity)
                        .accessibilityHint("Records more onto your most recent recording")
                    }
                }
                .padding(.horizontal, 24)
                .padding(.top, 8)
                .arrives(3)
                VStack(spacing: 0) {
                    if let latest {
                        Divider().overlay(Theme.line)
                        NavigationLink { MeetingView(meeting: latest) } label: { LatestRow(meeting: latest) }
                    }
                    if !vault.local.meetings.isEmpty {
                        Divider().overlay(Theme.line)
                        NavigationLink {
                            MeetingList(title: here("On this iPhone"), meetings: vault.local.meetings)
                        } label: {
                            HomeRow(title: here("On this iPhone"), detail: "\(vault.local.meetings.count) meeting\(vault.local.meetings.count == 1 ? "" : "s")")
                        }
                    }
                    if latest != nil || !vault.local.meetings.isEmpty { Divider().overlay(Theme.line) }
                }
                .padding(.horizontal, 24)
                .padding(.top, 26)
                .arrives(4)
                VStack(spacing: 22) {
                    if let notice = housekeeper.shownNotice {
                        Card {
                            HStack(alignment: .top) {
                                Text(notice).font(.footnote).foregroundStyle(Theme.ink)
                                Spacer()
                                Button { housekeeper.dismissNotice() } label: { Image(systemName: "xmark") }.accessibilityLabel("Dismiss")
                            }
                        }
                    }
                    vaultSection
                }
                .padding(.horizontal, 20)
                .padding(.top, 26)
                .arrives(5)
            }
            .padding(.bottom, 24)
            .frame(maxWidth: .infinity)
        }
        // The title stays at the top on its own paper, and the page passes under it (PAD8).
        // Past 60 points the value stops changing, so nothing redraws while scrolling further.
        .onScrollGeometryChange(for: CGFloat.self) { min(max($0.contentOffset.y + $0.contentInsets.top, 0), 60) } action: { _, y in scrolled = y }
        // An overlay, not a safe area inset: a header that changes the page's insets as it shrinks
        // would move the scroll position, which shrinks it again, without end
        // The header is the edge: the system's soft blur under the clock would draw a line across it
        .scrollEdgeEffectHidden(true, for: .top)
        // Home has no bar of its own; an empty one would still draw its glass above the header
        .toolbarVisibility(.hidden, for: .navigationBar)
        .navigationDestination(isPresented: Binding(get: { written != nil }, set: { if !$0 { written = nil } })) {
            if let written { MeetingView(meeting: written, isNew: true) }
        }
        .overlay(alignment: .top) { HomeHeader(shrink: scrolled / 60).arrives(0) }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // Every pixel is the page: without this, Home could come up narrower than the screen (PAD1).
        // The whole page has a faint grain, so the paper scene has no edge against it
        .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
        .background(Theme.paper.ignoresSafeArea())
    }
    @ViewBuilder private var vaultSection: some View {
        switch vault.state {
        case .none:
            VStack(spacing: 0) {
                // Folders made on this iPhone before a vault folder is chosen
                ForEach(vault.folders, id: \.id) { folder in
                    NavigationLink {
                        MeetingList(title: folder.name, meetings: newestFirst(vault.meetings(in: folder.id)), folderID: folder.id)
                    } label: {
                        FolderRow(name: folder.name, count: vault.meetings(in: folder.id).count, folder: folder.id)
                    }
                }
                if !vault.folders.isEmpty, !vault.meetings(in: nil).isEmpty {
                    NavigationLink { MeetingList(title: "Not in a folder", meetings: newestFirst(vault.meetings(in: nil))) } label: {
                        FolderRow(name: "Not in a folder", count: vault.meetings(in: nil).count)
                    }
                }
                // Not on the first day: there is nothing to sync yet, and it is optional
                if latest != nil || !vault.folders.isEmpty { Card {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Sync your devices").font(.headline).foregroundStyle(Theme.ink)
                        Text("Optional. Put your meetings in a folder, such as one in iCloud Drive, to see them on your other devices too.").foregroundStyle(Theme.inkMuted)
                        Button("Choose the folder", action: onSettings).foregroundStyle(Theme.onAccent).buttonStyle(.borderedProminent).tint(Theme.accentStrong)
                    }
                }
                .padding(.top, vault.folders.isEmpty ? 0 : 18) }
            }
        case .loading:
            ProgressView("Reading your library")
        case let .failed(message):
            Card { Text(message).foregroundStyle(Theme.ink) }
        case .ready:
            VStack(spacing: 0) {
                ForEach(vault.contents.folders, id: \.id) { folder in
                    NavigationLink {
                        MeetingList(title: folder.name, meetings: vault.meetings(in: folder.id), folderID: folder.id)
                    } label: {
                        FolderRow(name: folder.name, count: vault.meetings(in: folder.id).count, folder: folder.id)
                    }
                }
                let unfiled = vault.meetings(in: nil)
                if !unfiled.isEmpty {
                    NavigationLink { MeetingList(title: "Not in a folder", meetings: unfiled) } label: { FolderRow(name: "Not in a folder", count: unfiled.count) }
                }
                if vault.contents.newerFormat {
                    Text("This library was made by a newer version of Chatterleaf. Update the app to edit it.").font(.footnote).foregroundStyle(Theme.warning)
                }
                if vault.contents.waitingForICloud > 0 {
                    Text("Waiting for iCloud to download \(vault.contents.waitingForICloud) file(s)").font(.footnote).foregroundStyle(Theme.inkMuted)
                }
            }
        }
    }
}

/// The newest recording, one tap from Home, so stopping never leaves the person looking for it
private struct LatestRow: View {
    let meeting: VaultMeeting
    var body: some View {
        HomeRow(title: "Latest recording", subtitle: meetingLabel(meeting.note).title, detail: listSubtitle(meeting.note))
    }
}

/// A plain line on Home: a name, maybe a second line, and a quiet detail on the right
private struct HomeRow: View {
    let title: String
    var subtitle: String? = nil
    var detail: String? = nil
    @Environment(\.dynamicTypeSize) private var textSize
    var body: some View {
        let stacked = textSize.isAccessibilitySize
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.ink)
                if let subtitle { Text(subtitle).font(.subheadline).foregroundStyle(Theme.inkMuted).lineLimit(stacked ? 3 : 1) }
                if stacked, let detail { Text(detail).font(.footnote).foregroundStyle(Theme.inkMuted) }
            }
            Spacer(minLength: 8)
            if !stacked, let detail { Text(detail).font(.footnote).foregroundStyle(Theme.inkMuted).lineLimit(1) }
        }
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

struct FolderRow: View {
    let name: String
    let count: Int
    /// Coloured as the leaves of the meetings in it
    var folder: String? = nil
    @Environment(VaultStore.self) private var vault
    @Environment(\.dynamicTypeSize) private var textSize
    var body: some View {
        // A plain line with a small paper leaf, like the Meetings page (plan PAD5). At the largest
        // text sizes the count goes under the name, so the name is never broken mid-word
        let stacked = textSize.isAccessibilitySize
        let counted = Text("\(count) meeting\(count == 1 ? "" : "s")").font(.footnote).foregroundStyle(Theme.inkMuted)
        HStack(spacing: 12) {
            LeafOutline().fill(vault.leafColor(folder)).frame(width: 22, height: 22).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.body.weight(.medium)).foregroundStyle(Theme.ink)
                if stacked { counted }
            }
            Spacer(minLength: 8)
            if !stacked { counted }
            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
        }
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.line).frame(height: 1) }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Every meeting (plan PN1): folders first, then meetings in no folder, newest first, with search
/// over names and folders. Meetings still waiting to move into the vault come first.
struct MeetingsView: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @State private var query = ""
    @State private var hits: [MeetingHit] = []
    /// The words `hits` are for, so "No results" is never said while still looking
    @State private var searched = ""
    /// The folder being named: "" for a new one, or the ID of the one being renamed
    @State private var naming: String?
    @State private var folderName = ""
    @State private var deleting: Folder?

    /// Meetings on this iPhone waiting to move into the chosen vault. Before a vault is chosen they
    /// are listed by folder instead.
    private var waiting: [VaultMeeting] {
        guard vault.rootURL != nil else { return [] }
        return newestFirst(vault.onlyHere)
    }

    var body: some View {
        List {
            if query.trimmingCharacters(in: .whitespaces).isEmpty {
                if !waiting.isEmpty {
                    Section(here("On this iPhone")) { ForEach(waiting) { MeetingRow(meeting: $0) } }
                }
                if !vault.folders.isEmpty {
                    Section {
                        ForEach(vault.folders, id: \.id) { folder in
                            NavigationLink {
                                MeetingList(title: folder.name, meetings: newestFirst(vault.meetings(in: folder.id)), folderID: folder.id)
                            } label: {
                                LabeledContent {
                                    Text("\(vault.meetings(in: folder.id).count)").font(.footnote).foregroundStyle(Theme.inkMuted)
                                } label: {
                                    // A folder is a small paper leaf in its colour (plan PAD5)
                                    Label { Text(folder.name).font(.body.weight(.medium)).foregroundStyle(Theme.ink) } icon: {
                                        LeafOutline().fill(vault.leafColor(folder.id)).frame(width: 22, height: 22)
                                    }
                                }
                                .padding(.vertical, 4)
                            }
                            .paperRow()
                            .contextMenu {
                                GiveToAIMenu(meetings: vault.meetings(in: folder.id), folder: folder.name)
                                Button("Rename", systemImage: "pencil") {
                                    folderName = folder.name
                                    naming = folder.id
                                }
                                Button("Delete folder", systemImage: "trash", role: .destructive) { deleting = folder }
                            }
                        }
                        // A plain line, not a footer: a plain list draws its footer on a white band
                        Text(vault.rootURL != nil
                             ? "Folders are the same on all your devices."
                             : here("These folders are on this iPhone. When you choose the Chatterleaf folder in Settings, they join it, matched by name."))
                            .font(.footnote).foregroundStyle(Theme.inkMuted)
                            .listRowBackground(Color.clear).listRowSeparator(.hidden)
                    } header: {
                        Text("Folders")
                    }
                }
                let unfiled = newestFirst(vault.meetings(in: nil))
                if !unfiled.isEmpty {
                    Section("Not in a folder") { ForEach(unfiled) { MeetingRow(meeting: $0) } }
                }
            } else {
                Section { ForEach(hits) { MeetingRow(meeting: $0.meeting, snippet: $0.snippet, found: true) } }
            }
        }
        .listStyle(.plain)
        .paperPage()
        .paperTitle("Meetings")
        .searchable(text: $query, prompt: "Search meetings")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button {
                    folderName = ""
                    naming = ""
                } label: {
                    Label("New folder", systemImage: "folder.badge.plus")
                }
            }
        }
        .task(id: SearchKey(query: query, meetings: query.isEmpty ? [] : vault.allMeetings.map { "\($0.id) \($0.note.rev)" })) { await search() }
        .folderNaming($naming, name: $folderName)
        .folderDeleting($deleting)
        .overlay {
            if vault.rootURL != nil ? vault.contents.meetings.isEmpty && waiting.isEmpty : vault.local.meetings.isEmpty && vault.folders.isEmpty {
                EmptyPage(title: "No meetings yet", detail: "Meetings from all your devices appear here.")
            } else if !query.trimmingCharacters(in: .whitespaces).isEmpty && searched == query && hits.isEmpty {
                ContentUnavailableView.search(text: query)
            }
        }
    }

    /// The same search as the iPad: names, folders, and what was said and written
    private func search() async {
        let words = query
        guard !words.trimmingCharacters(in: .whitespaces).isEmpty else {
            (hits, searched) = ([], words)
            return
        }
        try? await Task.sleep(for: .milliseconds(200))
        guard !Task.isCancelled else { return }
        let folders = Dictionary(vault.folders.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let meetings = vault.allMeetings
        let names = Dictionary(meetings.compactMap { m in vault.home(of: m).flatMap { folders[$0] }.map { (m.id, $0) } }, uniquingKeysWith: { a, _ in a })
        let result = await Task.detached { searchMeetings(words, in: meetings) { names[$0.id] } }.value
        guard !Task.isCancelled else { return }
        (hits, searched) = (result, words)
    }

    private struct SearchKey: Equatable { let query: String, meetings: [String] }
}

/// The New folder and Rename folder dialog: `naming` is "" for a new folder, or a folder's ID.
private struct FolderNaming: ViewModifier {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Binding var naming: String?
    @Binding var folderName: String

    func body(content: Content) -> some View {
        content
        .alert(naming == "" ? "New folder" : "Rename folder", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: $folderName)
            Button("Cancel", role: .cancel) {}
            Button(naming == "" ? "Make folder" : "Rename") {
                let (id, name, now, device, inVault) = (naming ?? "", folderName, Date(), phoneDeviceID(), vault.rootURL != nil)
                Task {
                    await housekeeper.folderWork(vault: vault) { writer in
                        if id.isEmpty {
                            _ = try writer.createFolder(named: name, deviceID: device, now: now)
                        } else {
                            let renamed = try writer.renameFolder(id, to: name, deviceID: device, now: now)
                            // The phone's notes in a vault folder now live under the new name; a
                            // folder on this iPhone holds no notes, and the vault's records stay as they are
                            if inVault {
                                var bases = BaseStore(file: baseStoreURL())
                                try bases.rebase(dir: renamed.from, to: renamed.to)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Asks before a folder goes from every device
private struct FolderDeleting: ViewModifier {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Binding var folder: Folder?

    func body(content: Content) -> some View {
        content.alert("Delete this folder?", isPresented: Binding(get: { folder != nil }, set: { if !$0 { folder = nil } }), presenting: folder) { folder in
            Button("Cancel", role: .cancel) {}
            Button("Delete folder", role: .destructive) { Task { await housekeeper.deleteFolder(folder.id, vault: vault) } }
        } message: { folder in
            Text("\u{201C}\(folder.name)\u{201D} goes from all your devices. The meetings in it stay, in no folder.")
        }
    }
}

extension View {
    func folderDeleting(_ folder: Binding<Folder?>) -> some View { modifier(FolderDeleting(folder: folder)) }

    func folderNaming(_ naming: Binding<String?>, name: Binding<String>) -> some View {
        modifier(FolderNaming(naming: naming, folderName: name))
    }
}

func newestFirst(_ meetings: [VaultMeeting]) -> [VaultMeeting] {
    meetings.sorted { ($0.note.started ?? $0.note.created) > ($1.note.started ?? $1.note.created) }
}

struct MeetingRow: View {
    @Environment(VaultStore.self) private var vault
    let meeting: VaultMeeting
    /// The line a search found
    var snippet: String? = nil
    var found = false
    @Environment(Housekeeper.self) private var housekeeper
    @State private var deleting: VaultMeeting?
    var body: some View {
        NavigationLink { MeetingView(meeting: meeting) } label: {
            HStack(spacing: 12) {
                MeetingLeaf(meeting: meeting)
                VStack(alignment: .leading, spacing: 3) {
                    Text(meetingLabel(meeting.note).title).foregroundStyle(Theme.ink)
                    if let snippet { Text(snippet).font(.footnote).foregroundStyle(Theme.ink).lineLimit(3) }
                    // A search finds meetings in every folder, so it names the folder
                    Text([listSubtitle(meeting.note), found ? vault.folderName(vault.home(of: meeting)) : nil, vault.recordedOn(meeting.note)].compactMap(\.self).joined(separator: " · ")).font(.footnote).foregroundStyle(Theme.inkMuted)
                }
            }
        }
        .swipeActions(edge: .trailing) {
            if housekeeper.isPhoneMeeting(meeting.note) { Button("Delete", systemImage: "trash") { deleting = meeting }.tint(.red) }
        }
        .contextMenu {
            GiveToAIMenu(meetings: [meeting])
            MoveMenu(meeting: meeting)
        }
        .deleteMeeting($deleting)
        .paperRow()
    }
}

struct MeetingList: View {
    let title: String
    let meetings: [VaultMeeting]
    /// A folder of the vault or of this iPhone: a button starts a new meeting filed in it
    var folderID: String? = nil
    @Environment(ContinueRequest.self) private var request
    var body: some View {
        List(meetings) { MeetingRow(meeting: $0) }
        .listStyle(.plain)
        .paperPage()
        .paperTitle(title)
        .toolbar {
            if let folderID {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { request.recordFolderID = folderID } label: { Image(systemName: "mic.badge.plus") }
                        .accessibilityLabel("New meeting in \(title)")
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu { GiveToAIMenu(meetings: meetings, folder: title) } label: { Label("More", systemImage: "ellipsis.circle").labelStyle(.iconOnly) }
                }
            }
        }
        .overlay {
            if meetings.isEmpty { EmptyPage(title: "No meetings", detail: "Meetings moved into this folder appear here.") }
        }
    }
}

/// Beside a name in a list: the short date, then how long
func listSubtitle(_ note: Note) -> String {
    [shortDate(meetingLabel(note)), note.durationS.map { clock(Double($0)) }].compactMap(\.self).filter { !$0.isEmpty }.joined(separator: " · ")
}

func subtitle(_ note: Note) -> String {
    let date = displayDate(note.created)
    guard let d = note.durationS else { return date }
    return "\(date) · \(clock(Double(d)))"
}

/// Typed with no recording, so far
func isTyped(_ meeting: VaultMeeting) -> Bool { meeting.note.source == "typed" && (meeting.segments ?? []).isEmpty }

struct MeetingView: View {
    @State private var deleting: VaultMeeting?
    @Environment(\.dismiss) private var dismiss
    // What Copy puts in a transcript (2026-12-01), observed so the copied text follows the choice
    @AppStorage(copyTimestampsKey) private var copyTimestamps = true
    @AppStorage(copySpeakersKey) private var copySpeakers = true
    @AppStorage(copyParagraphsKey) private var copyParagraphs = true
    @Environment(ContinueRequest.self) private var continueRequest
    // Observed so the model's name and reasons follow a change in Settings
    @AppStorage(cloudAllowedKey) private var cloudOn = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    /// The meeting this page was opened for. State, so it stays that one when the row or link
    /// that opened it comes to show another (Home's latest recording)
    @State private var meeting: VaultMeeting
    /// A new one with no file yet, opened to type in
    private let isNew: Bool
    init(meeting: VaultMeeting, isNew: Bool = false) {
        _meeting = State(initialValue: meeting)
        self.isNew = isNew
        // One that was only typed has no transcript to begin with
        _tab = State(initialValue: isTyped(meeting) ? 2 : 0)
        _writing = State(initialValue: isNew)
    }
    @State private var tab: Int
    @State private var jump: Int?
    @State private var asking = false
    @State private var writing: Bool
    @State private var correcting = false
    @State private var suggested: String?
    @State private var suggesting = false
    @State private var newName: String?

    /// The meeting as it is now (a summary or a move into the vault changes it)
    private var current: VaultMeeting {
        vault.local.meetings.first { $0.id == meeting.id } ?? vault.contents.meetings.first { $0.id == meeting.id } ?? meeting
    }

    private var mine: Bool { housekeeper.isPhoneMeeting(current.note) }
    private var unwritten: VaultMeeting? { isNew && vault.meeting(meeting.id) == nil ? meeting : nil }

    private func move(to folderID: String?) {
        let id = current.id
        Task { await housekeeper.move(id, toFolder: folderID, vault: vault) }
    }

    private func rename(_ name: String) {
        let (meeting, name) = (current, name.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !name.isEmpty else { return }
        Task { await housekeeper.rename(meeting, to: name, vault: vault) }
    }

    private func suggestName() {
        suggesting = true
        let meeting = current
        let folder = vault.folders.first { $0.id == vault.folderID(of: meeting) }?.name ?? ""
        Task {
            defer { suggesting = false }
            do {
                if let name = try await assistant.suggestName(meeting, folder: folder) { suggested = name }
                else { housekeeper.notice = "No name could be suggested from this transcript." }
            } catch {
                housekeeper.notice = assistProblem(error)
            }
        }
    }

    private var speakers: [Int64: String] {
        Dictionary(current.note.speakers.map { ($0.slot, speakerName($0.slot)) }, uniquingKeysWith: { a, _ in a })
    }

    /// The text of the open tab, for one-tap copy
    private var sectionText: (text: String, what: String) {
        switch tab {
        case 0: (transcriptText(current.segments ?? [], timestamps: copyTimestamps, speakers: copySpeakers, paragraphs: copyParagraphs, breaks: RecordingSession.continuedParts(of: current.note).map(\.offset), speakerName: { $0 == nil ? nil : speakerName($0) }), "transcript")
        case 1: (bodySections(current.note.body).summary ?? "", isThoughts(current.note) ? "prompt" : "summary")
        default: (bodySections(current.note.body).notes ?? "", "notes")
        }
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(alignment: .top, spacing: 12) {
                            MeetingLeaf(meeting: current, size: 34).padding(.top, 2)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(current.note.title).font(.serif(.title2)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                                Text(subtitle(current.note)).font(.subheadline).foregroundStyle(Theme.inkMuted)
                            }
                        }
                        WhoWasThere(meeting: current, mine: mine, unwritten: unwritten)
                    }
                    if !isTyped(current) { AudioSection(meeting: current) }
                    SectionTabs(selection: $tab, titles: ["Transcript", isThoughts(current.note) ? "Prompt" : "Summary", "Notes"])
                    HStack {
                        Spacer()
                        if tab == 0 {
                            if mine, !(current.segments ?? []).isEmpty { EditTranscriptButton { correcting = true } }
                            CopyChoices()
                        }
                        CopyButton(text: sectionText.text, what: sectionText.what)
                    }
                    switch tab {
                    case 0: transcript
                    case 1: SummarySection(meeting: current)
                    default:
                        let notes = bodySections(current.note.body).notes
                        if let notes {
                            NotesReading(text: notes, tick: mine ? { box, done in await tickLine(box, done, in: current, vault: vault, housekeeper: housekeeper) } : nil)
                        } else {
                            Text(mine ? "Add what you want to remember. The summary builds on your notes." : "No notes.").foregroundStyle(Theme.inkMuted)
                        }
                        if mine { Button(notes == nil ? "Write notes" : "Edit notes", systemImage: "square.and.pencil") { writing = true }.buttonStyle(.bordered) }
                    }
                    if mine {
                        Label(here(isTyped(current) ? "Written on this iPhone." : "Recorded on this iPhone."), systemImage: deviceName == "iPad" ? "ipad" : "iphone").font(.footnote).foregroundStyle(Theme.sage)
                    } else {
                        Label(editThere(vault.recordedOn(current.note) ?? "another device"), systemImage: "lock")
                            .font(.footnote).foregroundStyle(Theme.sage)
                    }
                }
                .padding(.horizontal, 22).padding(.vertical, 12)
            }
            .onChange(of: jump) { _, index in
                guard let index else { return }
                withAnimation { proxy.scrollTo(rowIndex(of: index, in: current.segments ?? []), anchor: .center) }
                jump = nil
            }
        }
        .background(Theme.paper)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { asking = true } label: { Image(systemName: "sparkles") }
                    .accessibilityLabel("Ask about this meeting")
            }
            // Any meeting can be renamed and moved (F-SYNC-5); only this phone's own are continued
            if unwritten == nil, mine || vault.rootURL != nil {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        // Record more onto this meeting (2026-12-01)
                        if mine, current.note.source == "recorded" {
                            Button("Continue recording", systemImage: "mic") { continueRequest.meetingID = current.id }
                        }
                        ShareLink(item: shareText(
                            current.note, date: subtitle(current.note),
                            transcript: transcriptText(current.segments ?? [], timestamps: copyTimestamps, speakers: copySpeakers, paragraphs: copyParagraphs, breaks: RecordingSession.continuedParts(of: current.note).map(\.offset), speakerName: { $0 == nil ? nil : speakerName($0) })))
                        GiveToAIMenu(meetings: [current])
                        Button("Rename", systemImage: "pencil") { newName = current.note.title }
                        Button("Suggest a name", systemImage: "character.cursor.ibeam") { suggestName() }
                            .disabled(suggesting || assistUnavailableReason() != nil)
                        // Into a folder (plan PN2), also before a vault folder is chosen
                        Menu("Move to folder", systemImage: "folder") {
                            let inFolder = vault.folderID(of: current)
                            Button("Not in a folder") { move(to: nil) }.disabled(inFolder == nil)
                            ForEach(vault.folders, id: \.id) { folder in
                                Button(folder.name) { move(to: folder.id) }.disabled(inFolder == folder.id)
                            }
                        }
                        if mine { Button("Delete meeting", systemImage: "trash", role: .destructive) { deleting = current } }
                    } label: {
                        Label("More", systemImage: "ellipsis.circle").labelStyle(.iconOnly)
                    }
                }
            }
        }
        .deleteMeeting($deleting) { _ in dismiss() }
        .alert("Use this name?", isPresented: Binding(get: { suggested != nil }, set: { if !$0 { suggested = nil } })) {
            Button("Cancel", role: .cancel) {}
            Button("Use this name") {
                if let name = suggested { rename(name) }
            }
        } message: {
            Text(suggested ?? "")
        }
        .alert("Meeting name", isPresented: Binding(get: { newName != nil }, set: { if !$0 { newName = nil } })) {
            TextField("Name", text: Binding(get: { newName ?? "" }, set: { newName = $0 }))
            Button("Cancel", role: .cancel) {}
            Button("Save") { if let name = newName { rename(name) } }
        }
        .sheet(isPresented: $writing) { PhoneNotesEditor(meeting: current, unwritten: unwritten) }
        .sheet(isPresented: $correcting) { TranscriptEditor(meeting: current) }
        .sheet(isPresented: $asking) {
            NavigationStack {
                ScrollView {
                    AskPanel(
                        meetingID: current.id, lines: current.segments ?? [], speakers: speakers,
                        notes: bodySections(current.note.body).notes, startsOpen: true,
                        onJump: { seconds in
                            asking = false
                            tab = 0
                            jump = (current.segments ?? []).lastIndex { $0.start <= seconds + 0.5 }
                        },
                        onAdd: mine ? { turn in
                            Task {
                                await housekeeper.change(current.id, vault: vault) {
                                    addToNotes(&$0, question: turn.question, answer: turn.answer ?? "", now: Date(), deviceID: phoneDeviceID())
                                }
                            }
                        } : nil)
                        .padding(20)
                }
                .background(Theme.paper)
                .navigationTitle("Ask")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { asking = false } } }
            }
            .presentationDetents([.medium, .large])
        }
    }

    @ViewBuilder private var transcript: some View {
        if let segments = current.segments {
            if segments.isEmpty {
                Text("No transcript.").foregroundStyle(Theme.inkMuted)
            }
            let parts = RecordingSession.continuedParts(of: current.note)
            ForEach(transcriptGroups(segments, parts: parts), id: \.first) { group in
                let first = segments[group[0]]
                // Recordings from this iPhone have no speakers yet
                let name = speakerName(first.speaker)
                if let part = parts.first(where: { first.start >= $0.offset - 0.001 && (group[0] == 0 || segments[group[0] - 1].start < $0.offset - 0.001) }) {
                    ContinuedDivider(started: part.started)
                }
                HStack(alignment: .top, spacing: 14) {
                    if hasSpeakers(current) { Circle().fill(Theme.speaker(first.speaker)).frame(width: 34, height: 34)
                        .overlay(Text(String(name.prefix(1))).font(.subheadline.weight(.medium)).foregroundStyle(Theme.speakerInk(first.speaker)))
                        .accessibilityHidden(true) }
                    VStack(alignment: .leading, spacing: 5) {
                        HStack(spacing: 10) {
                            if hasSpeakers(current) { Text(name).font(.body.weight(.semibold)).foregroundStyle(Theme.ink) }
                            Text(clock(first.start)).font(.subheadline.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                        }
                        Text(group.count == 1 ? first.text : joinedText(group.map { segments[$0] })).foregroundStyle(Theme.ink).lineSpacing(3).textSelection(.enabled)
                    }
                }
                .padding(.vertical, 6)
                .id(group[0])
                .accessibilityElement(children: .combine)
            }
        } else {
            Text("The transcript is still syncing from iCloud.").foregroundStyle(Theme.inkMuted)
        }
    }

    /// Positions of the lines in each paragraph shown (same rules as the desktop)
    private func transcriptGroups(_ segments: [Segment], parts: [(offset: Double, started: String)]) -> [[Int]] {
        paragraphs(of: segments, breaks: parts.map(\.offset))
    }

    /// The paragraph a line is in, as the position its row is known by
    private func rowIndex(of line: Int, in segments: [Segment]) -> Int {
        transcriptGroups(segments, parts: RecordingSession.continuedParts(of: current.note)).first { $0.contains(line) }?[0] ?? line
    }

    private func speakerName(_ slot: Int64?) -> String {
        vault.speakerName(slot, in: current.note)
    }

}

/// A meeting's summary, shared by the iPhone's Summary tab and the iPad's Summary pane.
struct SummarySection: View {
    let meeting: VaultMeeting
    // Observed so the model's name and reasons follow a change in Settings
    @AppStorage(cloudAllowedKey) private var cloudOn = false
    @AppStorage(summaryEngineKey) private var engine = appleEngine
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(Assistant.self) private var assistant
    private var current: VaultMeeting { meeting }
    private var mine: Bool { housekeeper.isPhoneMeeting(meeting.note) }

    /// The summary, and for the phone's own meetings the controls to make one (PI19, PI20)
    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
        if let summary = bodySections(current.note.body).summary {
            MarkdownBlocks(text: summary)
        } else {
            Text(isThoughts(current.note) ? "No prompt yet." : "No summary yet.").foregroundStyle(Theme.inkMuted)
        }
        if let meta = current.note.summary, meta.status == "done", bodySections(current.note.body).summary != nil {
            // Only a summary this iPhone made says so; a desktop one names its model
            Text(mine && madeOnDevice(meta.model) ? here("AI generated on this iPhone.") : "AI generated" + (meta.model.map { " by \($0)." } ?? "."))
                .font(.caption).foregroundStyle(Theme.inkMuted)
        }
        if mine {
            switch assistant.work[current.id] {
            case .summarizing?:
                HStack {
                    ProgressView()
                    Text((isThoughts(current.note) ? "Making the prompt " : "Making the summary ")
                         + (activeProvider().map { "with \($0.company)" } ?? here("on this iPhone"))).font(.footnote).foregroundStyle(Theme.inkMuted)
                    Spacer()
                    Button("Stop") { assistant.cancel(current.id) }
                }
            case .waitingToCool?:
                HStack {
                    Label(here(heatSummaryWait), systemImage: "thermometer.medium").font(.footnote).foregroundStyle(Theme.warning)
                    Spacer()
                    Button("Cancel") { assistant.cancel(current.id) }
                }
            case let .failed(message)?:
                Text(message).font(.footnote).foregroundStyle(Theme.warning)
                makeSummary
            case nil:
                makeSummary
            }
        }
        }
    }

    private var summarizeButton: some View {
        let none = bodySections(current.note.body).summary == nil
        return Button(isThoughts(current.note) ? (none ? "Make it a prompt" : "Make the prompt again") : (none ? "Summarize" : "Summarize again")) {
            assistant.summarize(current.id, vault: vault, housekeeper: housekeeper)
        }
        .buttonStyle(.bordered)
        .disabled(current.segments?.isEmpty ?? true)
    }

    /// The button, or why there cannot be a summary now, said before it is tapped
    @ViewBuilder private var makeSummary: some View {
        if let reason = assistUnavailableReason() {
            Text("\(reason) Your transcript works as usual.").font(.footnote).foregroundStyle(Theme.inkMuted)
        } else {
            summarizeButton
        }
    }
}

/// The desktop's groups of settings (spec-ipad.md): tabs on iPad, one list on iPhone.
enum SettingsGroup: String, CaseIterable, Identifiable {
    case general = "General", recordings = "Recordings", models = "Models", sync = "Sync", privacy = "Privacy"
    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .general: "slider.horizontal.3"
        case .recordings: "mic"
        case .models: "cylinder.split.1x2"
        case .sync: "icloud"
        case .privacy: "checkmark.shield"
        }
    }
}

struct SettingsView: View {
    var body: some View {
        NavigationStack {
            SettingsForm()
                .paperTitle("Settings")
        }
    }
}

/// Every setting, or one group of them.
struct SettingsForm: View {
    var group: SettingsGroup?
    @Environment(VaultStore.self) private var vault
    @AppStorage("audioRetention") private var retention = Retention.standard.rawValue
    @AppStorage(autoNameKey) private var autoName = true
    @AppStorage(titleFormatKey) private var nameFormat = defaultTitleFormat
    @State private var showDisclosure = false
    @State private var picking = false
    @State private var askCellular = false
    @State private var cannotShow = false
    /// An empty folder just chosen, waiting for a yes to start a library in it
    @State private var starting: URL?
    @State private var cannotStart = false
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.openURL) private var openURL

    /// The one line that says how sync is doing, and what only this device has
    private var syncLine: String {
        if case let .failed(why) = vault.state { return why }
        if vault.state == .loading { return "Reading your library." }
        let (here, coming) = (vault.onlyHere.count, vault.contents.waitingForICloud)
        if here > 0 { return Quire.here(here == 1 ? "1 meeting is only on this iPhone so far." : "\(here) meetings are only on this iPhone so far.") }
        if coming > 0 { return "Waiting for \(coming) file\(coming == 1 ? "" : "s") to arrive." }
        return "Up to date. \(vault.contents.meetings.count) meeting\(vault.contents.meetings.count == 1 ? "" : "s")."
    }

    var body: some View {
        Form {
            Group {
                if shows(.sync) {
                    Section {
                        if vault.folderName != nil {
                            VStack(alignment: .leading, spacing: 4) {
                                Text("Folder")
                                Text(vault.place ?? "").font(.footnote).foregroundStyle(Theme.inkMuted).textSelection(.enabled)
                            }
                            .accessibilityElement(children: .combine)
                            if let url = vault.filesURL {
                                Button("Show in Files") { openURL(url) { if !$0 { cannotShow = true } } }
                            }
                            Text(syncLine).font(.footnote).foregroundStyle(Theme.inkMuted).accessibilityIdentifier("sync-line")
                            Button("Sync now") { Task { await housekeeper.run(vault: vault); vault.reload() } }
                            Button("Stop using this folder", role: .destructive) { vault.forget() }
                        } else {
                            Button("Choose the folder") { showDisclosure = true }
                        }
                        MoreAbout("Every device shows every meeting. Move and rename a meeting anywhere. Its transcript, notes and summary are changed on the device that recorded it, so two devices never disagree. Audio stays where it was recorded.")
                    } header: {
                        Text("Sync your devices")
                    } footer: {
                        Text("Optional. Pick the folder Chatterleaf already uses on your other device, or an empty one to start with.")
                    }
                }
                if shows(.recordings) {
                    Section {
                        Picker("Keep audio", selection: $retention) {
                            ForEach(Retention.allCases, id: \.rawValue) { Text($0.label).tag($0.rawValue) }
                        }
                        MoreAbout(here("Changes apply to new recordings. Audio stays on this iPhone and is never put in the Chatterleaf folder. Deleting removes it from this iPhone and from that folder, checked file by file. Deletion runs when Chatterleaf opens, when you return to it and when iOS allows a background check, so an iPhone that is not used cannot delete anything."))
                    } header: {
                        Text("Audio retention")
                    } footer: {
                        // What deletion cannot reach stays in view (Phase N review)
                        Text((Retention(rawValue: retention) ?? .standard).explanation
                            + " iCloud's Recently Deleted, backups and low-level storage recovery are outside Chatterleaf's control.")
                    }
                }
                if shows(.models) {
                    TranscriptionSection(askCellular: $askCellular)
                }
                if shows(.recordings) {
                    Section("Recording") {
                        NavigationLink("Telling people you're recording") { ConsentGuideView() }
                        NavigationLink(here("Audio on this iPhone")) { SavedAudioView() }
                        NavigationLink("Recording report") { RecordingReportView() }
                    }
                }
                if shows(.privacy) {
                    CloudSwitchSection()
                }
                if shows(.models) {
                    SummaryModelSection()
                    BuiltInModelSection()
                }
                if shows(.general) {
                    Section {
                        Toggle("Name meetings automatically", isOn: $autoName).tint(Theme.accentStrong)
                        TextField("Name format", text: $nameFormat)
                            .autocorrectionDisabled().textInputAutocapitalization(.never)
                            .accessibilityLabel("Name format")
                        Text("Example: " + formatTitle(nameFormat, TitleFields(
                            start: Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: Date()),
                            topic: "Budget review", folder: "Garden Club")))
                            .font(.footnote).foregroundStyle(Theme.ink)
                        MoreAbout("In the format, {date} is the day (2026-11-03), {short date} a shorter one (11.03.26), {time} the start time (14.05), {topic} what the meeting was about and {folder} its folder. A name you typed is never replaced.")
                    } header: {
                        Text("Meeting names")
                    } footer: {
                        Text("The model chosen under Summaries and Ask names a recording when it ends.")
                    }
                }
                if shows(.privacy) { AboutSection() }
            }
            // Plain rows on paper, no boxes (plan PAD5)
            .paperRow()
        }
        .scrollDismissesKeyboard(.immediately)
        // On the iPad the form sits under the Settings tabs, which carry the strip
        .paperPage(strip: group == nil)
        .alert("Use a Chatterleaf folder?", isPresented: $showDisclosure) {
            Button("Cancel", role: .cancel) {}
            Button("Choose the folder") { picking = true }
        } message: {
            Text(vaultDisclosure)
        }
        .alert("The Files app could not open this folder", isPresented: $cannotShow) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("Open Files and go to: " + (vault.place ?? ""))
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
            if case let .success(url) = result {
                use(url)
            }
        }
        .alert("Start a new library here?", isPresented: Binding(get: { starting != nil }, set: { if !$0 { starting = nil } }), presenting: starting) { url in
            Button("Cancel", role: .cancel) {}
            Button("Start here") {
                if VaultStore.startLibrary(in: url) { use(url) } else { cannotStart = true }
            }
        } message: { url in
            Text("\u{201C}\(url.lastPathComponent)\u{201D} is empty. If you already use Chatterleaf with this folder on another device, cancel and let the folder finish syncing first.")
        }
        .alert("A library could not be started there", isPresented: $cannotStart) { Button("OK", role: .cancel) {} } message: {
            Text("Choose another folder and try again.")
        }
    }

    /// Opens a chosen folder, or offers to start a library in an empty one.
    private func use(_ url: URL) {
        guard !VaultStore.isEmptyFolder(url) else {
            starting = url
            return
        }
        vault.open(url)
        Task { await housekeeper.run(vault: vault) }
    }

    private func shows(_ wanted: SettingsGroup) -> Bool { group == nil || group == wanted }
}

/// Continue recording (the owner's request, 2026-12-01): a meeting screen or Home asks for one of
/// the phone's own meetings to be continued; the root view opens the recording screen for it.
@MainActor @Observable
final class ContinueRequest {
    var meetingID: String?
    /// "New meeting in <folder>": the root view starts a recording filed in this folder
    var recordFolderID: String?
    /// A meeting is being read to be continued: typing waits, so no words miss the recording
    var opening = false
}

/// "Continued at 14:05" above the first line of each continued part.
struct ContinuedDivider: View {
    let started: String
    var body: some View {
        let date = parseTimestamp(started)
        let label = date.map { d in
            Calendar.current.isDateInToday(d)
                ? "Continued at " + d.formatted(date: .omitted, time: .shortened)
                : "Continued " + d.formatted(.dateTime.day().month(.abbreviated).hour().minute())
        } ?? "Continued"
        HStack(spacing: 10) {
            Rectangle().fill(Theme.line).frame(height: 1)
            Text(label).font(.caption).foregroundStyle(Theme.inkMuted).fixedSize()
            Rectangle().fill(Theme.line).frame(height: 1)
        }
        .padding(.vertical, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }
}

/// Where iOS puts a copy of a file shared to Chatterleaf (LSSupportsOpeningDocumentsInPlace is off).
func sharedInbox() -> URL {
    FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("Inbox", isDirectory: true)
}

/// Only Chatterleaf's own copy of a shared file is ever removed, never a file elsewhere.
func isSharedCopy(_ url: URL) -> Bool {
    let inbox = sharedInbox().standardizedFileURL.resolvingSymlinksInPath().path + "/"
    return url.standardizedFileURL.resolvingSymlinksInPath().path.hasPrefix(inbox)
}

/// Copies left behind when the app was ended in the middle of an import go after a day.
func clearOldSharedCopies(now: Date = Date()) {
    let fm = FileManager.default
    let inbox = sharedInbox()
    for name in (try? fm.contentsOfDirectory(atPath: inbox.path)) ?? [] {
        let url = inbox.appendingPathComponent(name)
        let made = (try? url.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? now
        if now.timeIntervalSince(made) > 24 * 3600 { try? fm.removeItem(at: url) }
    }
}
