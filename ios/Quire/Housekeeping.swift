// What runs at launch, on return to the foreground, after a recording and in a background task
// (plan I3, PI13 to PI17): a recording cut short gets its deadline, finished recordings move into
// the vault, and the retention sweep deletes audio that is due. Recordings and imports in progress
// are never touched, and runs and edits happen one at a time.

import AVFoundation
import BackgroundTasks
import Foundation
import Observation
import RecordingKit
import Synchronization
import VaultKit

private let retentionKey = "audioRetention"
private let latestClockKey = "retentionLatestClock"
private let pendingFoldersKey = "pendingVaultFolders"

/// The retention for new recordings (Settings), the desktop's default until changed.
func currentRetention() -> Retention {
    UserDefaults.standard.string(forKey: retentionKey).flatMap(Retention.init) ?? .standard
}

/// What happens to a new recording's audio, in one sentence.
func retentionSentence(_ retention: Retention) -> String {
    switch retention {
    case .off: "Its audio is deleted as soon as the transcript is safely in your Chatterleaf folder."
    case .keep: here("Its audio is kept on this iPhone until you delete it.")
    default: here("Its audio stays on this iPhone and is deleted \(retention.label) after the recording ends.")
    }
}

/// IDs of recordings and imports still being written; housekeeping leaves them alone.
enum InProgress {
    private static let ids = Mutex<Set<String>>([])
    static func add(_ id: String) { ids.withLock { _ = $0.insert(id) } }
    static func remove(_ id: String) { ids.withLock { _ = $0.remove(id) } }
    static func contains(_ id: String) -> Bool { ids.withLock { $0.contains(id) } }
    static var any: Bool { ids.withLock { !$0.isEmpty } }
}

/// Recordings begun and not yet finished, kept across launches. After the app is ended in the
/// middle of one, the next launch finds its ID here and takes the meeting's length from the saved
/// audio (Phase W, W8). Cleared when the recording ends in the app's own way.
enum CutShort {
    static let key = "recordingsNotFinished"
    static var ids: Set<String> { Set(UserDefaults.standard.stringArray(forKey: key) ?? []) }
    static func add(_ id: String) { UserDefaults.standard.set(Array(ids.union([id])), forKey: key) }
    static func remove(_ id: String) { UserDefaults.standard.set(Array(ids.subtracting([id])), forKey: key) }
}

/// The vault folder chosen for a recording, kept until it has moved in (PI14).
struct PendingFolders: @unchecked Sendable {
    var defaults = UserDefaults.standard

    func set(_ id: String, _ folderID: String?) {
        var all = defaults.dictionary(forKey: pendingFoldersKey) as? [String: String] ?? [:]
        all[id] = folderID
        defaults.set(all, forKey: pendingFoldersKey)
    }

    /// The folder a meeting goes into: a phone folder that has joined the vault already stands for
    /// the vault's folder, so a recording filed while the hand-over ran still lands in it.
    func get(_ id: String) -> String? {
        let raw = (defaults.dictionary(forKey: pendingFoldersKey) as? [String: String])?[id]
        return raw.map { adopted[$0] ?? $0 }
    }

    /// Every meeting waiting to be filed, as `get` gives it
    var all: [String: String] {
        let joined = adopted
        return (defaults.dictionary(forKey: pendingFoldersKey) as? [String: String] ?? [:]).mapValues { joined[$0] ?? $0 }
    }

    /// Phone folders that joined the vault: phone folder ID to the vault's.
    var adopted: [String: String] { defaults.dictionary(forKey: adoptedFoldersKey) as? [String: String] ?? [:] }

    /// Records a hand-over and points every waiting meeting, and the folder used last, at the
    /// vault's folder.
    func adopt(_ map: [String: String]) {
        guard !map.isEmpty else { return }
        defaults.set(adopted.merging(map) { _, new in new }, forKey: adoptedFoldersKey)
        var all = defaults.dictionary(forKey: pendingFoldersKey) as? [String: String] ?? [:]
        for (id, folder) in all { if let to = map[folder] { all[id] = to } }
        defaults.set(all, forKey: pendingFoldersKey)
        if let last = defaults.string(forKey: lastFolderKey), let to = map[last] { defaults.set(to, forKey: lastFolderKey) }
    }

    /// Every folder a meeting is waiting for, including recordings and imports still running.
    var waitingFolders: Set<String> {
        Set((defaults.dictionary(forKey: pendingFoldersKey) as? [String: String] ?? [:]).values.map { adopted[$0] ?? $0 })
    }
}

private let adoptedFoldersKey = "adoptedPhoneFolders"
private let movedFoldersKey = "foldersMovedToICloud"
private let basesRootKey = "vaultBasesLibrary"

extension PendingFolders {
    /// Folders of the folder in use before that are others in iCloud. They stand for those only
    /// while iCloud holds the library.
    func adoptMoved(_ map: [String: String]) {
        adopt(map)
        defaults.set((defaults.dictionary(forKey: movedFoldersKey) as? [String: String] ?? [:]).merging(map) { _, new in new }, forKey: movedFoldersKey)
    }

    func forgetMoved() {
        guard let moved = defaults.dictionary(forKey: movedFoldersKey) else { return }
        defaults.set(adopted.filter { moved[$0.key] == nil }, forKey: adoptedFoldersKey)
        defaults.removeObject(forKey: movedFoldersKey)
    }
}

/// What the phone last wrote for each of its notes in the vault (never in the vault itself).
func baseStoreURL() -> URL {
    FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("vault-bases.json")
}

struct HousekeepingResult: Sendable {
    var report = SweepReport()
    /// The meetings that went into the vault, and the folder each is in there, if any
    var movedTo: [String: String?] = [:]
    var moved: Int { movedTo.count }
    var problem: String?
    var phoneIDs: Set<String> = []
}

/// When a meeting's folder was set from another device, this newer move is recorded there too
private func setFiledFolder(_ id: String, _ folderID: String?, in writer: VaultWriter) {
    guard let filed = writer.filing(of: id) else { return }
    try? writer.file(id, title: filed.title, folder: folderID, deviceID: phoneDeviceID(), now: Date())
}

private func moveProblem(_ error: Error) -> String? {
    switch error as? VaultWriteError {
    case .changedDuringMove?: nil
    case .newerFormat?: here("The library was made by a newer version of Chatterleaf, so recordings stay on this iPhone. Update the app to move them.")
    case .notAVault?: here("The Chatterleaf folder cannot be reached right now, so recordings stay on this iPhone and move later.")
    case .nameTaken?: here("A recording could not move to the Chatterleaf folder because a different file there has its name. It stays on this iPhone.")
    default: here("A recording could not move to the Chatterleaf folder yet. It stays on this iPhone and is tried again.")
    }
}

/// How long the saved audio of a recording is, or nil when there is none to read
func savedAudioSeconds(of id: String, in folder: URL) -> Double? {
    let url = folder.appendingPathComponent("\(id).\(RecordingAudio.fileExtension)")
    let seconds = audioLength(url)
    return seconds > 0 ? seconds : nil
}

/// The file work, away from the main thread. `vaultChosen` is true whenever a vault folder is
/// set, even if `vaultRoot` cannot be reached right now, so Off audio waits for it.
func housekeep(
    local: URL, vaultRoot: URL?, vaultChosen: Bool, now: Date, latestSeen: Date?, confirmed: Set<String>, deviceID: String,
    basesFile: URL = baseStoreURL(), folders: PendingFolders = PendingFolders(), cutShort: Set<String> = []
) -> HousekeepingResult {
    var result = HousekeepingResult()
    func localNotes() -> [Note] {
        ((try? VaultReader(root: local).read().meetings) ?? []).map(\.note).filter { !InProgress.contains($0.id) }
    }

    // A recording the app was ended in the middle of gets its deadline now (F-RET-2), but never
    // from a clock that went back
    if !clockWentBack(now: now, latestSeen: latestSeen) {
        for var note in localNotes() where !isFinalized(note) || cutShort.contains(note.id) {
            // The app was ended in the middle of this recording: its length is what was saved
            if let seconds = savedAudioSeconds(of: note.id, in: local) {
                extendToAudio(&note, audioSeconds: seconds, now: now, deviceID: deviceID)
            }
            finalizeRecovered(&note, now: now, deviceID: deviceID)
            try? Data(renderNote(note).utf8).write(to: local.appendingPathComponent("\(note.id).md"), options: .atomic)
        }
    }

    var bases = BaseStore(file: basesFile)
    var vaultNotes: [Note] = []
    if let vaultRoot {
        let writer = VaultWriter(root: vaultRoot)
        // Another library than the last time: what this device wrote in it is looked up again
        let library = folders.defaults.string(forKey: basesRootKey)
        if library != vaultRoot.path {
            if library != nil { try? bases.follow(to: writer, deviceID: deviceID) }
            folders.defaults.set(vaultRoot.path, forKey: basesRootKey)
        }
        ReplacedTranscripts(beside: basesFile).sweep(writer, now: now)
        try? writer.announce(deviceID: deviceID, name: deviceName)
        // A deletion the app was ended in the middle of is finished before anything moves, or the
        // copy still here would go back into the folder
        for id in writer.deletedHere(deviceID: deviceID) where !InProgress.contains(id) {
            writer.finishDeletion(id, deviceID: deviceID)
            _ = removeLocalFiles(of: id, in: local)
            if bases.records[id] != nil { try? bases.remove(id) }
        }
        // Folders made on this iPhone before the vault was chosen join it, matched by name, and
        // their meetings go into them
        let phoneFolders = (try? VaultReader(root: local).read().folders) ?? []
        var adopted: [String: String] = [:]
        // Not while iCloud is still bringing folders down: a folder of the same name may be one
        // of them, and making another would duplicate it
        if !phoneFolders.isEmpty, let existing = try? VaultReader(root: vaultRoot).read(), existing.waitingForICloud == 0 {
            adopted = (try? writer.adoptFolders(phoneFolders, existing: existing.folders, deviceID: deviceID, now: now)) ?? [:]
            folders.adopt(adopted)
        }
        let phoneFolderIDs = Set(phoneFolders.map(\.id))
        // People added before the folder was chosen go first, so no meeting points to nobody
        let phonePeople = (try? VaultReader(root: local).read().people) ?? []
        for id in (try? writer.adoptPeople(phonePeople)) ?? [] { VaultWriter(root: local).removePersonFile(id) }
        for note in localNotes() {
            let url = local.appendingPathComponent("\(note.id).md")
            var folderID = folders.get(note.id)
            if let id = folderID, phoneFolderIDs.contains(id) {
                // (Only a folder that has not joined yet still has its phone ID here)
                // Its folder is not in the vault yet: the meeting waits rather than lose its folder
                guard let inVault = adopted[id] else {
                    result.problem = result.problem ?? here("A recording could not move to the Chatterleaf folder yet. It stays on this iPhone and is tried again.")
                    continue
                }
                folderID = inVault
            }
            let before = bases.records[note.id]
            do {
                do {
                    _ = try writer.moveIn(note: url, folderID: folderID) { try bases.set($0) }
                } catch VaultWriteError.noSuchFolder {
                    // The folder was removed on the desktop: unfiled instead
                    folderID = nil
                    _ = try writer.moveIn(note: url, folderID: nil) { try bases.set($0) }
                }
                if let before, let now = bases.records[note.id] { writer.removeOldCopy(before, now: now) }
                folders.set(note.id, nil)
                result.movedTo.updateValue(folderID, forKey: note.id)
            } catch {
                result.problem = result.problem ?? moveProblem(error)
            }
        }
        // A meeting being continued is left alone: its vault copy still has the old deadline
        let inVault = try? VaultReader(root: vaultRoot).read()
        vaultNotes = (inVault?.meetings ?? []).map(\.note).filter { !InProgress.contains($0.id) }
        // The phone's own meetings renamed or moved from another device: its files follow (section 9a)
        for meeting in inVault?.meetings ?? [] where inVault?.filing[meeting.id] != nil && meeting.note.updatedBy == deviceID && !InProgress.contains(meeting.id) {
            guard let base = bases.records[meeting.id] ?? writer.recoverBase(meeting.id, deviceID: deviceID) else { continue }
            do {
                let titled = try writer.update(base, record: { try bases.set($0) }) { setTitle(&$0, title: meeting.note.title, onlyIfDefault: false, now: now, deviceID: deviceID) }
                try bases.set(titled)
                // Its folder is still on its way: the files stay until it is known
                guard !meeting.folderUnknown else { continue }
                try bases.set(try writer.moveNote(titled, toFolder: meeting.folderID))
            } catch {
                continue // The title and folder shown are right; the files follow at the next run
            }
        }
        // A phone folder no meeting waits for any more goes (recordings still running included);
        // it lives on in the vault
        let waitingFor = folders.waitingFolders
        for folder in phoneFolders where adopted[folder.id] != nil && !waitingFor.contains(folder.id) {
            try? VaultWriter(root: local).removeEmptyFolder(folder.id)
        }
    }

    let remaining = localNotes()
    result.report = AudioSweeper(localFolder: local, vaultRoot: vaultRoot, vaultChosen: vaultChosen).sweep(
        localNotes: remaining, vaultNotes: vaultNotes, writtenToVault: Set(bases.records.keys), now: now, latestSeen: latestSeen, confirmed: confirmed)
    result.phoneIDs = Set(bases.records.keys).union(remaining.map(\.id)).union(vaultNotes.filter { $0.updatedBy == deviceID }.map(\.id))
    return result
}

/// The file work of deleting a meeting this device recorded. The synced folder goes first: if it
/// cannot be reached nothing is deleted, or the meeting would come back from there.
/// Returns what went wrong, or nil.
func removeMeeting(_ id: String, local: URL, vaultRoot: URL?, vaultChosen: Bool, deviceID: String, basesFile: URL, now: Date) -> String? {
    guard isULID(id) else { return "The meeting could not be deleted." }
    var bases = BaseStore(file: basesFile)
    if let vaultRoot {
        do {
            try VaultWriter(root: vaultRoot).deleteNote(id, deviceID: deviceID, now: now)
        } catch VaultWriteError.missing where bases.records[id] == nil {
            // Never in the folder: only this device has it
        } catch VaultWriteError.missing {
            return "This meeting's file in your Chatterleaf folder could not be found, so nothing was deleted. Try again in a moment."
        } catch VaultWriteError.changedElsewhere {
            return "This meeting was changed on another device, so it was not deleted here."
        } catch {
            return "The Chatterleaf folder cannot be reached right now, so nothing was deleted. Try again in a moment."
        }
    } else if vaultChosen {
        return "The Chatterleaf folder cannot be reached right now, so nothing was deleted. Try again in a moment."
    }
    let done = removeLocalFiles(of: id, in: local)
    try? bases.remove(id)
    return done ? nil : here("Some files of this meeting could not be deleted from this iPhone. Try again.")
}

/// A meeting's note, transcript and every audio file in the app's own folder, all named by its ID.
/// The note goes last, so a deletion cut short leaves a meeting that can be deleted again and not
/// audio nobody knows of. Returns whether everything went.
private func removeLocalFiles(of id: String, in local: URL) -> Bool {
    let fm = FileManager.default
    let names = ((try? fm.contentsOfDirectory(atPath: local.path)) ?? []).filter { $0.hasPrefix(id) }
    for name in names.sorted(by: { !$0.hasSuffix(".md") && $1.hasSuffix(".md") }) {
        let url = local.appendingPathComponent(name)
        try? fm.removeItem(at: url)
        if fm.fileExists(atPath: url.path) { return false }
    }
    return true
}

@MainActor
@Observable
final class Housekeeper {
    static let taskID = "com.openedtools.notes.sweep"

    /// Recordings the guard held back; a yes deletes exactly these
    private(set) var heldBack: [String] = []
    var notice: String?
    /// Why the last recording ended by itself, or what it could not save. Kept apart from `notice`,
    /// which every run writes again, so it stays until the person has read it
    var recordingNote: String?
    var shownNotice: String? { recordingNote ?? notice }
    /// What was just copied for an AI chat, said for a few seconds
    var copied: String?
    /// Meetings this iPhone recorded: local, in the vault with a base, or last written by this iPhone
    private(set) var phoneIDs: Set<String>
    /// Meetings deleted since the app opened: a save or summary still on its way to one is dropped,
    /// or it would write the meeting back
    private var deleted: Set<String> = []
    /// Runs and edits happen one after another, never at the same time
    private var tail: Task<Void, Never>?

    init() {
        phoneIDs = Set(BaseStore(file: baseStoreURL()).records.keys)
    }

    func isPhoneMeeting(_ note: Note) -> Bool {
        phoneIDs.contains(note.id) || note.updatedBy == phoneDeviceID()
    }

    private func serially(_ work: @escaping @MainActor () async -> Void) async {
        let previous = tail
        let task = Task { @MainActor in
            await previous?.value
            await work()
        }
        tail = task
        await task.value
    }

    /// Copies the library in `old`, if there is one, into `new`, and then calls `use`, both between
    /// runs: whatever waits behind them already finds the new library. `evenWithout`: go on although
    /// some files could not be read. Returns how many those were, and what went wrong, or nil.
    func moveLibrary(from old: URL?, to new: URL, evenWithout: Bool, use: @escaping @MainActor () -> String?) async -> (unreadable: Int, problem: String?) {
        var (unreadable, problem): (Int, String?) = (0, nil)
        await serially {
            var folders: [String: String] = [:]
            if let old {
                let copied = await Self.copyLibrary(from: old, to: new)
                (unreadable, folders, problem) = (copied.0.unreadable, copied.0.folders, copied.1)
                guard problem == nil, unreadable == 0 || evenWithout else { return }
            }
            problem = use()
            if problem == nil { PendingFolders().adoptMoved(folders) }
        }
        return (unreadable, problem)
    }

    private nonisolated static func copyLibrary(from old: URL, to new: URL) async -> (LibraryCopy, String?) {
        await Task.detached { () -> (LibraryCopy, String?) in
            do {
                return (try VaultWriter(root: new).copyLibrary(from: old), nil)
            } catch LibraryCopyError.stillArriving {
                return (LibraryCopy(), "Some meetings are still arriving from iCloud. Try again in a moment.")
            } catch VaultWriteError.newerFormat {
                return (LibraryCopy(), "The library was made by a newer version of Chatterleaf. Update the app first.")
            } catch {
                return (LibraryCopy(), "Your meetings could not all be copied to iCloud, so your folder is still in use. Nothing was lost. Try again.")
            }
        }.value
    }

    /// When the app opens or iOS gives it time: what is on this device never waits for iCloud, and
    /// recordings move once its folder is found
    func runWithICloud(vault: VaultStore) async {
        await run(vault: vault)
        guard ICloud.holdsLibrary, vault.rootURL == nil else { return }
        await vault.waitForICloud()
        if vault.rootURL != nil, !Task.isCancelled { await run(vault: vault) }
    }

    func run(vault: VaultStore, confirmed: Set<String> = []) async {
        await serially { await self.runNow(vault: vault, confirmed: confirmed) }
    }

    private func runNow(vault: VaultStore, confirmed: Set<String>) async {
        let defaults = UserDefaults.standard
        let stored = defaults.double(forKey: latestClockKey)
        let latest = stored > 0 ? Date(timeIntervalSince1970: stored) : nil
        let now = Date()
        let local = localVaultFolder()
        let root = vault.rootURL
        let chosen = vault.isChosen
        let device = phoneDeviceID()
        let unfinished = CutShort.ids.filter { !InProgress.contains($0) }
        let result = await Task.detached {
            housekeep(local: local, vaultRoot: root, vaultChosen: chosen, now: now, latestSeen: latest, confirmed: confirmed, deviceID: device, cutShort: unfinished)
        }.value
        // Looked at once; the next launch has nothing left to look at
        for id in unfinished where !InProgress.contains(id) { CutShort.remove(id) }
        defaults.set(max(stored, now.timeIntervalSince1970), forKey: latestClockKey)
        heldBack = result.report.heldBack
        phoneIDs = result.phoneIDs
        if result.report.clockWentBack {
            notice = here("Audio deletion is paused: this iPhone's clock reads earlier than the last time Chatterleaf ran. Check the date and time.")
        } else {
            notice = result.problem
        }
        if result.moved > 0 || !result.report.deleted.isEmpty { vault.readAfterMove(result.movedTo) } else { vault.reloadLocal() }
    }

    /// "Keep this one" or "Delete audio now" on one of the phone's meetings, wherever it is now.
    func change(_ id: String, vault: VaultStore, _ edit: @escaping @Sendable (inout Note) -> Void) async {
        await serially {
            guard !self.deleted.contains(id) else { return }
            let (local, root, device) = (localVaultFolder(), vault.rootURL, phoneDeviceID())
            let problem = await Task.detached { applyEdit(id, draft: nil, local: local, vaultRoot: root, deviceID: device, edit).problem }.value
            await self.runNow(vault: vault, confirmed: [])
            if let problem { self.notice = problem }
            vault.reload()
        }
    }

    /// An edit while typing (spec-ipad.md F-PAD-7): only the meeting's file is written and shown
    /// again, without the checks of a whole run. `draft` is a new meeting not written yet, and
    /// `folderID` the folder it goes into. Returns the meeting after the edit, or nil (the notice says why).
    func edit(_ id: String, draft: Note? = nil, folderID: String? = nil, vault: VaultStore, _ edit: @escaping @Sendable (inout Note) -> Void) async -> Note? {
        var after: Note?
        await serially {
            guard !self.deleted.contains(id) else { return }
            let (local, root, device) = (localVaultFolder(), vault.rootURL, phoneDeviceID())
            let file = local.appendingPathComponent("\(id).md")
            let result = await Task.detached { () -> (note: Note?, problem: String?, new: Bool) in
                let there = FileManager.default.fileExists(atPath: file.path)
                let (note, problem) = applyEdit(id, draft: draft, local: local, vaultRoot: root, deviceID: device, edit)
                return (note, problem, !there && FileManager.default.fileExists(atPath: file.path))
            }.value
            if result.new, let folderID { PendingFolders().set(id, folderID) }
            if let problem = result.problem { self.notice = problem }
            if let note = result.note {
                after = note
                if result.new { self.phoneIDs.insert(id) }
                vault.show(note, isNew: result.new)
            }
        }
        return after
    }

    /// Corrects lines of this device's transcript, by line ID. Returns what went wrong, or nil.
    func correct(_ id: String, lines: [String: String], vault: VaultStore) async -> String? {
        await changeTranscript(id, vault: vault) { applyCorrection(id, lines: lines, local: $0, vaultRoot: $1, deviceID: $2) }.problem
    }

    /// Writes who said each line of this device's transcript
    func setSpeakers(_ id: String, said: [String: Int64], vault: VaultStore) async -> (segments: [Segment]?, problem: String?) {
        await changeTranscript(id, vault: vault) { applySpeakers(id, said: said, local: $0, vaultRoot: $1, deviceID: $2) }
    }

    private func changeTranscript(
        _ id: String, vault: VaultStore, _ write: @escaping @Sendable (URL, URL?, String) -> (note: Note?, segments: [Segment]?, problem: String?)
    ) async -> (segments: [Segment]?, problem: String?) {
        var problem: String?
        var segments: [Segment]?
        await serially {
            guard !self.deleted.contains(id) else {
                problem = "This meeting was deleted."
                return
            }
            guard !InProgress.contains(id) else {
                problem = "This meeting is being recorded. Stop the recording first."
                return
            }
            let (local, root, device) = (localVaultFolder(), vault.rootURL, phoneDeviceID())
            let result = await Task.detached { write(local, root, device) }.value
            (problem, segments) = (result.problem, result.segments)
            if let note = result.note { vault.show(note, isNew: false, segments: result.segments) }
        }
        return (segments, problem)
    }

    /// Says who a speaker is, or (no `slot`) who else was there (plan PY5). A name not known yet is
    /// added to People first. `unwritten` is a new meeting that has no file yet. `heardIn` is the
    /// transcript the voice was chosen in: speakers detected since may have other numbers.
    func name(_ meeting: VaultMeeting, slot: Int64?, heardIn: String? = nil, as typed: String, unwritten: VaultMeeting? = nil, vault: VaultStore) async {
        guard let name = personName(typed), hasItsVoices(meeting) else { return }
        var person = vault.web.people.first { $0.person.name.lowercased() == name.lowercased() }?.person
        if person == nil {
            let device = phoneDeviceID()
            person = await peopleWork(vault: vault) { try $0.createPerson(named: name, deviceID: device, now: Date()) }
        }
        guard let person else { return }
        if slot != nil, let heardIn, vault.meeting(meeting.id)?.note.transcript?.sha256 != heardIn {
            notice = "The speakers changed while you were choosing. Choose the voice again."
            return
        }
        let (known, segments, same) = ((id: person.id, name: person.name), meeting.segments ?? [], samePeople(vault.people))
        await nameEdit(meeting, unwritten: vault.meeting(meeting.id) == nil ? unwritten : nil, vault: vault) {
            guard slot == nil || heardIn == nil || $0.transcript?.sha256 == heardIn else { return }
            namePerson(&$0, slot: slot, person: known, segments: segments, same: same, now: Date(), deviceID: phoneDeviceID())
        }
    }

    func unname(_ meeting: VaultMeeting, slot: Int64, vault: VaultStore) async {
        guard hasItsVoices(meeting) else { return }
        let segments = meeting.segments ?? []
        await nameEdit(meeting, vault: vault) { unnamePerson(&$0, slot: slot, segments: segments, now: Date(), deviceID: phoneDeviceID()) }
    }

    /// Without the transcript nobody can tell a voice from someone added by hand, and taking a voice
    /// out would lose its name for good
    private func hasItsVoices(_ meeting: VaultMeeting) -> Bool {
        guard awaitsTranscript(meeting) else { return true }
        notice = "This meeting's transcript is still arriving. Try again in a moment."
        return false
    }

    private func nameEdit(_ meeting: VaultMeeting, unwritten: VaultMeeting? = nil, vault: VaultStore, _ change: @escaping @Sendable (inout Note) -> Void) async {
        guard !InProgress.contains(meeting.id) else {
            notice = "This meeting is being recorded. Stop the recording first."
            return
        }
        _ = await edit(meeting.id, draft: unwritten?.note, folderID: unwritten?.folderID, vault: vault, change)
    }

    func renamePerson(_ id: String, to name: String, vault: VaultStore) async {
        let device = phoneDeviceID()
        _ = await peopleWork(vault: vault) { try $0.renamePerson(id, to: name, deviceID: device, now: Date()) }
    }

    private func peopleWork<T: Sendable>(vault: VaultStore, _ work: @escaping @Sendable (VaultWriter) throws -> T) async -> T? {
        var made: T?
        await serially {
            let root = vault.rootURL ?? localVaultFolder()
            let result: Result<T, Error> = await Task.detached { Result { try work(VaultWriter(root: root)) } }.value
            switch result {
            case let .success(value): made = value
            case let .failure(error):
                switch error as? VaultWriteError {
                case .changedElsewhere?: self.notice = "This person was added on another device. Rename them there."
                case .newerFormat?: self.notice = "This library was made by a newer version of Chatterleaf. Update the app to edit it."
                default: self.notice = "The name could not be saved. Try again in a moment."
                }
            }
            vault.reload()
            vault.reloadLocal()
        }
        return made
    }

    /// Reads a meeting to continue it, after every save still under way, and keeps housekeeping
    /// from moving it until the recording ends (or `InProgress.remove`)
    func open(toContinue id: String, vault: VaultStore) async -> VaultMeeting? {
        var meeting: VaultMeeting?
        await serially {
            guard !self.deleted.contains(id) else { return }
            InProgress.add(id)
            meeting = await loadMeeting(id, vaultRoot: vault.rootURL)
        }
        return meeting
    }

    /// Folders on the phone (plan PN2): made and renamed in the vault's folder format.
    /// Returns what `work` made, or nil when it failed (the notice says why).
    @discardableResult
    func folderWork<T: Sendable>(vault: VaultStore, _ work: @escaping @Sendable (VaultWriter) throws -> T) async -> T? {
        var made: T?
        await serially {
            // Before a vault folder is chosen, folders are made on this iPhone and move in later
            let root = vault.rootURL ?? localVaultFolder()
            let result: Result<T, Error> = await Task.detached { Result { try work(VaultWriter(root: root)) } }.value
            switch result {
            case let .success(value): made = value
            case let .failure(error):
                switch error as? VaultWriteError {
                case .emptyName?: self.notice = "A folder needs a name."
                default: self.notice = "The folder could not be saved. Try again in a moment."
                }
            }
            vault.reload()
            vault.reloadLocal()
        }
        return made
    }

    /// A new name, from any device: in the note for this device's own meetings, beside it for others
    func rename(_ meeting: VaultMeeting, to name: String, vault: VaultStore) async {
        if isPhoneMeeting(meeting.note) {
            await change(meeting.id, vault: vault) { setTitle(&$0, title: name, onlyIfDefault: false, now: Date(), deviceID: phoneDeviceID()) }
        } else {
            await serially { await self.file(meeting, vault: vault) { (name, $0 == nil ? meeting.folderID : $0?.folder) } }
        }
    }

    /// Writes the title and folder of another device's meeting beside its note (section 9a)
    private func file(_ meeting: VaultMeeting, vault: VaultStore, moving: Bool = false, _ choose: @escaping @Sendable (Filing?) -> (String, String?)) async {
        guard let root = vault.rootURL else { return }
        // A rename also says which folder: not before that is known, or it would take it out
        guard moving || !meeting.folderUnknown else {
            notice = "This meeting's folder is still arriving. Try again in a moment."
            return
        }
        let (id, device) = (meeting.id, phoneDeviceID())
        let failed = await Task.detached { () -> Bool in
            let writer = VaultWriter(root: root)
            let (title, folder) = choose(writer.filing(of: id))
            return (try? writer.file(id, title: title, folder: folder, deviceID: device, now: Date())) == nil
        }.value
        if failed { notice = "The change could not be saved. Try again in a moment." }
        vault.reload()
    }

    /// Deletes a folder on every device; the meetings in it stay, in no folder.
    func deleteFolder(_ id: String, vault: VaultStore) async {
        let (device, inVault) = (phoneDeviceID(), vault.rootURL != nil)
        let own = inVault ? vault.contents.meetings.filter { $0.folderID == id && $0.note.updatedBy == device }.map(\.id) : []
        await folderWork(vault: vault) { writer in
            if inVault {
                var bases = BaseStore(file: baseStoreURL())
                for note in own {
                    guard let base = bases.records[note] ?? writer.recoverBase(note, deviceID: device) else { continue }
                    try bases.set(try writer.moveNote(base, toFolder: nil))
                }
            }
            try writer.deleteFolder(id, deviceID: device, now: Date())
        }
    }

    /// Moves a meeting into a folder (nil: no folder), whichever device recorded it. One still on
    /// the phone moves there when it goes into the vault.
    func move(_ id: String, toFolder folderID: String?, vault: VaultStore) async {
        await serially {
            let local = localVaultFolder().appendingPathComponent("\(id).md")
            if FileManager.default.fileExists(atPath: local.path) {
                PendingFolders().set(id, folderID)
                if let root = vault.rootURL { setFiledFolder(id, folderID, in: VaultWriter(root: root)) }
                vault.reloadLocal()
                return
            }
            guard let root = vault.rootURL else { return }
            let device = phoneDeviceID()
            if let meeting = vault.meeting(id), !self.isPhoneMeeting(meeting.note) {
                await self.file(meeting, vault: vault, moving: true) { ($0?.title ?? meeting.note.title, folderID) }
                return
            }
            let problem: String? = await Task.detached {
                var bases = BaseStore(file: baseStoreURL())
                let writer = VaultWriter(root: root)
                guard let base = bases.records[id] ?? writer.recoverBase(id, deviceID: device) else { return "The meeting could not be moved. Try again in a moment." }
                do {
                    do {
                        try bases.set(try writer.moveNote(base, toFolder: folderID))
                    } catch VaultWriteError.missing {
                        // The file moved since (a folder renamed elsewhere): find it again
                        guard let found = writer.recoverBase(id, deviceID: device) else { throw VaultWriteError.missing }
                        try bases.set(try writer.moveNote(found, toFolder: folderID))
                    }
                    setFiledFolder(id, folderID, in: writer)
                    return nil
                } catch VaultWriteError.changedElsewhere {
                    return "This meeting was changed on another device, so it was not moved here."
                } catch {
                    return "The meeting could not be moved. Try again in a moment."
                }
            }.value
            if let problem { self.notice = problem }
            vault.reload()
        }
    }

    /// Deletes one of this device's own meetings everywhere: its recording, transcript, notes and
    /// summary. Returns whether it went (the notice says why not).
    @discardableResult
    func deleteMeeting(_ id: String, vault: VaultStore) async -> Bool {
        var gone = false
        await serially {
            guard !InProgress.contains(id) else {
                self.notice = "This meeting is being recorded. Stop the recording first."
                return
            }
            let (local, root, chosen, device) = (localVaultFolder(), vault.rootURL, vault.isChosen, phoneDeviceID())
            let problem = await Task.detached { removeMeeting(id, local: local, vaultRoot: root, vaultChosen: chosen, deviceID: device, basesFile: baseStoreURL(), now: Date()) }.value
            if let problem {
                self.notice = problem
            } else {
                gone = true
                self.deleted.insert(id)
                OpenDrafts.shared.discard(id)
                PendingFolders().set(id, nil)
                UnsavedNotes().drop(id)
                FirstTexts().drop(id)
                TranscriptDrafts.shared.kept[id] = nil
                SummaryDrafts.shared.drop(id)
                self.phoneIDs.remove(id)
                vault.forget(meeting: id)
            }
            vault.reload()
            vault.reloadLocal()
        }
        return gone
    }

    func dismissNotice() {
        // The one shown goes first, so a notice behind it is not lost unseen
        if recordingNote != nil { recordingNote = nil } else { notice = nil }
    }

    /// "Not now" on the guard: asked again at the next run
    func postpone() { heldBack = [] }

    /// Asks iOS for a background run; iOS decides when (PI17).
    static func scheduleBackground() {
        let request = BGAppRefreshTaskRequest(identifier: taskID)
        request.earliestBeginDate = Date(timeIntervalSinceNow: 6 * 3600)
        try? BGTaskScheduler.shared.submit(request)
    }
}
