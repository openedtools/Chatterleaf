import Foundation
import Testing
import VaultKit
@testable import RecordingKit

private func line(_ start: Double, _ end: Double) -> Segment { Segment(id: "s\(start)", start: start, end: end, speaker: nil, text: "words") }

@Test func bookmarksAreReadFromTheNotesAsBothAppsWriteThem() {
    // The iPhone writes 01:05, the desktop 1:05 and 1:02:05
    let notes = "Ask Sam about the gate.\n- Bookmark at 01:05\n- Bookmark at 1:05\n* Bookmark at 1:02:05\n- Bookmark at noon\nMy Bookmark at 00:09 was wrong\n"
    #expect(bookmarkTimes(in: notes) == [65, 3725])
    #expect(bookmarkTimes(in: nil).isEmpty)
}

@Test func aRecordingsOwnBookmarksAreFoundInWhatItSaves() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("marks-\(UUID().uuidString)")
    var session = RecordingSession(folder: folder, title: "Pond", started: Date(), deviceID: "dev-7e570002", transcriptOnly: true)
    try session.bookmark(at: 7.9)
    try session.bookmark(at: 3700)
    #expect(bookmarkTimes(in: bodySections(session.body).notes) == [7, 3700])
}

@Test func twoTapsWithinASecondAreOneBookmark() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("marks-\(UUID().uuidString)")
    var session = RecordingSession(folder: folder, title: "Pond", started: Date(), deviceID: "dev-7e570003", transcriptOnly: true)
    // As while paused, when the time stands still
    for time in [7.2, 7.2, 8.1, 8.3] { try session.bookmark(at: time) }
    #expect(session.bookmarks == [7.2, 8.3])
}

@Test func aBookmarkStandsAtTheLineBeingSaid() {
    let lines = [line(2.4, 6), line(7.5, 12), line(20, 24)]
    // Before anybody spoke; in the second a line began; in a silence, after what was said last
    #expect(bookmarksByLine([0, 7, 15, 90], in: lines) == [0: [0], 1: [7, 15], 2: [90]])
    #expect(bookmarksByLine([5], in: []).isEmpty)
}
