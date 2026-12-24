// Where a meeting's bookmarks are. A bookmark is a line in the notes, "- Bookmark at 05:12", written
// by this app and by the desktop, so the notes are the one place that knows them: taking the line out
// of the notes takes the bookmark away everywhere.

import Foundation
import VaultKit

/// The bookmarks written in these notes, in seconds, earliest first
public func bookmarkTimes(in notes: String?) -> [Double] {
    guard let notes else { return [] }
    let times: [Double] = notes.split(whereSeparator: \.isNewline).compactMap { line in
        guard let match = line.wholeMatch(of: /\s*[-*] Bookmark at (?:(\d{1,2}):)?(\d{1,2}):(\d{2})\s*/),
              let minutes = Double(match.2), let seconds = Double(match.3) else { return nil }
        return (match.1.flatMap { Double($0) } ?? 0) * 3600 + minutes * 60 + seconds
    }
    return Set(times).sorted()
}

/// The bookmarks by the line that was being said: its position, or the first line for one made before
/// anybody spoke. The times in the notes are whole seconds, so a line begun within that second counts.
public func bookmarksByLine(_ times: [Double], in segments: [Segment]) -> [Int: [Double]] {
    guard !segments.isEmpty else { return [:] }
    return Dictionary(grouping: times) { time in segments.lastIndex { $0.start < time.rounded(.down) + 1 } ?? 0 }
}
