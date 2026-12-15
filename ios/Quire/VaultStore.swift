// The vault the app reads: the folder the person chose in iCloud Drive, kept with a bookmark
// (spec F-IOS-VAULT-1). Desktop meetings are shown, never changed; the phone adds its own (I3).

import Foundation
import Observation
import VaultKit

@MainActor
@Observable
final class VaultStore {
    enum State: Equatable {
        case none
        case loading
        case ready
        case failed(String)
    }

    private(set) var state: State = .none
    private(set) var contents = VaultContents()
    /// Meetings recorded on this iPhone, in the app's own folder until I3 moves them to the vault
    private(set) var local = VaultContents()
    private(set) var folderName: String?
    private var root: URL?
    /// The vault folder, for writing the phone's own meetings (the writer checks it is a vault)
    var rootURL: URL? { root }
    /// A vault folder is set, even when it cannot be reached right now (Off audio waits for it)
    var isChosen: Bool { root != nil || UserDefaults.standard.data(forKey: bookmarkKey) != nil }
    private var accessing = false
    /// Each read carries the generation it started in; a stale result is dropped
    private var generation = 0
    private var retries = 0
    private var reading = false
    private var localGeneration = 0
    private var readingLocal = false
    private let bookmarkKey = "vaultBookmark"

    init() {
        // Tests and screenshots point at a generated vault; the app itself uses the bookmark
        if let path = ProcessInfo.processInfo.environment["QUIRE_VAULT_PATH"] {
            open(URL(fileURLWithPath: path), remember: false)
        } else if let data = UserDefaults.standard.data(forKey: bookmarkKey) {
            var stale = false
            if let url = try? URL(resolvingBookmarkData: data, bookmarkDataIsStale: &stale) {
                open(url, remember: stale)
            } else {
                state = .failed("The vault folder is no longer available. Choose it again in Settings.")
            }
        }
    }

    /// Opens a folder the person chose (after the disclosure) and remembers it.
    func open(_ url: URL, remember: Bool = true) {
        stopAccessing()
        accessing = url.startAccessingSecurityScopedResource()
        root = url
        retries = 0
        folderName = url.lastPathComponent
        if remember, let data = try? url.bookmarkData(options: .minimalBookmark) {
            UserDefaults.standard.set(data, forKey: bookmarkKey)
        }
        reload()
    }

    private func stopAccessing() {
        if accessing { root?.stopAccessingSecurityScopedResource() }
        accessing = false
    }

    func forget() {
        stopAccessing()
        generation += 1
        reading = false
        root = nil
        folderName = nil
        contents = VaultContents()
        state = .none
        UserDefaults.standard.removeObject(forKey: bookmarkKey)
    }

    func reload() {
        guard let root else { return }
        generation += 1
        let current = generation
        reading = true
        // A refresh keeps what is on screen; only a first read shows the spinner
        if state != .ready { state = .loading }
        Task.detached { [root] in
            let result = Result { try VaultReader(root: root).read() }
            await MainActor.run {
                guard current == self.generation else { return }
                self.reading = false
                switch result {
                case let .success(contents):
                    self.contents = contents
                    self.state = .ready
                    self.retryIfWaiting(contents.waitingForICloud > 0)
                case let .failure(error):
                    if error as? VaultReadError == .notReady, self.retries < 10 {
                        self.retryIfWaiting(true)
                    } else {
                        self.state = .failed(Self.message(error))
                    }
                }
            }
        }
    }

    /// Files iCloud is still downloading are read again, waiting longer each time, up to 10 tries.
    private func retryIfWaiting(_ waiting: Bool) {
        guard waiting, retries < 10 else {
            if !waiting { retries = 0 }
            return
        }
        retries += 1
        let delay = min(3 * (1 << (retries - 1)), 60)
        Task { try? await Task.sleep(for: .seconds(delay)); self.reload() }
    }

    private static func message(_ error: Error) -> String {
        switch error as? VaultReadError {
        case .notAVault?: return "This folder is not a Quire vault. Choose the Quire folder the desktop app writes in iCloud Drive."
        case .notReady?: return "The vault is still arriving from iCloud. Try again in a moment."
        default: return "The vault could not be read."
        }
    }

    /// Shows a meeting as it was just written, without reading everything again. A read that began
    /// before the write would bring the old copy back, so it is dropped and started again.
    func show(_ note: Note, isNew: Bool) {
        if isNew, !local.meetings.contains(where: { $0.id == note.id }) { local.meetings.append(VaultMeeting(note: note, folderID: nil, segments: [])) }
        if let i = local.meetings.firstIndex(where: { $0.id == note.id }) { local.meetings[i].note = note }
        if let i = contents.meetings.firstIndex(where: { $0.id == note.id }) { contents.meetings[i].note = note }
        if reading { reload() }
        if readingLocal { reloadLocal() }
    }

    /// Shows a recording just saved in the app's own folder, over any older copy
    func show(recorded meeting: VaultMeeting) {
        local.meetings.removeAll { $0.id == meeting.id }
        local.meetings.append(meeting)
        // The vault's older copy too: for a moment after the move only that one is known
        if let i = contents.meetings.firstIndex(where: { $0.id == meeting.id }) {
            contents.meetings[i].note = meeting.note
            contents.meetings[i].segments = meeting.segments
        }
        if readingLocal { reloadLocal() }
    }

    /// Meetings went from the app's own folder into the vault: until the vault is read again, its
    /// older copies show what the app's own folder had. Then both are read again.
    func readAfterMove() {
        contents.meetings = withNewer(contents.meetings, from: local.meetings)
        reloadLocal()
        reload()
    }

    func reloadLocal() {
        localGeneration += 1
        let current = localGeneration
        readingLocal = true
        let folder = localVaultFolder()
        Task.detached {
            let result = (try? VaultReader(root: folder).read()) ?? VaultContents()
            await MainActor.run {
                guard current == self.localGeneration else { return }
                self.readingLocal = false
                self.local = result
            }
        }
    }

    /// The folders to show and file into: the vault's, or before a vault folder is chosen, the
    /// ones made on this iPhone (the owner's request, 2026-11-30). Those move into the vault,
    /// matched by name, once it is chosen.
    var folders: [Folder] { root != nil ? contents.folders : local.folders }

    /// The folder a meeting is in: in the vault, where its file is; before a vault is chosen, the
    /// folder it was filed in on this iPhone.
    func folderID(of meeting: VaultMeeting) -> String? {
        guard root == nil else { return meeting.folderID }
        // Read through `local`, which is set again after every move, so a screen showing this
        // follows the change
        return local.meetings.contains { $0.id == meeting.id } ? PendingFolders().get(meeting.id) : nil
    }

    func meetings(in folderID: String?) -> [VaultMeeting] {
        if root == nil {
            let known = Set(local.folders.map(\.id))
            return local.meetings.filter { m in
                let filed = PendingFolders().get(m.id).flatMap { known.contains($0) ? $0 : nil }
                return filed == folderID
            }
        }
        return contents.meetings.filter { $0.folderID == folderID }
    }
}

extension VaultStore {
    /// Every meeting once, the copy on this device first (a meeting being continued is in both)
    var allMeetings: [VaultMeeting] {
        guard rootURL != nil else { return local.meetings }
        let here = Set(local.meetings.map(\.id))
        return local.meetings + contents.meetings.filter { !here.contains($0.id) }
    }

    func meeting(_ id: String) -> VaultMeeting? {
        local.meetings.first { $0.id == id } ?? contents.meetings.first { $0.id == id }
    }

    /// The folder a meeting is in, or is waiting to go into
    func home(of meeting: VaultMeeting) -> String? {
        if rootURL == nil { return folderID(of: meeting) }
        if let folder = meeting.folderID { return folder }
        return local.meetings.contains { $0.id == meeting.id } ? PendingFolders().get(meeting.id) : nil
    }

    func speakerName(_ slot: Int64?, in note: Note) -> String {
        guard let speaker = note.speakers.first(where: { $0.slot == slot }) else { return "Speaker" }
        return contents.person(speaker.person)?.name ?? speaker.name
    }
}

/// The disclosure shown before a vault folder is used (the desktop's F-SYNC-2 wording).
let vaultDisclosure = here("""
Quire reads your meetings, notes, people and folders from this folder. It also writes the meetings you record on this iPhone there. \
If the folder is in iCloud Drive, Apple's iCloud uploads the files, not this app. Without Advanced Data Protection turned on in your Apple account, \
Apple holds the keys to those files. Audio, voiceprints, API keys and settings are never written there.
""")

/// `meetings`, with the note and transcript of any that `newer` holds in a later revision
func withNewer(_ meetings: [VaultMeeting], from newer: [VaultMeeting]) -> [VaultMeeting] {
    meetings.map { old in
        guard let new = newer.first(where: { $0.id == old.id }), new.note.rev > old.note.rev else { return old }
        var meeting = old
        meeting.note = new.note
        meeting.segments = new.segments
        return meeting
    }
}
