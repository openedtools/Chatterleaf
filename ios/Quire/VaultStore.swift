// The vault the app reads: the folder the person chose in iCloud Drive, kept with a bookmark
// (spec F-IOS-VAULT-1). Desktop meetings are shown, never changed; the phone adds its own (I3).

import Foundation
import Observation
import RecordingKit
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
    /// Whether the folders shown are all there are: not while the library is still being found or read
    var knowsFolders: Bool { !isChosen || state == .ready }
    /// A vault folder is set, even when it cannot be reached right now (Off audio waits for it)
    var isChosen: Bool { root != nil || ICloud.holdsLibrary || UserDefaults.standard.data(forKey: bookmarkKey) != nil }
    private var accessing = false
    /// Each read carries the generation it started in; a stale result is dropped
    private var generation = 0
    private var retries = 0
    private var reading = false
    private var localGeneration = 0
    private var readingLocal = false
    private let bookmarkKey = "vaultBookmark"
    /// Set while the library is Chatterleaf's own folder in iCloud: tells when files arrive
    private var watch: ICloudWatch?
    private var finding: Task<Void, Never>?
    /// Files iCloud has not taken yet, and those it could not take
    private(set) var leaving = (waiting: 0, refused: 0)

    init() {
        // Tests and screenshots point at a generated vault; the app itself uses the bookmark
        if let path = ProcessInfo.processInfo.environment["QUIRE_VAULT_PATH"] {
            open(URL(fileURLWithPath: path), remember: false)
        } else if ICloud.holdsLibrary {
            findICloud()
        } else if let data = UserDefaults.standard.data(forKey: bookmarkKey) {
            var stale = false
            if let url = try? URL(resolvingBookmarkData: data, bookmarkDataIsStale: &stale) {
                open(url, remember: stale)
            } else {
                state = .failed("The Chatterleaf folder is no longer available. Choose it again in Settings.")
            }
        }
    }

    /// iCloud hands out the folder after launch, and may take a moment. Until then a recording stays
    /// in the app's own folder and moves later, as when a chosen folder cannot be reached.
    func findICloud() {
        guard ICloud.holdsLibrary, root == nil, finding == nil else { return }
        // Another Apple Account's iCloud is not the library this was turned on for
        guard ICloud.sameAccount() else {
            state = .failed(ICloud.otherAccount)
            return
        }
        state = .loading
        finding = Task {
            let folder = await ICloud.folder()
            guard !Task.isCancelled else { return }
            finding = nil
            guard ICloud.holdsLibrary, root == nil else { return }
            if let folder { openICloud(folder) } else { state = .failed(ICloud.unavailable) }
        }
    }

    /// Before recordings are moved in: the folder, when iCloud holds the library
    /// (No longer than half a minute: what is on this device goes on without it.)
    func waitForICloud() async {
        findICloud()
        for _ in 0..<120 where finding != nil && !Task.isCancelled { try? await Task.sleep(for: .milliseconds(250)) }
    }

    /// Opens Chatterleaf's own folder in iCloud and follows what other devices change in it
    func openICloud(_ folder: URL) {
        ICloud.holdsLibrary = true
        UserDefaults.standard.removeObject(forKey: bookmarkKey)
        open(folder, remember: false)
        watch?.stop()
        let watch = ICloudWatch()
        watch.follow { [weak self, weak watch] in
            if let watch { self?.leaving = watch.leaving }
            self?.reload()
        }
        self.watch = watch
    }

    /// Somebody else signed in to iCloud, or nobody is: the folder is another one now
    func iCloudAccountChanged() {
        guard ICloud.holdsLibrary else { return }
        finding?.cancel()
        finding = nil
        close()
        findICloud()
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

    private func close() {
        stopAccessing()
        watch?.stop()
        watch = nil
        generation += 1
        reading = false
        root = nil
        folderName = nil
        contents = VaultContents()
        leaving = (0, 0)
        state = .none
    }

    func forget() {
        finding?.cancel()
        finding = nil
        close()
        if ICloud.holdsLibrary { PendingFolders().forgetMoved() }
        ICloud.holdsLibrary = false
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
        case .notAVault?: return "This folder has other files in it and no Chatterleaf library. Choose the folder Chatterleaf uses on your other device, or an empty one to start with."
        case .notReady?: return "Your library is still arriving. Try again in a moment."
        default: return "Your library could not be read."
        }
    }

    /// Shows a meeting as it was just written, without reading everything again. A read that began
    /// before the write would bring the old copy back, so it is dropped and started again.
    func show(_ note: Note, isNew: Bool, segments: [Segment]? = nil) {
        if isNew, !local.meetings.contains(where: { $0.id == note.id }) { local.meetings.append(VaultMeeting(note: note, folderID: nil, segments: [])) }
        if let i = local.meetings.firstIndex(where: { $0.id == note.id }) {
            local.meetings[i].note = note
            if let segments { local.meetings[i].segments = segments }
        }
        if let i = contents.meetings.firstIndex(where: { $0.id == note.id }) {
            contents.meetings[i].note = note
            if let segments { contents.meetings[i].segments = segments }
        }
        if reading { reload() }
        if readingLocal { reloadLocal() }
    }

    /// Nothing in the folder but what the system keeps there. A file iCloud has yet to download
    /// (".name.icloud") counts as something.
    nonisolated static func isEmptyFolder(_ url: URL) -> Bool {
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: url.path) else { return false }
        return names.allSatisfy { $0 == ".DS_Store" }
    }

    /// Makes an empty folder a Chatterleaf library, so a person with no computer can sync too.
    nonisolated static func startLibrary(in url: URL) -> Bool {
        let access = url.startAccessingSecurityScopedResource()
        defer { if access { url.stopAccessingSecurityScopedResource() } }
        guard isEmptyFolder(url) else { return false }
        let now = Date()
        let marker = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: now), created: timestampString(now), createdBy: phoneDeviceID())
        var problem: NSError?
        var written = false
        NSFileCoordinator().coordinate(writingItemAt: url.appendingPathComponent("quire-format.json"), options: [], error: &problem) { target in
            // Never over a marker that has just arrived from another device
            written = (try? Data(renderMarker(marker).utf8).write(to: target, options: .withoutOverwriting)) != nil
        }
        return written && problem == nil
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
    /// older copies show what the app's own folder had, and those it does not know yet are in it
    /// already, so none leaves its folder's list for a moment. Then both are read again.
    func readAfterMove(_ movedTo: [String: String?]) {
        let known = Set(contents.meetings.map(\.id))
        let new = local.meetings.compactMap { meeting -> VaultMeeting? in
            guard let folder = movedTo[meeting.id], !known.contains(meeting.id) else { return nil }
            var meeting = meeting
            meeting.folderID = folder
            return meeting
        }
        contents.meetings = newestFirst(withNewer(contents.meetings, from: local.meetings) + new)
        reloadLocal()
        reload()
    }

    /// A meeting just deleted leaves the screen at once, before the folders are read again.
    func forget(meeting id: String) {
        local.meetings.removeAll { $0.id == id }
        contents.meetings.removeAll { $0.id == id }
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
            let filedIn = PendingFolders().all
            return local.meetings.filter { m in
                let filed = filedIn[m.id].flatMap { known.contains($0) ? $0 : nil }
                return filed == folderID
            }
        }
        let there = contents.meetings.filter { $0.folderID == folderID }
        guard let folderID else { return there }
        // Made here for this folder and not in it yet: listed at once, not after the next sync
        let filedIn = PendingFolders().all
        return newestFirst(there + onlyHere.filter { filedIn[$0.id] == folderID })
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

    /// The names of who was in a meeting, once each
    func peopleThere(_ note: Note) -> [String] {
        var seen: Set<String> = []
        return note.speakers.filter { $0.person != nil }.map { speakerName($0.slot, in: note) }.filter { seen.insert($0).inserted }
    }

    /// The folder a meeting is in, or is waiting to go into
    func home(of meeting: VaultMeeting) -> String? {
        if rootURL == nil { return folderID(of: meeting) }
        if let folder = meeting.folderID { return folder }
        return local.meetings.contains { $0.id == meeting.id } ? PendingFolders().get(meeting.id) : nil
    }

    /// Where a meeting was recorded ("Mac"), or nil when that was this device
    func recordedOn(_ note: Note) -> String? {
        note.updatedBy == phoneDeviceID() ? nil : contents.devices[note.updatedBy] ?? "another device"
    }

    /// Meetings not in the chosen folder yet: only this device has them
    var onlyHere: [VaultMeeting] {
        let inVault = Set(contents.meetings.map(\.id))
        return local.meetings.filter { !inVault.contains($0.id) }
    }

    /// Where the chosen folder is, the way the Files app shows it
    var place: String? { rootURL.map { placeName($0.path, device: deviceName) } }

    /// Opens the chosen folder in the Files app
    var filesURL: URL? {
        guard let rootURL else { return nil }
        var parts = URLComponents()
        parts.scheme = "shareddocuments"
        parts.host = ""
        parts.path = rootURL.standardizedFileURL.path
        return parts.url
    }

    func speakerName(_ slot: Int64?, in note: Note) -> String {
        guard let speaker = note.speakers.first(where: { $0.slot == slot }) else { return "Speaker" }
        return (contents.person(speaker.person) ?? local.person(speaker.person))?.name ?? speaker.name
    }

    /// People in the synced folder, and those added here that are not in it yet
    var people: [Person] {
        let there = Set(contents.people.map(\.id))
        return contents.people + local.people.filter { !there.contains($0.id) }
    }

    func web(folder: String? = nil, since: Date? = nil) -> PeopleWeb {
        // `home(of:)` for all of them, reading what is waiting once
        let waiting = PendingFolders().all, here = Set(local.meetings.map(\.id))
        let meetings = allMeetings.map { m in (note: m.note, folder: (rootURL == nil ? nil : m.folderID) ?? (here.contains(m.id) ? waiting[m.id] : nil)) }
        return PeopleWeb(people: people, meetings: meetings, folder: folder, since: since)
    }

    var web: PeopleWeb { web() }

    func meetings(with id: String) -> [VaultMeeting] {
        let same = samePeople(people), id = same[id] ?? id
        return newestFirst(allMeetings.filter { $0.note.speakers.contains { $0.person.flatMap { same[$0] } == id } })
    }
}

/// "iCloud Drive › Chatterleaf", "On My iPhone › Notes › Chatterleaf": a folder's path in plain words
func placeName(_ path: String, device: String) -> String {
    func joined(_ first: String, _ rest: Substring) -> String { ([first] + rest.split(separator: "/").map(String.init)).joined(separator: " › ") }
    if let r = path.range(of: "/Mobile Documents/com~apple~CloudDocs") { return joined("iCloud Drive", path[r.upperBound...]) }
    if let r = path.range(of: "/Mobile Documents/") {
        // Another app's own iCloud folder: "iCloud~md~obsidian/Documents/Notes"
        let parts = path[r.upperBound...].split(separator: "/")
        // Chatterleaf's own folder, which the Files app shows by the app's name
        if let r = path.range(of: "/Mobile Documents/iCloud~com~openedtools~notes/Documents") { return joined("iCloud Drive › Chatterleaf", path[r.upperBound...]) }
        let app = parts.first?.split(separator: "~").last.map { $0.prefix(1).uppercased() + $0.dropFirst() } ?? ""
        return (["iCloud Drive", app] + parts.dropFirst().drop { $0 == "Documents" }.map(String.init)).filter { !$0.isEmpty }.joined(separator: " › ")
    }
    if let r = path.range(of: "/File Provider Storage") { return joined("On My \(device)", path[r.upperBound...]) }
    if let r = path.range(of: "/Documents/") { return joined("On My \(device)", path[r.upperBound...]) }
    return (path as NSString).lastPathComponent
}

/// "Recorded on your Mac. Edit it there."
func editThere(_ device: String) -> String {
    (device == "another device" ? "Recorded on another device" : "Recorded on your \(device)") + ". Edit it there."
}

/// What the switch does, said before it is on (F-IOS-VAULT-6)
let iCloudDisclosure = here("""
Your meetings, notes, people and folders go into a Chatterleaf folder in your iCloud Drive, and your API keys into iCloud Keychain, for your devices \
where you turn this on. Apple can't read the keys. Apple holds the keys to files in iCloud Drive, so it could read the meetings, unless Advanced Data Protection is on for your Apple Account. \
Audio and voiceprints never leave this iPhone this way.
""")

/// The disclosure shown before a vault folder is used (the desktop's F-SYNC-2 wording).
let vaultDisclosure = here("""
Chatterleaf reads your meetings, notes, people and folders from this folder. It also writes the meetings you record on this iPhone there. \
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
