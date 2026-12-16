// Titles and folders set from another device (spec F-SYNC-5), and where the folder is. All made up.

import Foundation
import Testing
@testable import Quire
import RecordingKit
import VaultKit

private let me = "dev-0000bbbb"
private let pc = "dev-0000aaaa"

private func library(_ name: String) throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    let now = timestampString(Date())
    try Data(renderMarker(Marker(format: "quire-vault", version: 1, minReader: 1, vaultID: newULID(at: Date()), created: now, createdBy: pc)).utf8)
        .write(to: url.appendingPathComponent("quire-format.json"))
    return url
}

private struct Phone {
    let local: URL
    let vault: URL
    let bases = FileManager.default.temporaryDirectory.appendingPathComponent("bases-\(UUID().uuidString).json")
    let folders = PendingFolders(defaults: UserDefaults(suiteName: "sync-\(UUID().uuidString)")!)

    @discardableResult func run() -> HousekeepingResult {
        housekeep(local: local, vaultRoot: vault, vaultChosen: true, now: Date(), latestSeen: nil, confirmed: [], deviceID: me, basesFile: bases, folders: folders)
    }
    func edit(_ id: String, _ change: @escaping (inout Note) -> Void) -> (note: Note?, problem: String?) {
        applyEdit(id, draft: nil, local: local, vaultRoot: vault, deviceID: me, basesFile: bases, change)
    }
    func read(_ id: String) throws -> VaultMeeting { try #require(try VaultReader(root: vault).read().meetings.first { $0.id == id }) }
}

private func phoneWithAMeeting() throws -> (Phone, String) {
    let phone = Phone(local: try library("local"), vault: try library("vault"))
    var s = RecordingSession(folder: phone.local, title: "Bench vote", started: Date().addingTimeInterval(-120), deviceID: me, transcriptOnly: true)
    try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
    try s.finish(at: Date().addingTimeInterval(-60), duration: 60)
    #expect(phone.run().moved == 1)
    return (phone, s.id)
}

@Test func thePhonesOwnFilesFollowARenameAndMoveMadeElsewhere() throws {
    let (phone, id) = try phoneWithAMeeting()
    let writer = VaultWriter(root: phone.vault)
    let folder = try writer.createFolder(named: "Garden Club", deviceID: pc, now: Date())
    try writer.file(id, title: "Benches, agreed", folder: folder.id, deviceID: pc, now: Date())
    phone.run()
    let file = phone.vault.appendingPathComponent("Garden Club/\(id).md")
    #expect(try parseNote(try Data(contentsOf: file)).title == "Benches, agreed")
    #expect(!FileManager.default.fileExists(atPath: phone.vault.appendingPathComponent("\(id).md").path))
    // And then nothing more is written
    let settled = try Data(contentsOf: file)
    phone.run()
    #expect(try Data(contentsOf: file) == settled)
    #expect(try VaultReader(root: phone.vault).read().devices[me] == deviceName)
}

@Test func aNameGivenHereAfterOneGivenElsewhereWins() throws {
    let (phone, id) = try phoneWithAMeeting()
    try VaultWriter(root: phone.vault).file(id, title: "From the desk", folder: nil, deviceID: pc, now: Date())
    // Typing notes shows the name set elsewhere and does not undo it
    let typed = phone.edit(id) { setNotes(&$0, text: "Oak, not pine.", now: Date(), deviceID: me) }
    #expect(typed.problem == nil && typed.note?.title == "From the desk")
    #expect(try phone.read(id).note.title == "From the desk")
    // An automatic name never replaces it; a typed one does, for every device
    _ = phone.edit(id) { setTitle(&$0, title: "Guess", onlyIfDefault: true, now: Date(), deviceID: me) }
    #expect(try phone.read(id).note.title == "From the desk")
    _ = phone.edit(id) { setTitle(&$0, title: "From the phone", onlyIfDefault: false, now: Date(), deviceID: me) }
    #expect(VaultWriter(root: phone.vault).filing(of: id)?.title == "From the phone")
    #expect(try phone.read(id).note.title == "From the phone")
}

@Test func theFoldersPlaceIsSaidInPlainWords() {
    #expect(placeName("/private/var/mobile/Library/Mobile Documents/com~apple~CloudDocs/Quire", device: "iPhone") == "iCloud Drive › Quire")
    #expect(placeName("/private/var/mobile/Library/Mobile Documents/iCloud~md~obsidian/Documents/Notes/Quire", device: "iPhone") == "iCloud Drive › Obsidian › Notes › Quire")
    #expect(placeName("/private/var/mobile/Containers/Data/Application/0A1B/Documents/Notes/Quire", device: "iPhone") == "On My iPhone › Notes › Quire")
    #expect(editThere("Mac") == "Recorded on your Mac. Edit it there.")
    #expect(editThere("another device") == "Recorded on another device. Edit it there.")
}
