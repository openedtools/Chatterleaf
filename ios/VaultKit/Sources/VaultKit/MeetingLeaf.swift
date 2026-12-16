// A meeting's own leaf (plan PY1): the app's leaf with a vein drawn from the rhythm of the talk.
// The desktop draws the same one (frontend/src/lib/leaf.ts); both are tested with
// frontend/tests/fixtures/leaf.json.

import Foundation

private let leafParts = 6

/// How much was said in each sixth of the meeting, 0.2 to 1, or nil when nothing was said.
public func leafRhythm(_ lines: [(start: Double, end: Double, characters: Int)]) -> [Double]? {
    let total = lines.map { max($0.start, $0.end) }.max() ?? 0
    guard total > 0 else { return nil }
    var said = [Double](repeating: 0, count: leafParts)
    let width = total / Double(leafParts)
    for line in lines {
        let characters = Double(line.characters)
        guard line.end > line.start else {
            said[min(leafParts - 1, max(0, Int(line.start / width)))] += characters
            continue
        }
        for i in 0..<leafParts {
            let shared = min(line.end, Double(i + 1) * width) - max(line.start, Double(i) * width)
            if shared > 0 { said[i] += characters * shared / (line.end - line.start) }
        }
    }
    let (low, high) = (said.min()!, said.max()!)
    guard high > 0 else { return nil }
    if high - low < high * 0.02 { return said.map { _ in 0.6 } }
    return said.map { 0.2 + 0.8 * ($0 - low) / (high - low) }
}

public func leafRhythm(of segments: [Segment]) -> [Double]? {
    leafRhythm(segments.map { ($0.start, $0.end, $0.text.unicodeScalars.count) })
}

/// The vein on the leaf's 512 square, as an SVG path of absolute M and C.
public func leafVein(_ rhythm: [Double]?) -> String {
    let (start, end) = ((x: 70.0, y: 332.0), (x: 423.0, y: 248.0))
    var points = [start]
    for (i, share) in (rhythm ?? []).enumerated() {
        let t = Double(i + 1) / Double(leafParts + 1)
        let (x, y) = (start.x + (end.x - start.x) * t, start.y + (end.y - start.y) * t)
        // Lower near the ends, where the leaf is narrow
        let height = share * 120 * (0.5 + 0.5 * sin(.pi * t))
        points.append((x, i % 2 == 0 ? y - height : y + height * 0.6))
    }
    points.append(end)
    func p(_ i: Int) -> (x: Double, y: Double) { points[max(0, min(points.count - 1, i))] }
    func n(_ v: Double) -> String { String(format: "%.1f", locale: Locale(identifier: "en_US_POSIX"), (v * 10 + 0.5).rounded(.down) / 10) }
    var d = "M\(n(start.x)) \(n(start.y))"
    for i in 0..<(points.count - 1) {
        let (a, b, c, e) = (p(i - 1), p(i), p(i + 1), p(i + 2))
        d += "C\(n(b.x + (c.x - a.x) / 6)) \(n(b.y + (c.y - a.y) / 6)) \(n(c.x - (e.x - b.x) / 6)) \(n(c.y - (e.y - b.y) / 6)) \(n(c.x)) \(n(c.y))"
    }
    return d
}

/// Which folder colour a folder has: its place in the order the folders were made, so a new folder
/// never changes the others. Nil for no folder.
public func folderOrder(_ id: String?, in folders: [Folder]) -> Int? {
    guard let id else { return nil }
    func made(_ f: Folder) -> Date { parseWhen(f.created) ?? .distantPast }
    return folders.sorted { (made($0), $0.id) < (made($1), $1.id) }.firstIndex { $0.id == id }
}

func parseWhen(_ text: String) -> Date? {
    (try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))) ?? (try? Date(text, strategy: .iso8601))
}
