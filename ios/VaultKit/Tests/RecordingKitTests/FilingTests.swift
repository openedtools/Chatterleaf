// Titles and folders from any device (sync-format.md sections 9a, 9b and 12). Every name is made up.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private let pc = "dev-0000aaaa"
private let phone = "dev-0000bbbb"
private let now = Date(timeIntervalSince1970: 1_790_000_000)

private func vault() throws -> URL {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("filing-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    let m = Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: now), created: timestampString(now), createdBy: pc)
    try Data(renderMarker(m).utf8).write(to: root.appendingPathComponent("quire-format.json"))
    return root
}

private func meeting(_ root: URL, by device: String, in folder: String?) throws -> BaseRecord {
    let local = FileManager.default.temporaryDirectory.appendingPathComponent("local-\(UUID().uuidString)")
    var s = RecordingSession(folder: local, title: "Pond planning", started: now, deviceID: device, transcriptOnly: true)
    try s.add(text: "The pond needs a new liner.", start: 0.2, end: 2.0)
    try s.finish(at: now.addingTimeInterval(60), duration: 60)
    return try VaultWriter(root: root).moveIn(note: s.noteURL, folderID: folder)
}

private func read(_ root: URL, _ id: String) throws -> VaultMeeting {
    try #require(try VaultReader(root: root).read().meetings.first { $0.id == id })
}

@Test func aMeetingFromAnotherDeviceIsFiledWithoutTouchingIt() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let base = try meeting(root, by: pc, in: nil)
    let before = try Data(contentsOf: root.appendingPathComponent(base.path))

    try writer.file(base.id, title: "Pond, part one", folder: folder.id, deviceID: phone, now: now)
    let m = try read(root, base.id)
    #expect(m.note.title == "Pond, part one" && m.folderID == folder.id && m.segments?.count == 1)
    #expect(try Data(contentsOf: root.appendingPathComponent(base.path)) == before)

    // A clock that is behind still makes the newest change
    try writer.file(base.id, title: "Pond, part two", folder: nil, deviceID: phone, now: now.addingTimeInterval(-3600))
    let f = try #require(writer.filing(of: base.id))
    #expect(f.updated > timestampString(now) && f.folder == nil)
    #expect(try read(root, base.id).folderID == nil)
}

@Test func anUnknownFolderChangesNothingAndAnInvalidFileIsIgnored() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let base = try meeting(root, by: pc, in: folder.id)
    try writer.file(base.id, title: "Pond", folder: newULID(at: now), deviceID: phone, now: now)
    #expect(try read(root, base.id).folderID == folder.id && read(root, base.id).note.title == "Pond")
    try Data("{\"quire\":1".utf8).write(to: root.appendingPathComponent("_filing/\(base.id).json"))
    #expect(try read(root, base.id).note.title == "Pond planning")
    #expect(try VaultReader(root: root).read().skipped["filing"] == 1)
}

@Test func aDeletedFolderGoesAndItsMeetingsStay() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let theirs = try meeting(root, by: pc, in: folder.id)
    try writer.file(theirs.id, title: "Pond", folder: folder.id, deviceID: pc, now: now)
    try writer.deleteFolder(folder.id, deviceID: phone, now: now)
    #expect(try VaultReader(root: root).read().folders.isEmpty)
    #expect(try read(root, theirs.id).folderID == nil)
    #expect(FileManager.default.fileExists(atPath: root.appendingPathComponent(theirs.path).path), "another device's file is never moved")
    // The folder file coming back late does not bring the folder back
    try Data(renderFolder(folder).utf8).write(to: root.appendingPathComponent("Garden Club/_folder.json"))
    #expect(try VaultReader(root: root).read().folders.isEmpty)

    let empty = try writer.createFolder(named: "Choir", deviceID: phone, now: now)
    try writer.deleteFolder(empty.id, deviceID: phone, now: now)
    #expect(!FileManager.default.fileExists(atPath: root.appendingPathComponent("Choir").path))
}

@Test func devicesSayWhatTheyAre() throws {
    let root = try vault()
    try VaultWriter(root: root).announce(deviceID: phone, name: "iPhone")
    #expect(try VaultReader(root: root).read().devices == [phone: "iPhone"])
    // The desktop's own file reads the same way
    try Data("{\"quire\":1,\"id\":\"\(pc)\",\"name\":\"Windows PC\",\"platform\":\"windows\"}\n".utf8).write(to: root.appendingPathComponent("_devices/\(pc).json"))
    #expect(try VaultReader(root: root).read().devices[pc] == "Windows PC")
}

@Test func aContinuedMeetingLeavesNoCopyInItsOldFolder() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: phone, now: now)
    let old = try meeting(root, by: phone, in: nil)
    let new = try writer.moveNote(old, toFolder: folder.id)
    // As a move cut short would leave it
    try FileManager.default.copyItem(at: root.appendingPathComponent(new.path), to: root.appendingPathComponent(old.path))
    writer.removeOldCopy(old, now: new)
    #expect(!FileManager.default.fileExists(atPath: root.appendingPathComponent(old.path).path))
    #expect(try read(root, old.id).segments?.count == 1)
}

@Test func aFolderFileStillOnItsWayIsNotTakenForNoFolder() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let base = try meeting(root, by: pc, in: folder.id)
    #expect(try !read(root, base.id).folderUnknown)
    let file = root.appendingPathComponent("Garden Club/_folder.json")
    try FileManager.default.removeItem(at: file)
    #expect(try read(root, base.id).folderUnknown)
    try Data("{\"quire\"".utf8).write(to: file)
    #expect(try read(root, base.id).folderUnknown)
    // Set from a device: known, whatever the directory says
    try writer.file(base.id, title: "Pond", folder: nil, deviceID: phone, now: now)
    #expect(try !read(root, base.id).folderUnknown)
    // Set to a folder that has not arrived
    try writer.file(base.id, title: "Pond", folder: newULID(at: now), deviceID: phone, now: now)
    #expect(try read(root, base.id).folderUnknown)
}

@Test func deletingAFolderSaysItsMeetingsAreInNone() throws {
    let root = try vault()
    let writer = VaultWriter(root: root)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let theirs = try meeting(root, by: pc, in: folder.id)
    try writer.deleteFolder(folder.id, deviceID: phone, now: now)
    let f = try #require(writer.filing(of: theirs.id))
    #expect(f.folder == nil && f.title == "Pond planning")
    #expect(try !read(root, theirs.id).folderUnknown)
}

@Test func nothingIsWrittenThroughALinkAndADamagedMarkDeletesNothing() throws {
    let root = try vault()
    let outside = FileManager.default.temporaryDirectory.appendingPathComponent("outside-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: outside, withIntermediateDirectories: true)
    try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("_filing"), withDestinationURL: outside)
    let writer = VaultWriter(root: root)
    #expect(throws: (any Error).self) { try writer.file(newULID(at: now), title: "Pond", folder: nil, deviceID: phone, now: now) }
    #expect(try FileManager.default.contentsOfDirectory(atPath: outside.path).isEmpty)

    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: now)
    let mark = root.appendingPathComponent("_trash/\(folder.id)")
    try FileManager.default.createDirectory(at: mark, withIntermediateDirectories: true)
    try Data("{\"id\":\"someone else\"}".utf8).write(to: mark.appendingPathComponent("_deleted.json"))
    #expect(try VaultReader(root: root).read().folders.map(\.id) == [folder.id])
}
