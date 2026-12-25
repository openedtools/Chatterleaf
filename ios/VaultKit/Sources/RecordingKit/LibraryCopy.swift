// Copies one synced library into another ("Move my meetings to iCloud"): from a folder the person
// chose earlier into Chatterleaf's own folder in iCloud Drive. The folder it copies from is only
// read, and is left as it was: other devices may still use it. Safe to repeat.

import Foundation
import VaultKit

public enum LibraryCopyError: Error, Equatable {
    /// Files of one of the two libraries are still on their way from iCloud
    case stillArriving
}

public struct LibraryCopy: Equatable, Sendable {
    /// Meetings written, new or newer than the copy that was there
    public var meetings = 0
    /// Folder IDs of the old library that are another folder's in the new one (the same name)
    public var folders: [String: String] = [:]
    /// Meetings, transcripts and people that are in the old library but could not be read there
    public var unreadable = 0

    public init() {}
}

/// Who deleted something and when, as its mark says
private struct DeletionMark: Decodable { let id: String, deleted_at: String, deleted_by: String }

extension VaultWriter {
    /// Brings every meeting, folder, person and deletion mark of the library at `source` into this
    /// one. What this library already has stays, unless the other copy of a meeting is the same
    /// device's later one. A meeting deleted here does not come back.
    @discardableResult public func copyLibrary(from source: URL) throws -> LibraryCopy {
        try checkMarker()
        let from = VaultWriter(root: source)
        let theirs = try VaultReader(root: from.root).read()
        guard !theirs.newerFormat else { throw VaultWriteError.newerFormat }
        let ours = try VaultReader(root: root).read()
        guard theirs.waitingForICloud == 0, ours.waitingForICloud == 0 else { throw LibraryCopyError.stillArriving }
        var result = LibraryCopy()

        result.unreadable = ["note", "person", "folder"].reduce(0) { $0 + (theirs.skipped[$1] ?? 0) }

        // Marks first, so nothing deleted is copied for a moment. A mark removes a meeting that is
        // here only when the device that recorded it deleted it, after this copy was made.
        let deletedHere = marks()
        let deletedThere = from.marks()
        for (id, data) in deletedThere where deletedHere[id] == nil && !ours.folders.contains(where: { $0.id == id }) {
            var deletedBy: String?
            if let path = find(id) {
                guard let mark = try? JSONDecoder().decode(DeletionMark.self, from: data),
                      let note = try? parseNote(try coordinatedRead(root.appendingPathComponent(path))),
                      note.updatedBy == mark.deleted_by, mark.deleted_at >= note.updated else { continue }
                deletedBy = mark.deleted_by
            }
            _ = try ownDir("_trash")
            try put(data, at: try ownDir("_trash/\(id)").appendingPathComponent("_deleted.json"))
            if let deletedBy { finishDeletion(id, deviceID: deletedBy) }
        }

        // Folders keep their ID, so every device goes on knowing them; one with the same name is used
        var home: [String: String] = [:]
        for folder in theirs.folders where deletedHere[folder.id] == nil {
            if ours.folders.contains(where: { $0.id == folder.id }) {
                home[folder.id] = folder.id
            } else if let same = ours.folders.first(where: { $0.name.compare(folder.name, options: .caseInsensitive) == .orderedSame }) {
                home[folder.id] = same.id
                result.folders[folder.id] = same.id
            } else {
                let dir = root.appendingPathComponent(freeDirName(for: folder.name, except: nil))
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
                try writeFolder(folder, in: dir)
                home[folder.id] = folder.id
            }
        }

        // People before the meetings that name them
        let people = theirs.people.filter { deletedHere[$0.id] == nil }
        result.unreadable += people.count - (try adoptPeople(people)).count

        for meeting in theirs.meetings where deletedHere[meeting.id] == nil {
            guard let path = from.find(meeting.id) else {
                result.unreadable += 1
                continue
            }
            let old = from.root.appendingPathComponent(path)
            let data = try from.coordinatedRead(old)
            let note = try parseNote(data)
            // The transcript's name is never taken from a file without being checked: it has to be the
            // one its ID and hash give
            var side: (name: String, data: Data)?
            if let ref = note.transcript, isSHA256(ref.sha256), ref.file == sidecarName(noteID: note.id, sha256: ref.sha256),
               let data = try? from.coordinatedRead(old.deletingLastPathComponent().appendingPathComponent(ref.file)), sha256Hex(data) == ref.sha256 {
                side = (ref.file, data)
            }
            if note.transcript != nil, side == nil { result.unreadable += 1 }
            var dir = root
            if let there = find(note.id) {
                let known = try parseNote(try coordinatedRead(root.appendingPathComponent(there)))
                dir = root.appendingPathComponent(there).deletingLastPathComponent()
                guard note.rev > known.rev, note.updatedBy == known.updatedBy else {
                    // A transcript that had not arrived the last time
                    if let side, known.transcript?.sha256 == note.transcript?.sha256 { try put(side.data, at: dir.appendingPathComponent(side.name)) }
                    continue
                }
            } else if let folder = meeting.folderID.flatMap({ home[$0] }) {
                dir = root.appendingPathComponent(try directory(of: folder))
            }
            // The transcript first, as always (sync-format section 15)
            if let side { try put(side.data, at: dir.appendingPathComponent(side.name)) }
            try put(data, at: dir.appendingPathComponent("\(note.id).md"))
            result.meetings += 1
        }

        // The later title and folder counts, as between any two devices (section 9a)
        for (id, theirs) in theirs.filing where deletedHere[id] == nil && find(id) != nil {
            var filing = theirs
            if let folder = filing.folder { filing.folder = home[folder] ?? (deletedHere[folder] != nil ? nil : folder) }
            if let ours = self.filing(of: id), (ours.updated, ours.updatedBy) >= (filing.updated, filing.updatedBy) { continue }
            try put(Data(renderFiling(filing).utf8), at: try ownDir("_filing").appendingPathComponent("\(id).json"))
        }

        // Which device each meeting was recorded on
        for id in theirs.devices.keys where ours.devices[id] == nil {
            guard let data = try? from.coordinatedRead(from.root.appendingPathComponent("_devices/\(id).json")) else { continue }
            try put(data, at: try ownDir("_devices").appendingPathComponent("\(id).json"))
        }
        return result
    }

    /// The deletion marks of this library, by the ID of what was deleted
    private func marks() -> [String: Data] {
        let trash = root.appendingPathComponent("_trash")
        var out: [String: Data] = [:]
        for id in (try? FileManager.default.contentsOfDirectory(atPath: trash.path)) ?? [] where isULID(id) {
            if let data = try? coordinatedRead(trash.appendingPathComponent("\(id)/_deleted.json")), tombstoneID(data) == id { out[id] = data }
        }
        return out
    }

    private func put(_ data: Data, at url: URL) throws {
        if (try? coordinatedRead(url)) == data { return }
        try coordinatedWrite(data, to: url)
        guard (try? coordinatedRead(url)) == data else { throw VaultWriteError.readBackFailed }
    }
}

extension BaseStore {
    /// After the library moved: where this device's notes are now. One that is not there is left as
    /// it was, and found again by its ID when it is needed.
    public mutating func follow(to writer: VaultWriter, deviceID: String) throws {
        for id in records.keys { if let base = writer.recoverBase(id, deviceID: deviceID) { try set(base) } }
    }
}
