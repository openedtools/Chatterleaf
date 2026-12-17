// Finds the good sound in an `.aac` recording (plan Phase AC). Each ADTS frame says how long it is,
// so the real length is the number of frames. iOS's own reader stops at the first damaged spot, and
// its player only guesses the length; this goes on after the damage at the next good frame.

import Foundation

public struct AdtsScan: Equatable, Sendable {
    /// The length of all good frames together
    public let seconds: Double
    /// Where the good frames are, in bytes
    public let runs: [Range<Int>]
    /// Bytes that belong to no good frame
    public let skipped: Int

    public init(url: URL) throws { self.init(try Data(contentsOf: url, options: .mappedIfSafe)) }

    public init(_ data: Data) {
        var (runs, skipped, seconds, at) = ([Range<Int>](), 0, 0.0, 0)
        data.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
            while at < bytes.count {
                // Sound can look like a header by chance: after damage the next one has to fit too
                if let frame = Self.frame(bytes, at), at + frame.bytes <= bytes.count,
                   at + frame.bytes == bytes.count || Self.frame(bytes, at + frame.bytes) != nil || runs.last?.upperBound == at {
                    let end = at + frame.bytes
                    if let last = runs.last, last.upperBound == at { runs[runs.count - 1] = last.lowerBound..<end } else { runs.append(at..<end) }
                    seconds += frame.seconds
                    at = end
                } else {
                    skipped += 1
                    at += 1
                }
            }
        }
        (self.runs, self.skipped, self.seconds) = (runs, skipped, seconds)
    }

    private static let rates = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350]

    private static func frame(_ b: UnsafeRawBufferPointer, _ i: Int) -> (bytes: Int, seconds: Double)? {
        guard i + 7 <= b.count, b[i] == 0xFF, b[i + 1] & 0xF6 == 0xF0 else { return nil }
        let rate = Int(b[i + 2] >> 2) & 0xF
        let length = Int(b[i + 3] & 3) << 11 | Int(b[i + 4]) << 3 | Int(b[i + 5] >> 5)
        guard rate < rates.count, length > 7 else { return nil }
        return (length, Double((Int(b[i + 6] & 3) + 1) * 1024) / Double(rates[rate]))
    }

    /// Writes only the good frames of `source` to `copy`, which iOS can then read to the end
    public func writeGoodFrames(of source: URL, to copy: URL) throws {
        let data = try Data(contentsOf: source, options: .mappedIfSafe)
        try Data().write(to: copy)
        let handle = try FileHandle(forWritingTo: copy)
        defer { try? handle.close() }
        for run in runs { try handle.write(contentsOf: data[run]) }
    }
}
