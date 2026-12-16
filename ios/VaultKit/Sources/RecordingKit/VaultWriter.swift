// Writes the phone's own meetings into the vault (spec F-IOS-VAULT-3, plan PI13 and PI14):
// sidecar first, then the note (sync-format.md section 15), each through a file coordinator so
// iCloud sees whole files; both read back and compared before the copy in the app's own folder is
// removed. Audio never goes in (F-IOS-VAULT-5). A later change is written only over the copy the
// phone last wrote; anything else is left alone (section 11, the phone's base).

import Foundation
import VaultKit

public enum VaultWriteError: Error, Equatable {
    /// No Chatterleaf marker in the folder
    case notAVault
    /// Made by a newer app: read, never written (section 13)
    case newerFormat
    /// The chosen folder is not in the vault (any more)
    case noSuchFolder
    /// A different file already has that name; it is never overwritten
    case nameTaken
    /// A transcript larger than any device reads
    case transcriptTooLong
    /// The local transcript is missing or does not match the note
    case sidecarMissing
    /// What was written did not read back the same
    case readBackFailed
    /// Another device changed the note since the phone wrote it
    case changedElsewhere
    /// A folder needs a name
    case emptyName
    /// The note is no longer where the phone wrote it
    case missing
    /// The local copy changed while it was being moved; it stays and moves next time
    case changedDuringMove
}

/// What the phone last wrote for one of its notes: where, its hash and its rev (the base).
public struct BaseRecord: Codable, Equatable, Sendable {
    public let id: String
    /// Relative to the vault root, with forward slashes
    public let path: String
    public let sha256: String
    public let rev: Int64
    /// What the phone is about to write there, kept before it does: if the app is ended in between,
    /// the file is still known as its own
    public var next: String?

    /// Whether a file with this hash is what the phone last wrote, or was about to
    func wrote(_ hash: String) -> Bool { hash == sha256 || hash == next }

    func writing(_ hash: String) -> BaseRecord {
        var copy = self
        copy.next = hash
        return copy
    }

    public init(id: String, path: String, sha256: String, rev: Int64) {
        self.id = id
        self.path = path
        self.sha256 = sha256
        self.rev = rev
    }
}

/// The bases, kept in the app's own storage (never in the vault).
public struct BaseStore: Sendable {
    public let file: URL
    public private(set) var records: [String: BaseRecord] = [:]

    public init(file: URL) {
        self.file = file
        if let data = try? Data(contentsOf: file), let list = try? JSONDecoder().decode([BaseRecord].self, from: data) {
            records = Dictionary(list.map { ($0.id, $0) }, uniquingKeysWith: { _, last in last })
        }
    }

    public mutating func set(_ record: BaseRecord) throws {
        records[record.id] = record
        try save()
    }

    /// After a folder's directory is renamed: notes that were in it are now under `to`.
    public mutating func rebase(dir from: String, to: String) throws {
        guard from != to else { return }
        let prefix = from + "/"
        var changed = false
        for (id, r) in records where r.path.hasPrefix(prefix) {
            var moved = BaseRecord(id: r.id, path: to + "/" + r.path.dropFirst(prefix.count), sha256: r.sha256, rev: r.rev)
            moved.next = r.next
            records[id] = moved
            changed = true
        }
        if changed { try save() }
    }

    public mutating func remove(_ id: String) throws {
        records[id] = nil
        try save()
    }

    private func save() throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let list = records.values.sorted { $0.id < $1.id }
        try JSONEncoder().encode(list).write(to: file, options: .atomic)
    }
}

public struct VaultWriter: Sendable {
    public let root: URL

    public init(root: URL) { self.root = root.standardizedFileURL }

    /// Moves a finished meeting from the app's own folder into the vault, at the root or in an
    /// existing folder. Safe to repeat: a move cut short is finished the next time.
    /// `record` keeps the base before the local copy is removed, so the phone never loses track of
    /// a note it wrote.
    public func moveIn(note localNote: URL, folderID: String?, record: (BaseRecord) throws -> Void = { _ in }) throws -> BaseRecord {
        try checkMarker()
        let noteData = try Data(contentsOf: localNote)
        let note = try parseNote(noteData)
        let localDir = localNote.deletingLastPathComponent()

        var sidecar: (name: String, data: Data)?
        if let ref = note.transcript {
            guard let data = try? Data(contentsOf: localDir.appendingPathComponent(ref.file)), sha256Hex(data) == ref.sha256 else {
                throw VaultWriteError.sidecarMissing
            }
            sidecar = (ref.file, data)
        }

        let dirName = try folderID.map(directory(of:))
        let dir = dirName.map { root.appendingPathComponent($0) } ?? root
        let noteName = "\(note.id).md"
        let noteURL = dir.appendingPathComponent(noteName)

        // Never write over someone else's file. The same bytes mean an earlier move got this far; an
        // older copy the phone itself wrote (a move cut short before a later local change, or a
        // meeting continued on the phone) is replaced, and its old transcript file goes after
        var replacedSidecar: String?
        if let existing = try? coordinatedRead(noteURL), existing != noteData {
            guard let theirs = try? parseNote(existing), theirs.id == note.id, theirs.updatedBy == note.updatedBy, theirs.rev <= note.rev else {
                throw VaultWriteError.nameTaken
            }
            replacedSidecar = theirs.transcript?.file
        }
        if let sidecar {
            let url = dir.appendingPathComponent(sidecar.name)
            if let existing = try? coordinatedRead(url) {
                guard existing == sidecar.data else { throw VaultWriteError.nameTaken }
            } else {
                try coordinatedWrite(sidecar.data, to: url)
            }
        }
        try coordinatedWrite(noteData, to: noteURL)

        // Read back before anything local is removed
        guard (try? coordinatedRead(noteURL)) == noteData else { throw VaultWriteError.readBackFailed }
        if let sidecar {
            guard (try? coordinatedRead(dir.appendingPathComponent(sidecar.name))) == sidecar.data else { throw VaultWriteError.readBackFailed }
        }
        let path = dirName.map { "\($0)/\(noteName)" } ?? noteName
        let base = BaseRecord(id: note.id, path: path, sha256: sha256Hex(noteData), rev: note.rev)
        try record(base)
        // A change made on the phone while this ran stays local and moves next time
        guard (try? Data(contentsOf: localNote)) == noteData else { throw VaultWriteError.changedDuringMove }
        if let old = replacedSidecar, old != sidecar?.name, old.hasPrefix("\(note.id).") && old.hasSuffix(".transcript.json") && !old.contains("/") {
            try? coordinatedDelete(dir.appendingPathComponent(old))
        }
        if let sidecar { try? FileManager.default.removeItem(at: localDir.appendingPathComponent(sidecar.name)) }
        try FileManager.default.removeItem(at: localNote)
        return base
    }

    /// Changes one of the phone's notes in the vault ("Keep this one", "Delete audio now"), only
    /// if the file is still exactly what the phone last wrote. Returns the new base.
    /// `record` keeps what is about to be written, so being ended in the middle loses nothing.
    public func update(_ base: BaseRecord, record: (BaseRecord) throws -> Void = { _ in }, change: (inout Note) -> Void) throws -> BaseRecord {
        try checkMarker()
        let url = root.appendingPathComponent(base.path)
        guard let data = try? coordinatedRead(url) else { throw VaultWriteError.missing }
        guard base.wrote(sha256Hex(data)) else { throw VaultWriteError.changedElsewhere }
        var note = try parseNote(data)
        let before = note
        change(&note)
        guard note != before else { return BaseRecord(id: base.id, path: base.path, sha256: sha256Hex(data), rev: note.rev) }
        let out = Data(renderNote(note).utf8)
        try record(base.writing(sha256Hex(out)))
        try coordinatedWrite(out, to: url)
        guard (try? coordinatedRead(url)) == out else { throw VaultWriteError.readBackFailed }
        return BaseRecord(id: note.id, path: base.path, sha256: sha256Hex(out), rev: note.rev)
    }

    /// Makes a folder at the top of the vault (sync-format section 9, plan PN2). Its directory
    /// is named from the name, with " (2)" and so on when another folder already has it (the new
    /// folder always has the larger ID).
    public func createFolder(named name: String, deviceID: String, now: Date) throws -> Folder {
        try checkMarker()
        let clean = nfc(name.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !clean.isEmpty else { throw VaultWriteError.emptyName }
        let stamp = timestampString(now)
        let folder = Folder(id: newULID(at: now), name: clean, created: stamp, updated: stamp, updatedBy: deviceID)
        let dir = root.appendingPathComponent(freeDirName(for: clean, except: nil))
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        try writeFolder(folder, in: dir)
        return folder
    }

    /// Brings folders made on the phone before a vault was chosen into this vault: a vault folder
    /// with the same name (letter case ignored) is used, otherwise one is made. Returns the
    /// phone's folder ID mapped to the vault's.
    public func adoptFolders(_ phoneFolders: [Folder], existing: [Folder], deviceID: String, now: Date) throws -> [String: String] {
        var map: [String: String] = [:]
        var known = existing
        for folder in phoneFolders {
            if let same = known.first(where: { $0.name.compare(folder.name, options: .caseInsensitive) == .orderedSame }) {
                map[folder.id] = same.id
            } else {
                let made = try createFolder(named: folder.name, deviceID: deviceID, now: now)
                known.append(made)
                map[folder.id] = made.id
            }
        }
        return map
    }

    /// Removes a folder that holds nothing but its `_folder.json` (the phone's own folder, once its
    /// meetings have moved into the vault). A folder with anything else in it stays.
    public func removeEmptyFolder(_ id: String) throws {
        let dir = root.appendingPathComponent(try directory(of: id))
        let items = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0 != ".DS_Store" }
        guard items == ["_folder.json"] else { return }
        try coordinatedDelete(dir)
    }

    /// Renames a folder: its `_folder.json`, and its directory unless another device's files are in
    /// it (section 9). Notes inside keep their bytes. Returns the folder and its directory before and after, for `BaseStore.rebase`.
    public func renameFolder(_ id: String, to name: String, deviceID: String, now: Date) throws -> (folder: Folder, from: String, to: String) {
        try checkMarker()
        let clean = nfc(name.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !clean.isEmpty else { throw VaultWriteError.emptyName }
        let current = try directory(of: id)
        var folder = try parseFolder(try coordinatedRead(root.appendingPathComponent(current).appendingPathComponent("_folder.json")))
        folder.name = clean
        folder.updated = later(than: folder.updated, now)
        folder.updatedBy = deviceID
        var dir = root.appendingPathComponent(current)
        let wanted = holdsOthersFiles(dir, deviceID: deviceID) ? current : freeDirName(for: clean, except: current)
        if wanted != current {
            let target = root.appendingPathComponent(wanted)
            if wanted.lowercased() == current.lowercased() {
                // Only the letter case changes: the same directory on a case-insensitive volume, so
                // through a temporary name (as the desktop does)
                let staging = root.appendingPathComponent("_tmp-\(id)")
                try coordinatedMove(dir, to: staging)
                try coordinatedMove(staging, to: target)
            } else {
                try coordinatedMove(dir, to: target)
            }
            dir = target
        }
        try writeFolder(folder, in: dir)
        return (folder, current, wanted)
    }

    /// Deletes a folder for every device: the mark first, then its `_folder.json`, then the
    /// directory if nothing is left in it. Meetings stay (the phone's own are moved out before).
    public func deleteFolder(_ id: String, deviceID: String, now: Date) throws {
        try checkMarker()
        let dir = root.appendingPathComponent(try directory(of: id))
        // Other devices' meetings stay where they are, so each is said to be in no folder now: once
        // the folder's file is gone, nothing else would say so
        let inside = try VaultReader(root: root).read().meetings.filter { $0.folderID == id && $0.note.updatedBy != deviceID }
        for m in inside { try file(m.id, title: m.note.title, folder: nil, deviceID: deviceID, now: now) }
        _ = try ownDir("_trash")
        let trash = try ownDir("_trash/\(id)")
        try coordinatedWrite(Data(renderTombstone(id: id, deviceID: deviceID, at: timestampString(now)).utf8), to: trash.appendingPathComponent("_deleted.json"))
        try coordinatedDelete(dir.appendingPathComponent("_folder.json"))
        let left = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? ["?"]
        if left.allSatisfy({ $0 == ".DS_Store" }) { try? coordinatedDelete(dir) }
    }

    /// Deletes one of this device's own meetings for every device: the mark first, so a copy that
    /// turns up later is known for a deleted one, then its note, transcript and filing. The text
    /// is not kept in `_trash`: the person was asked, and was told it cannot be undone.
    public func deleteNote(_ id: String, deviceID: String, now: Date) throws {
        try checkMarker()
        guard let first = find(id) else { throw VaultWriteError.missing }
        guard let note = try? parseNote(coordinatedRead(root.appendingPathComponent(first))), note.updatedBy == deviceID else { throw VaultWriteError.changedElsewhere }
        _ = try ownDir("_trash")
        let trash = try ownDir("_trash/\(id)")
        try coordinatedWrite(Data(renderTombstone(id: id, deviceID: deviceID, at: timestampString(now)).utf8), to: trash.appendingPathComponent("_deleted.json"))
        // The mark decides: what cannot be removed now goes the next time Chatterleaf tidies up
        finishDeletion(id, deviceID: deviceID)
    }

    /// Meetings and folders whose deletion mark this device wrote
    public func deletedHere(deviceID: String) -> [String] {
        struct Mark: Decodable { let id: String, deleted_by: String }
        let trash = root.appendingPathComponent("_trash")
        return ((try? FileManager.default.contentsOfDirectory(atPath: trash.path)) ?? []).filter { id in
            guard isULID(id), let data = try? Data(contentsOf: trash.appendingPathComponent("\(id)/_deleted.json")),
                  let mark = try? JSONDecoder().decode(Mark.self, from: data) else { return false }
            return mark.id == id && mark.deleted_by == deviceID
        }
    }

    /// Removes the files of a meeting whose mark is written, also after a deletion that was cut
    /// short. The note goes last: while it is there, the rest is still known to be unfinished.
    public func finishDeletion(_ id: String, deviceID: String) {
        while let path = find(id) {
            let url = root.appendingPathComponent(path)
            guard let data = try? coordinatedRead(url), let note = try? parseNote(data), note.updatedBy == deviceID else { return }
            let dir = url.deletingLastPathComponent()
            let filing = root.appendingPathComponent("_filing/\(id).json")
            do {
                for name in try FileManager.default.contentsOfDirectory(atPath: dir.path) where name.hasPrefix(id) && name.hasSuffix(".transcript.json") {
                    try coordinatedDelete(dir.appendingPathComponent(name))
                }
                if FileManager.default.fileExists(atPath: filing.path) { try coordinatedDelete(filing) }
                try coordinatedDelete(url)
            } catch { return }
        }
    }

    /// A file in `dir` this device did not write, or cannot read: the directory keeps its name
    private func holdsOthersFiles(_ dir: URL, deviceID: String) -> Bool {
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: dir.path) else { return true }
        let own = Set(names.filter { $0.hasSuffix(".md") }.map { String($0.dropLast(3)) }.filter { id in
            (try? coordinatedRead(dir.appendingPathComponent("\(id).md"))).flatMap { try? parseNote($0) }?.updatedBy == deviceID
        })
        return names.contains { name in
            if name == "_folder.json" || name == ".DS_Store" { return false }
            let id = String(name.prefix(26))
            return !(own.contains(id) && (name == "\(id).md" || name.hasSuffix(".transcript.json")))
        }
    }

    /// A directory of Chatterleaf's own in the vault, made when missing; a link in its place is refused,
    /// so nothing is written outside the vault
    private func ownDir(_ name: String) throws -> URL {
        let dir = root.appendingPathComponent(name)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let values = try dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values.isDirectory == true, values.isSymbolicLink != true else { throw VaultWriteError.notAVault }
        return dir
    }

    /// `now`, or just after `known` when this clock is behind, so the change made last wins
    private func later(than known: String?, _ now: Date) -> String {
        guard let known = known.flatMap(parseTimestamp), known >= now else { return timestampString(now) }
        return timestampString(known.addingTimeInterval(0.001))
    }

    /// The title and folder set for a meeting from any device, or nil when nothing was (section 9a)
    public func filing(of id: String) -> Filing? {
        guard isULID(id), let data = try? coordinatedRead(root.appendingPathComponent("_filing/\(id).json")),
              let f = try? parseFiling(data), f.id == id else { return nil }
        return f
    }

    /// Renames or moves a meeting for every device, without touching its note.
    public func file(_ id: String, title: String, folder: String?, deviceID: String, now: Date) throws {
        try checkMarker()
        let clean = nfc(title.split(whereSeparator: \.isNewline).joined(separator: " ").trimmingCharacters(in: .whitespaces))
        guard isULID(id), !clean.isEmpty else { throw VaultWriteError.emptyName }
        let before = filing(of: id)
        if let before, before.title == clean, before.folder == folder { return }
        let f = Filing(id: id, title: String(clean.prefix(500)), folder: folder, updated: later(than: before?.updated, now), updatedBy: deviceID)
        let dir = try ownDir("_filing")
        let (url, out) = (dir.appendingPathComponent("\(id).json"), Data(renderFiling(f).utf8))
        try coordinatedWrite(out, to: url)
        guard (try? coordinatedRead(url)) == out else { throw VaultWriteError.readBackFailed }
    }

    /// Says which device this is, for the labels on its meetings (section 9b).
    public func announce(deviceID: String, name: String) throws {
        try checkMarker()
        let dir = root.appendingPathComponent("_devices")
        let (url, out) = (dir.appendingPathComponent("\(deviceID).json"), Data(renderDevice(id: deviceID, name: name).utf8))
        if (try? coordinatedRead(url)) == out { return }
        _ = try ownDir("_devices")
        try coordinatedWrite(out, to: url)
    }

    /// Takes away the copy a continued meeting left in the folder it was in before, only if it is
    /// still exactly what the phone wrote there.
    public func removeOldCopy(_ old: BaseRecord, now current: BaseRecord) {
        guard old.id == current.id, old.path != current.path else { return }
        let url = root.appendingPathComponent(old.path)
        guard let data = try? coordinatedRead(url), old.wrote(sha256Hex(data)), let note = try? parseNote(data), note.id == old.id else { return }
        try? coordinatedDelete(url)
        deleteTranscripts(of: note.id, in: url.deletingLastPathComponent())
    }

    /// Moves one of the phone's notes (and its transcript) into a folder or to the vault root,
    /// only if the note is still exactly what the phone last wrote. Returns the new base.
    public func moveNote(_ base: BaseRecord, toFolder folderID: String?) throws -> BaseRecord {
        try checkMarker()
        let from = root.appendingPathComponent(base.path)
        guard let data = try? coordinatedRead(from) else { throw VaultWriteError.missing }
        guard base.wrote(sha256Hex(data)) else { throw VaultWriteError.changedElsewhere }
        let note = try parseNote(data)
        let dirName = try folderID.map(directory(of:))
        let path = dirName.map { "\($0)/\(note.id).md" } ?? "\(note.id).md"
        guard path != base.path else { return BaseRecord(id: note.id, path: path, sha256: sha256Hex(data), rev: note.rev) }
        let fromDir = from.deletingLastPathComponent()
        let toDir = dirName.map { root.appendingPathComponent($0) } ?? root
        var files = [(name: "\(note.id).md", data: data)]
        if let ref = note.transcript {
            // Never move a note away from its transcript
            guard let side = try? coordinatedRead(fromDir.appendingPathComponent(ref.file)), sha256Hex(side) == ref.sha256 else {
                throw VaultWriteError.sidecarMissing
            }
            files.insert((ref.file, side), at: 0)
        }
        // Sidecar first, then the note, each read back; never over a different file
        for file in files {
            let url = toDir.appendingPathComponent(file.name)
            if let existing = try? coordinatedRead(url) {
                guard existing == file.data else { throw VaultWriteError.nameTaken }
            } else {
                try coordinatedWrite(file.data, to: url)
            }
            guard (try? coordinatedRead(url)) == file.data else { throw VaultWriteError.readBackFailed }
        }
        // The note first: if it cannot go, the old base still points at a real file and a retry
        // finds the new copy already in place
        try coordinatedDelete(fromDir.appendingPathComponent(files[files.count - 1].name))
        if files.count > 1 { try? coordinatedDelete(fromDir.appendingPathComponent(files[0].name)) }
        deleteTranscripts(of: note.id, in: fromDir)
        return BaseRecord(id: note.id, path: path, sha256: sha256Hex(data), rev: note.rev)
    }

    /// A directory name for `name` that no other folder uses, compared ignoring case.
    private func freeDirName(for name: String, except own: String?) -> String {
        let fold = { (s: String) in nfc(s).folding(options: [.caseInsensitive], locale: nil) }
        let taken = Set(((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []).filter { $0 != own }.map(fold))
        let base = folderDirName(name)
        var candidate = base
        var n = 2
        while taken.contains(fold(candidate)) {
            candidate = "\(base) (\(n))"
            n += 1
        }
        return candidate
    }

    private func writeFolder(_ folder: Folder, in dir: URL) throws {
        let out = Data(renderFolder(folder).utf8)
        let url = dir.appendingPathComponent("_folder.json")
        try coordinatedWrite(out, to: url)
        guard (try? coordinatedRead(url)) == out else { throw VaultWriteError.readBackFailed }
    }

    private func coordinatedMove(_ from: URL, to: URL) throws {
        var coordinationError: NSError?
        var moveError: Error?
        NSFileCoordinator(filePresenter: nil).coordinate(writingItemAt: from, options: .forMoving, writingItemAt: to, options: .forReplacing, error: &coordinationError) { a, b in
            do { try FileManager.default.moveItem(at: a, to: b) } catch { moveError = error }
        }
        if let error = coordinationError ?? moveError { throw error }
    }

    func coordinatedDelete(_ url: URL) throws {
        var coordinationError: NSError?
        var deleteError: Error?
        NSFileCoordinator(filePresenter: nil).coordinate(writingItemAt: url, options: .forDeleting, error: &coordinationError) { target in
            do { try FileManager.default.removeItem(at: target) } catch { deleteError = error }
        }
        if let error = coordinationError ?? deleteError { throw error }
    }

    /// Where the vault holds note `id` (root or a folder), or nil.
    public func find(_ id: String) -> String? {
        guard isULID(id) else { return nil }
        let name = "\(id).md"
        if FileManager.default.fileExists(atPath: root.appendingPathComponent(name).path) { return name }
        for dir in (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? [] where !dir.hasPrefix("_") && !dir.hasPrefix(".") {
            if FileManager.default.fileExists(atPath: root.appendingPathComponent(dir).appendingPathComponent(name).path) { return "\(dir)/\(name)" }
        }
        return nil
    }

    /// A base for a note the phone wrote but lost track of: only when the file still says the phone
    /// wrote it last, so nothing another device changed is ever taken over.
    public func recoverBase(_ id: String, deviceID: String) -> BaseRecord? {
        guard let path = find(id), let data = try? coordinatedRead(root.appendingPathComponent(path)),
              let note = try? parseNote(data), note.id == id, note.updatedBy == deviceID else { return nil }
        return BaseRecord(id: id, path: path, sha256: sha256Hex(data), rev: note.rev)
    }

    func checkMarker() throws {
        guard let data = try? coordinatedRead(root.appendingPathComponent("quire-format.json")), let marker = try? parseMarker(data) else {
            throw VaultWriteError.notAVault
        }
        guard marker.minReader <= formatLevel else { throw VaultWriteError.newerFormat }
    }

    /// The directory of a folder, found by the ID in its `_folder.json` (the name is only for people)
    private func directory(of folderID: String) throws -> String {
        let fm = FileManager.default
        for name in (try? fm.contentsOfDirectory(atPath: root.path)) ?? [] where !name.hasPrefix("_") && !name.hasPrefix(".") {
            let dir = root.appendingPathComponent(name)
            let values = try? dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
            guard values?.isDirectory == true, values?.isSymbolicLink != true else { continue }
            if let data = try? Data(contentsOf: dir.appendingPathComponent("_folder.json")), (try? parseFolder(data))?.id == folderID {
                return name
            }
        }
        throw VaultWriteError.noSuchFolder
    }

    func coordinatedWrite(_ data: Data, to url: URL) throws {
        var coordinationError: NSError?
        var writeError: Error?
        NSFileCoordinator(filePresenter: nil).coordinate(writingItemAt: url, options: .forReplacing, error: &coordinationError) { target in
            do { try data.write(to: target, options: .atomic) } catch { writeError = error }
        }
        if let error = coordinationError ?? writeError { throw error }
    }

    func coordinatedRead(_ url: URL) throws -> Data {
        var coordinationError: NSError?
        var result: Result<Data, Error> = .failure(VaultWriteError.missing)
        NSFileCoordinator(filePresenter: nil).coordinate(readingItemAt: url, options: [], error: &coordinationError) { target in
            result = Result { try Data(contentsOf: target) }
        }
        if let coordinationError { throw coordinationError }
        return try result.get()
    }
}
