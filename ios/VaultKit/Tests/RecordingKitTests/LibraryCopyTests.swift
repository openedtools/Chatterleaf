// Moving a library from a chosen folder into Chatterleaf's own iCloud folder. All made up.

import Foundation
import Testing
@testable import RecordingKit
import VaultKit

private let me = "dev-0000bbbb"
private let pc = "dev-0000aaaa"

private func temp(_ name: String) throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func library() throws -> VaultWriter {
    let root = try temp("library"), now = timestampString(Date())
    try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: now, createdBy: pc)).utf8)
        .write(to: root.appendingPathComponent("quire-format.json"))
    return VaultWriter(root: root)
}

@discardableResult private func meeting(_ title: String, in library: VaultWriter, folder: String? = nil, by device: String = me) throws -> BaseRecord {
    var s = RecordingSession(folder: try temp("local"), title: title, started: Date().addingTimeInterval(-120), deviceID: device, transcriptOnly: true)
    try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
    try s.finish(at: Date(), duration: 60)
    return try library.moveIn(note: s.noteURL, folderID: folder)
}

private func everything(in root: URL) throws -> [String: Data] {
    var out: [String: Data] = [:]
    for case let path as String in FileManager.default.enumerator(atPath: root.path)! {
        if let data = try? Data(contentsOf: root.appendingPathComponent(path)) { out[path] = data }
    }
    return out
}

@Test func aWholeLibraryArrivesAndTheOldOneIsLeftAsItWas() throws {
    let (old, new) = (try library(), try library())
    let club = try old.createFolder(named: "Garden Club", deviceID: pc, now: Date())
    let mine = try meeting("Bench vote", in: old, folder: club.id)
    let theirs = try meeting("Pond", in: old, by: pc)
    try old.file(theirs.id, title: "Pond, agreed", folder: club.id, deviceID: me, now: Date())
    try old.announce(deviceID: pc, name: "Mac")
    let before = try everything(in: old.root)

    #expect(try new.copyLibrary(from: old.root).meetings == 2)
    let there = try VaultReader(root: new.root).read(), here = try VaultReader(root: old.root).read()
    #expect(there.meetings == here.meetings)
    #expect(there.folders == here.folders, "folders keep their ID")
    #expect(there.devices == [pc: "Mac"])
    #expect(there.meetings.allSatisfy { $0.segments?.count == 1 })
    #expect(try everything(in: old.root) == before, "only read")

    // Again: nothing more to do, and not one byte written
    let settled = try everything(in: new.root)
    #expect(try new.copyLibrary(from: old.root).meetings == 0)
    #expect(try everything(in: new.root) == settled)
    // The phone still knows its own note there
    #expect(new.recoverBase(mine.id, deviceID: me)?.sha256 == mine.sha256)
}

@Test func whatIsAlreadyThereStaysAndAFolderOfTheSameNameIsShared() throws {
    let (old, new) = (try library(), try library())
    let a = try old.createFolder(named: "garden club", deviceID: pc, now: Date())
    let b = try new.createFolder(named: "Garden Club", deviceID: me, now: Date())
    let kept = try meeting("Here first", in: new, folder: b.id)
    let moved = try meeting("Bench vote", in: old, folder: a.id)
    try old.file(moved.id, title: "Benches", folder: a.id, deviceID: pc, now: Date())

    #expect(try new.copyLibrary(from: old.root).folders == [a.id: b.id])
    let there = try VaultReader(root: new.root).read()
    #expect(there.folders.map(\.id) == [b.id])
    #expect(Set(there.meetings.map(\.id)) == [kept.id, moved.id])
    #expect(there.meetings.allSatisfy { $0.folderID == b.id && !$0.folderUnknown })
}

@Test func aDeletedMeetingDoesNotComeBack() throws {
    let (old, new) = (try library(), try library())
    let id = try meeting("Bench vote", in: old).id
    try new.copyLibrary(from: old.root)
    try new.deleteNote(id, deviceID: me, now: Date())
    try new.copyLibrary(from: old.root)
    #expect(try VaultReader(root: new.root).read().meetings.isEmpty)

    // And a mark made in the old library goes along, so a copy that turns up later stays gone
    let other = try meeting("Pond", in: old).id
    try old.deleteNote(other, deviceID: me, now: Date())
    try new.copyLibrary(from: old.root)
    #expect(new.deletedHere(deviceID: me).contains(other))
}

@Test func theSameDevicesLaterCopyWinsAndNeverAnotherDevices() throws {
    let (old, new) = (try library(), try library())
    let base = try meeting("Bench vote", in: old)
    try new.copyLibrary(from: old.root)
    let later = try old.update(base) { setTitle(&$0, title: "Benches, agreed", onlyIfDefault: false, now: Date(), deviceID: me) }
    #expect(later.rev > base.rev)
    #expect(try new.copyLibrary(from: old.root).meetings == 1)
    #expect(try VaultReader(root: new.root).read().meetings.first?.note.title == "Benches, agreed")
    // The other way round, the older copy changes nothing
    #expect(try old.copyLibrary(from: new.root).meetings == 0)
}

@Test func aLibraryStillArrivingIsNotCopied() throws {
    let (old, new) = (try library(), try library())
    let id = try meeting("Bench vote", in: old).id
    // What iCloud leaves in place of a file it has not brought down
    try FileManager.default.moveItem(at: old.root.appendingPathComponent("\(id).md"), to: old.root.appendingPathComponent(".\(id).md.icloud"))
    #expect(throws: LibraryCopyError.stillArriving) { try new.copyLibrary(from: old.root) }
    #expect(try VaultReader(root: new.root).read().meetings.isEmpty)
}

@Test func thePhonesNotesAreFoundAgainAfterTheMove() throws {
    let (old, new) = (try library(), try library())
    let a = try old.createFolder(named: "Garden Club", deviceID: pc, now: Date())
    _ = try new.createFolder(named: "GARDEN CLUB", deviceID: pc, now: Date())
    let base = try meeting("Bench vote", in: old, folder: a.id)
    var bases = BaseStore(file: try temp("bases").appendingPathComponent("b.json"))
    try bases.set(base)
    try new.copyLibrary(from: old.root)
    try bases.follow(to: new, deviceID: me)
    #expect(bases.records[base.id]?.path == "GARDEN CLUB/\(base.id).md")
    #expect(bases.records[base.id]?.sha256 == base.sha256)
}

@Test func aMeetingItsOwnDeviceDeletedAfterTheCopyGoesFromTheNewLibraryToo() throws {
    let (old, new) = (try library(), try library())
    let mine = try meeting("Bench vote", in: old).id
    let theirs = try meeting("Pond", in: old, by: pc).id
    try new.copyLibrary(from: old.root)
    // This device goes on with the old folder for a while, and deletes its meeting there
    try old.deleteNote(mine, deviceID: me, now: Date().addingTimeInterval(60))
    try new.copyLibrary(from: old.root)
    #expect(try VaultReader(root: new.root).read().meetings.map(\.id) == [theirs])
    #expect(try FileManager.default.contentsOfDirectory(atPath: new.root.path).allSatisfy { !$0.hasPrefix(mine) }, "its transcript too")

    // A mark another device wrote never removes a meeting that is here
    let trash = old.root.appendingPathComponent("_trash/\(theirs)")
    try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
    try Data(renderTombstone(id: theirs, deviceID: me, at: timestampString(Date().addingTimeInterval(60))).utf8).write(to: trash.appendingPathComponent("_deleted.json"))
    try new.copyLibrary(from: old.root)
    #expect(try VaultReader(root: new.root).read().meetings.map(\.id) == [theirs])
}

@Test func aTranscriptThatComesLaterIsBroughtByTheNextCopy() throws {
    let (old, new) = (try library(), try library())
    let id = try meeting("Bench vote", in: old).id
    let side = try #require(FileManager.default.contentsOfDirectory(atPath: old.root.path).first { $0.hasSuffix(".transcript.json") })
    let away = try temp("away").appendingPathComponent(side)
    try FileManager.default.moveItem(at: old.root.appendingPathComponent(side), to: away)
    #expect(try new.copyLibrary(from: old.root).unreadable == 1)
    try FileManager.default.moveItem(at: away, to: old.root.appendingPathComponent(side))
    #expect(try new.copyLibrary(from: old.root).unreadable == 0)
    let there = try #require(VaultReader(root: new.root).read().meetings.first { $0.id == id })
    #expect(there.segments?.count == 1)
}
