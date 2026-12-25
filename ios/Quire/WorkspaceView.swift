// The iPad workspace (spec-ipad.md IP4): the desktop's format on a wide window. A sidebar that
// folds to a rail of icons, and one page beside it. The iPhone layout stays for narrow windows.

import RecordingKit
import SwiftUI
import VaultKit

enum Page: Hashable {
    case home, meeting(String), live, people(String?), promises, settings, about
}

/// What the workspace shows. Held by the root view, so a window made narrow and wide again comes
/// back to the same page.
@MainActor
@Observable
final class Workspace {
    var page: Page = .home {
        didSet {
            if page != oldValue { openOver = false }
            // Never shown there: not for a later visit
            if sought != nil { sought = nil }
        }
    }
    /// The sidebar beside the page, as it was left
    var pinnedOpen = UserDefaults.standard.object(forKey: "sidebarOpen") as? Bool ?? true {
        didSet { UserDefaults.standard.set(pinnedOpen, forKey: "sidebarOpen") }
    }
    /// The sidebar over the page, in a window too narrow for both
    var openOver = false
    var openFolders: Set<String> = []
    var query = ""
    /// The words a search result was opened for, until its page has shown them
    var sought: Found?
    /// A new meeting that holds nothing yet, so it is not a file (F-PAD-8)
    var draft: VaultMeeting?
    var reminderShown = false

    func newMeeting(in folderID: String? = nil) {
        let note = typedMeeting(title: defaultMeetingTitle(Date()), now: Date(), deviceID: phoneDeviceID())
        draft = VaultMeeting(note: note, folderID: folderID, segments: [])
        page = .meeting(note.id)
    }
}

struct WorkspaceView: View {
    @Environment(Housekeeper.self) private var housekeeper
    @Bindable var workspace: Workspace
    let live: LiveRecording?
    let importNote: String?
    let latest: VaultMeeting?
    var onRecord: () -> Void
    var onOptions: () -> Void
    var onThoughts: () -> Void
    var onImport: () -> Void
    var onCloseFailed: (LiveRecording) -> Void
    @State private var naming: String?
    @State private var folderName = ""
    @FocusState private var searching: Bool

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let canPin = WorkspaceLayout(width: width, sidebarOpen: true).sidebar == .pinned
            let layout = WorkspaceLayout(width: width, sidebarOpen: canPin ? workspace.pinnedOpen : workspace.openOver)
            let toggle = {
                withAnimation(.easeOut(duration: 0.18)) {
                    if canPin { workspace.pinnedOpen.toggle() } else { workspace.openOver.toggle() }
                }
            }
            // From the top: the sidebar runs on under the keyboard, the page ends above it
            HStack(alignment: .top, spacing: 0) {
                if layout.sidebar == .pinned {
                    sidebar(toggle)
                } else {
                    rail(toggle).accessibilityHidden(layout.sidebar == .over)
                }
                Rectangle().fill(Theme.line).frame(width: 1).ignoresSafeArea()
                VStack(spacing: 0) {
                    if let notice = housekeeper.shownNotice { banner(notice) }
                    page(layout).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .frame(height: geo.size.height)
                .accessibilityHidden(layout.sidebar == .over)
            }
            .frame(width: width, height: geo.size.height, alignment: .top)
            .environment(\.pageIsShort, geo.size.height < 440)
            .overlay(alignment: .leading) {
                if layout.sidebar == .over {
                    ZStack(alignment: .leading) {
                        Button(action: toggle) { Color.black.opacity(0.28).ignoresSafeArea() }
                            .buttonStyle(.plain).accessibilityLabel("Close the sidebar")
                        sidebar(toggle).compositingGroup().shadow(color: .black.opacity(0.2), radius: 18)
                            .transition(.move(edge: .leading))
                    }
                    .accessibilityAddTraits(.isModal)
                }
            }
            .focusedSceneValue(\.workspaceKeys, keys(canPin: canPin, toggle: toggle))
        }
        .background(Theme.paper.ignoresSafeArea())
        .folderNaming($naming, name: $folderName)
    }

    // ===== Page =====

    /// The meeting being recorded opens as the recording, never as a file to edit beside it
    private var liveID: String? { live.flatMap { $0.recorder.meetingID ?? $0.resume?.id } }

    @ViewBuilder private func page(_ layout: WorkspaceLayout) -> some View {
        switch workspace.page {
        case .live where live != nil: livePage(layout)
        case let .meeting(id) where live != nil && id == liveID: livePage(layout)
        case let .meeting(id):
            MeetingPage(id: id, workspace: workspace, recording: live != nil).id(id)
        case let .people(person): PeoplePage(selected: person, width: layout.contentWidth) { workspace.page = $0 }
        case .promises: PromisesPage(openMeeting: { workspace.page = .meeting($0.id) }, openPerson: { workspace.page = .people($0) }, titled: true)
        case .settings: SettingsView()
        case .about: AboutPage()
        case .home, .live:
            HomePage(
                recording: live != nil, importNote: importNote, latest: latest, onNew: { workspace.newMeeting() },
                onRecord: onRecord, onOptions: onOptions, onThoughts: onThoughts,
                onVault: { SettingsRequest.shared.open(.library, row: "sync") })
        }
    }

    @ViewBuilder private func livePage(_ layout: WorkspaceLayout) -> some View {
        if let live { LivePage(live: live, workspace: workspace) { onCloseFailed(live) } }
    }

    private func banner(_ text: String) -> some View {
        HStack(alignment: .top) {
            Text(text).font(.footnote).foregroundStyle(Theme.ink).frame(maxWidth: .infinity, alignment: .leading)
            Button { housekeeper.dismissNotice() } label: { Image(systemName: "xmark") }.tint(Theme.ink).accessibilityLabel("Close this message")
        }
        .padding(.horizontal, 20).padding(.vertical, 10)
        .background(Theme.warningTint)
    }

    private func keys(canPin: Bool, toggle: @escaping () -> Void) -> WorkspaceKeys {
        WorkspaceKeys(
            new: { workspace.newMeeting() },
            record: { if live == nil { onRecord() } else { workspace.page = .live } },
            sidebar: toggle,
            search: {
                if canPin { workspace.pinnedOpen = true } else { workspace.openOver = true }
                // The field has to be there before it can take the cursor
                Task { try? await Task.sleep(for: .milliseconds(250)); searching = true }
            })
    }

    // ===== Rail =====

    private func rail(_ toggle: @escaping () -> Void) -> some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(spacing: 12) {
                    Image("Mark").resizable().frame(width: 34, height: 34).accessibilityHidden(true)
                    RailButton(name: "Open the sidebar", symbol: "sidebar.left", action: toggle)
                    RailButton(name: "Home", symbol: "house", selected: workspace.page == .home) { workspace.page = .home }
                    RailButton(name: "People", symbol: "person.2", selected: isPeople) { workspace.page = .people(nil) }
                    RailButton(name: "Promises", symbol: "checkmark.square", selected: workspace.page == .promises) { workspace.page = .promises }
                    RailButton(name: "New meeting", symbol: "square.and.pencil", fill: Theme.accentStrong) { workspace.newMeeting() }
                    if let live {
                        RailButton(name: "Go to the recording", symbol: live.recorder.phase == .paused ? "pause.fill" : "waveform", fill: Theme.danger) { workspace.page = .live }
                    } else {
                        RailButton(name: "Record now", symbol: "mic", action: onRecord)
                    }
                    RailButton(name: "Import audio", symbol: "square.and.arrow.down", action: onImport)
                }
                .padding(.vertical, 14)
                .frame(maxWidth: .infinity)
            }
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize)
            // At the foot, where they are when the sidebar is open
            VStack(spacing: 12) {
                RailButton(name: "Settings", symbol: "gearshape", selected: workspace.page == .settings) { workspace.page = .settings }
                RailButton(name: "About", symbol: "info.circle", selected: workspace.page == .about) { workspace.page = .about }
            }
            .padding(.vertical, 10)
        }
        .frame(width: WorkspaceLayout.railWidth)
        .background(Theme.surface.ignoresSafeArea())
    }

    private var isPeople: Bool { if case .people = workspace.page { true } else { false } }

    // ===== Sidebar =====

    private func sidebar(_ toggle: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Image("Mark").resizable().frame(width: 28, height: 28).accessibilityHidden(true)
                Text("Chatterleaf").font(.serif(.title2)).foregroundStyle(Theme.ink).lineLimit(1).minimumScaleFactor(0.6)
                Spacer()
                Button(action: toggle) { Image(systemName: "sidebar.left").frame(width: 44, height: 44) }
                    .tint(Theme.inkMuted).accessibilityLabel("Close the sidebar").hoverEffect()
            }
            .padding(.leading, 16).padding(.trailing, 8).padding(.top, 8)
            VStack(spacing: 10) {
                Button { workspace.newMeeting() } label: { WideLabel("New meeting", symbol: "square.and.pencil") }
                    .foregroundStyle(Theme.onAccent).background(Theme.accentStrong, in: .rect(cornerRadius: 8))
                if let live {
                    Button { workspace.page = .live } label: {
                        WideLabel(live.recorder.phase == .paused ? "Paused \(clock(live.recorder.elapsed))" : "Recording \(clock(live.recorder.elapsed))", symbol: "waveform")
                            .monospacedDigit()
                    }
                    .foregroundStyle(Theme.onAccent).background(Theme.danger, in: .rect(cornerRadius: 8))
                    .accessibilityLabel("Go to the recording").accessibilityValue(clock(live.recorder.elapsed))
                } else {
                    Button(action: onRecord) { WideLabel("Record now", symbol: "mic") }
                        .foregroundStyle(Theme.ink).background(Theme.paper, in: .rect(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.line))
                }
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass").foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
                    TextField("Search meeting content", text: $workspace.query, prompt: Text("Search meetings...").foregroundStyle(Theme.inkMuted))
                        .accessibilityLabel("Search meeting content")
                        .focused($searching).autocorrectionDisabled().textInputAutocapitalization(.never).submitLabel(.search)
                    if !workspace.query.isEmpty {
                        Button { workspace.query = "" } label: { Image(systemName: "xmark.circle.fill") }
                            .tint(Theme.inkMuted).accessibilityLabel("Clear the search")
                    }
                }
                .padding(.horizontal, 12).frame(minHeight: 44)
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.lineStrong))
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 12).padding(.top, 6)
            VStack(spacing: 2) {
                SideRow(name: "Home", symbol: "house", selected: workspace.page == .home) { workspace.page = .home }
                SideRow(name: "People", symbol: "person.2", selected: isPeople) { workspace.page = .people(nil) }
                SideRow(name: "Promises", symbol: "checkmark.square", selected: workspace.page == .promises) { workspace.page = .promises }
            }
            .padding(.horizontal, 8).padding(.top, 10)
            MeetingTreeView(workspace: workspace, liveID: liveID) { id, name in
                folderName = name
                naming = id
            }
            if !searching { foot }
        }
        // A fixed width holds only so large a text
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .frame(width: WorkspaceLayout.sidebarWidth)
        // While searching, the room above the keyboard goes to what was found
        .ignoresSafeArea(.keyboard, edges: searching ? [] : .bottom)
        .background(Theme.surface.ignoresSafeArea())
    }

    private var foot: some View {
        VStack(spacing: 0) {
            Rectangle().fill(Theme.line).frame(height: 1)
            VStack(alignment: .leading, spacing: 2) {
                if let importNote {
                    Text(importNote).font(.footnote).foregroundStyle(Theme.inkMuted).padding(.horizontal, 8).padding(.vertical, 4)
                }
                SideRow(name: "Import audio", symbol: "square.and.arrow.down", action: onImport)
                SideRow(name: "Settings", symbol: "gearshape", selected: workspace.page == .settings) { workspace.page = .settings }
                SideRow(name: "About", symbol: "info.circle", selected: workspace.page == .about) { workspace.page = .about }
                Text("Chatterleaf \(versionAndBuild)").font(.caption).foregroundStyle(Theme.inkMuted).padding(.horizontal, 8).padding(.top, 4)
            }
            .padding(.horizontal, 8).padding(.vertical, 8)
        }
    }
}

/// What the keyboard shortcuts and the iPad's menu bar do, whichever page is open
struct WorkspaceKeys {
    let new, record, sidebar, search: () -> Void
}

extension EnvironmentValues {
    /// The keyboard leaves little of the page (a small iPad on its side): what is not being
    /// typed in steps aside
    @Entry var pageIsShort = false
}

extension FocusedValues {
    @Entry var workspaceKeys: WorkspaceKeys?
}

struct WorkspaceCommands: Commands {
    @FocusedValue(\.workspaceKeys) private var keys
    @AppStorage("transcriptHidden") private var transcriptHidden = false

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Meeting") { keys?.new() }.keyboardShortcut("n").disabled(keys == nil)
            Button("Record Now") { keys?.record() }.keyboardShortcut("r").disabled(keys == nil)
        }
        // In place of the system's own sidebar command, which has the same keys: iPadOS stops an
        // app whose menus use one shortcut twice. For the same reason Search is not plain Command-F
        CommandGroup(replacing: .sidebar) {
            Button("Show or Hide the Sidebar") { keys?.sidebar() }.keyboardShortcut("s", modifiers: [.command, .control]).disabled(keys == nil)
            Button("Show or Hide the Transcript") { transcriptHidden.toggle() }.keyboardShortcut("\\").disabled(keys == nil)
            Button("Search Meetings") { keys?.search() }.keyboardShortcut("f", modifiers: [.command, .shift]).disabled(keys == nil)
        }
    }
}

/// The sidebar's icons share one column, whatever their own shape and the text size
private struct SideIcon: ViewModifier {
    @ScaledMetric(relativeTo: .subheadline) private var width = 22.0
    func body(content: Content) -> some View { content.frame(width: width) }
}

private extension View {
    func sideIcon() -> some View { modifier(SideIcon()) }
}

var appVersion: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "" }

/// With the build in brackets, as TestFlight writes it: several builds can carry one version
var versionAndBuild: String {
    guard let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String else { return appVersion }
    return "\(appVersion) (\(build))"
}

private struct WideLabel: View {
    let name: String
    let symbol: String
    init(_ name: String, symbol: String) { (self.name, self.symbol) = (name, symbol) }
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).sideIcon().accessibilityHidden(true)
            Text(name).font(.subheadline.weight(.semibold))
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12).frame(minHeight: 44).contentShape(.rect)
    }
}

private struct RailButton: View {
    let name: String
    let symbol: String
    var selected = false
    var fill: Color?
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 18))
                .foregroundStyle(fill == nil ? (selected ? Theme.ink : Theme.inkMuted) : Theme.onAccent)
                .frame(width: 44, height: 44)
                .background(fill ?? (selected ? Theme.surfaceHover : .clear), in: .rect(cornerRadius: 8))
        }
        .buttonStyle(.plain).hoverEffect()
        .accessibilityLabel(name).accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityShowsLargeContentViewer { Label(name, systemImage: symbol) }
    }
}

/// One line of the sidebar
struct SideRow: View {
    let name: String
    let symbol: String
    var selected = false
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol).sideIcon().accessibilityHidden(true)
                Text(name).font(.subheadline.weight(selected ? .semibold : .regular))
                Spacer(minLength: 0)
            }
            .foregroundStyle(selected ? Theme.ink : Theme.inkMuted)
            .padding(.horizontal, 8).frame(minHeight: 40)
            .background(selected ? Theme.surfaceHover : .clear, in: .rect(cornerRadius: 6))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

// ===== Meetings in the sidebar =====

/// Folders with their meetings, then the meetings in no folder; or, while searching, what was found.
private struct MeetingTreeView: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Bindable var workspace: Workspace
    let liveID: String?
    /// Asks for a folder's name: "" and no name for a new folder
    let onName: (String, String) -> Void
    @State private var deleting: Folder?
    @State private var hits: [MeetingHit] = []
    @State private var searched = ""

    private struct SearchKey: Equatable {
        let query: String
        let meetings: [String]
    }

    private var query: String { workspace.query.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let meetings = vault.allMeetings
        VStack(spacing: 0) {
            HStack {
                Text(query.isEmpty ? "MEETING NOTES" : "FOUND").font(.caption.weight(.semibold)).kerning(0.6).foregroundStyle(Theme.inkMuted)
                    .accessibilityLabel(query.isEmpty ? "Meeting notes" : "Found").accessibilityAddTraits(.isHeader)
                Spacer()
                if query.isEmpty {
                    Button { onName("", "") } label: { Image(systemName: "folder.badge.plus").frame(width: 44, height: 40) }
                        .tint(Theme.inkMuted).accessibilityLabel("New folder").hoverEffect()
                }
            }
            .frame(minHeight: 40)
            .padding(.leading, 16).padding(.trailing, 8).padding(.top, 10)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    if query.isEmpty { tree(meetings) } else { found }
                }
                .padding(.horizontal, 8).padding(.bottom, 12)
            }
            // Dropped beside the folders: out of its folder
            .dropDestination(for: String.self) { ids, _ in drop(ids, into: nil) }
        }
        .folderDeleting($deleting)
        .task(id: SearchKey(query: query, meetings: query.isEmpty ? [] : meetings.map { "\($0.id) \($0.note.rev)" })) { await search(meetings) }
    }

    private func search(_ meetings: [VaultMeeting]) async {
        guard !query.isEmpty else {
            (hits, searched) = ([], "")
            return
        }
        try? await Task.sleep(for: .milliseconds(200))
        guard !Task.isCancelled else { return }
        let folders = Dictionary(vault.folders.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let names = Dictionary(meetings.compactMap { m in vault.home(of: m).flatMap { folders[$0] }.map { (m.id, $0) } }, uniquingKeysWith: { a, _ in a })
        let words = query
        let result = await Task.detached { searchMeetings(words, in: meetings) { names[$0.id] } }.value
        guard !Task.isCancelled else { return }
        (hits, searched) = (result, words)
    }

    @ViewBuilder private var found: some View {
        ForEach(hits) { hit in
            Button {
                workspace.page = .meeting(hit.id)
                workspace.sought = hit.sought.map { Found(meeting: hit.id, words: $0) }
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(meetingLabel(hit.meeting.note).title).font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink).lineLimit(2)
                    if let snippet = hit.snippet { Text(snippet).font(.footnote).foregroundStyle(Theme.inkMuted).lineLimit(3) }
                    Text([hit.sought?.whereText, shortDate(meetingLabel(hit.meeting.note)), vault.folderName(vault.home(of: hit.meeting))].compactMap(\.self).joined(separator: " · ")).font(.caption).foregroundStyle(Theme.inkMuted)
                }
                .multilineTextAlignment(.leading)
                .padding(.horizontal, 8).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(workspace.page == .meeting(hit.id) ? Theme.surfaceHover : .clear, in: .rect(cornerRadius: 6))
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
        if hits.isEmpty, searched == query {
            Text("Nothing found for \u{201C}\(query)\u{201D}.").font(.footnote).foregroundStyle(Theme.inkMuted).padding(8)
        }
    }

    @ViewBuilder private func tree(_ meetings: [VaultMeeting]) -> some View {
        let tree = MeetingTree(meetings: meetings, folders: vault.folders) { vault.home(of: $0) }
        ForEach(tree.folders) { group in
            let open = workspace.openFolders.contains(group.id)
            Button {
                withAnimation(.easeOut(duration: 0.15)) {
                    if open { workspace.openFolders.remove(group.id) } else { workspace.openFolders.insert(group.id) }
                }
            } label: {
                HStack(spacing: 10) {
                    LeafOutline().fill(vault.leafColor(group.id).opacity(open ? 1 : 0.75)).frame(width: 18, height: 18).frame(width: 22).accessibilityHidden(true)
                    Text(group.folder.name).font(.subheadline).foregroundStyle(Theme.ink).lineLimit(1)
                    Text("\(group.meetings.count)").font(.caption).foregroundStyle(Theme.inkMuted)
                    Spacer(minLength: 0)
                    Image(systemName: open ? "chevron.down" : "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
                }
                .padding(.horizontal, 8).frame(minHeight: 40).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(group.folder.name), \(group.meetings.count) meeting\(group.meetings.count == 1 ? "" : "s")")
            .accessibilityValue(open ? "Open" : "Closed")
            .contextMenu {
                Button("New meeting here", systemImage: "square.and.pencil") { workspace.newMeeting(in: group.id) }
                GiveToAIMenu(meetings: group.meetings, folder: group.folder.name)
                Button("Rename", systemImage: "pencil") { onName(group.id, group.folder.name) }
                Button("Delete folder", systemImage: "trash", role: .destructive) { deleting = group.folder }
            }
            .dropDestination(for: String.self) { ids, _ in drop(ids, into: group.id) }
            if open {
                ForEach(group.meetings) { row($0).padding(.leading, 18) }
                if group.meetings.isEmpty {
                    Text("No meetings").font(.footnote).foregroundStyle(Theme.inkMuted).padding(.leading, 56).padding(.vertical, 6)
                }
            }
        }
        ForEach(tree.unfiled) { row($0) }
        if meetings.isEmpty {
            Text(vault.state == .loading ? "Reading your library" : "No meetings yet").font(.footnote).foregroundStyle(Theme.inkMuted).padding(8)
        }
    }

    @ViewBuilder private func row(_ meeting: VaultMeeting) -> some View {
        let selected = workspace.page == .meeting(meeting.id) || (meeting.id == liveID && workspace.page == .live)
        let label = meetingLabel(meeting.note)
        let button = Button { workspace.page = meeting.id == liveID ? .live : .meeting(meeting.id) } label: {
            HStack(spacing: 10) {
                if meeting.id == liveID {
                    Image(systemName: "waveform").sideIcon().foregroundStyle(Theme.danger).accessibilityHidden(true)
                } else {
                    MeetingLeaf(meeting: meeting, size: 22)
                }
                Text(label.title).font(.subheadline.weight(selected ? .semibold : .regular)).foregroundStyle(Theme.ink).lineLimit(1)
                Spacer(minLength: 0)
                Text(shortDate(label)).font(.caption).foregroundStyle(Theme.inkMuted).lineLimit(1).fixedSize()
                if let device = vault.recordedOn(meeting.note) {
                    // A small picture, so the name keeps its room
                    Image(systemName: device == "iPhone" ? "iphone" : device == "iPad" ? "ipad" : "laptopcomputer").font(.caption2).foregroundStyle(Theme.inkMuted)
                        .accessibilityLabel("Recorded on \(device)")
                }
            }
            .padding(.horizontal, 8).frame(minHeight: 40)
            .background(selected ? Theme.surfaceHover : .clear, in: .rect(cornerRadius: 6))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        // Any meeting can be moved, by dragging or from the menu
        if meeting.id != liveID {
            button
                .contextMenu {
                    GiveToAIMenu(meetings: [meeting])
                    MoveMenu(meeting: meeting)
                }
                .draggable(meeting.id)
        } else {
            button
        }
    }

    private func drop(_ ids: [String], into folderID: String?) -> Bool {
        // Text dragged in from elsewhere is not one of our meetings
        guard let id = ids.first, id != liveID, let meeting = vault.meeting(id), vault.home(of: meeting) != folderID else { return false }
        Task { await housekeeper.move(id, toFolder: folderID, vault: vault) }
        return true
    }
}

/// "Move to folder", for any meeting
struct MoveMenu: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    let meeting: VaultMeeting
    var body: some View {
        Menu("Move to folder", systemImage: "folder") {
            let home = vault.home(of: meeting)
            Button("Not in a folder") { move(nil) }.disabled(home == nil)
            ForEach(vault.folders, id: \.id) { folder in
                Button(folder.name) { move(folder.id) }.disabled(home == folder.id)
            }
        }
    }

    private func move(_ folderID: String?) {
        let id = meeting.id
        Task { await housekeeper.move(id, toFolder: folderID, vault: vault) }
    }
}

// ===== Home =====

struct HomePage: View {
    @Environment(VaultStore.self) private var vault
    @Environment(\.dynamicTypeSize) private var textSize
    @AppStorage("transcriptOnly") private var transcriptOnly = false
    @Environment(ContinueRequest.self) private var request
    let recording: Bool
    let importNote: String?
    let latest: VaultMeeting?
    var onNew: () -> Void
    var onRecord: () -> Void
    var onOptions: () -> Void
    var onThoughts: () -> Void
    var onVault: () -> Void

    // The same paper scene as the iPhone's Home (plan PAD2, PAD3, PAD6): the leaf is the record
    // button, the other choices are plain text links under it
    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(spacing: 0) {
                    // Centred up and down, as on a sheet of paper
                    Spacer(minLength: 28)
                    VStack(spacing: 6) {
                        Text("Record & Transcribe").font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                        Text(Date.now.formatted(.dateTime.weekday(.wide).day().month(.wide))).font(.subheadline).foregroundStyle(Theme.inkMuted)
                    }
                    .padding(.bottom, 8)
                    .arrives(0)
                    PaperBand(height: min(360, max(280, geo.size.height * 0.32))) {
                        Button(action: onRecord) {
                            RecordLeaf(size: 170).contentShape(LeafOutline())
                        }
                        .buttonStyle(PressableStyle())
                        .hoverEffect(.lift)
                        .disabled(recording)
                        .opacity(recording ? 0.5 : 1)
                        .accessibilityLabel("Record")
                        .accessibilityHint("Starts recording at once with your last choices")
                        .simultaneousGesture(LongPressGesture(minimumDuration: 0.5).onEnded { _ in onOptions() })
                        .accessibilityAction(named: "Recording options", onOptions)
                    }
                    VStack(spacing: 18) {
                        Text(importNote ?? (recording ? "Recording" : "Tap the leaf to record")).font(.subheadline).foregroundStyle(Theme.inkMuted)
                        AnyLayout(textSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 14)) : AnyLayout(HStackLayout(spacing: 32))) {
                            Button("New meeting", action: onNew)
                            Button("Recording options", action: onOptions)
                            Button("Record my thoughts", action: onThoughts)
                        }
                        .font(.subheadline).underline().foregroundStyle(Theme.ink)
                        .buttonStyle(.plain).hoverEffect(.highlight)
                        if let latest {
                            Button { request.meetingID = latest.id } label: {
                                Text("Continue \u{201C}\(latest.note.title)\u{201D}").lineLimit(1)
                            }
                            .buttonStyle(.plain)
                            .font(.footnote).foregroundStyle(Theme.inkMuted).frame(minHeight: 32)
                            .accessibilityHint("Records more onto your most recent recording")
                        }
                        Toggle("Transcript only: do not save audio", isOn: $transcriptOnly).fixedSize().tint(Theme.accentStrong).foregroundStyle(Theme.inkMuted).font(.footnote)
                        vaultNote.padding(.top, 8)
                    }
                    .disabled(recording)
                    .opacity(recording ? 0.5 : 1)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 24)
                    .padding(.top, 10)
                    .arrives(3)
                    Spacer(minLength: 40)
                }
                .frame(maxWidth: .infinity, minHeight: geo.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
    }

    @ViewBuilder private var vaultNote: some View {
        switch vault.state {
        case .none:
            VStack(spacing: 8) {
                Text("To see the same meetings as your computer, choose the folder it syncs with.").foregroundStyle(Theme.inkMuted)
                Button("Choose the folder", action: onVault).foregroundStyle(Theme.accentStrong).frame(minHeight: 32)
            }
            .font(.subheadline)
        case .loading: ProgressView("Reading your library")
        case let .failed(message):
            VStack(spacing: 8) {
                Text(message).foregroundStyle(Theme.warning)
                Button("Open Sync settings", action: onVault).foregroundStyle(Theme.accentStrong).frame(minHeight: 32)
            }
            .font(.subheadline)
        case .ready:
            if vault.contents.newerFormat {
                Text("This library was made by a newer version of Chatterleaf. Update the app to edit it.").font(.footnote).foregroundStyle(Theme.warning)
            }
            if vault.contents.waitingForICloud > 0 {
                Text("Waiting for iCloud to download \(vault.contents.waitingForICloud) file(s)").font(.footnote).foregroundStyle(Theme.inkMuted)
            }
        }
    }
}

