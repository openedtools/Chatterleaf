// What Soniox says, put together into lines (desktop plan Q3, `soniox.rs`): final words, the
// current guess after them, and a "<fin>" token that closes each line. No network here.

import Foundation

public struct SonioxLine: Equatable, Sendable {
    public let text: String
    /// Soniox's own speaker number, from 1, or nil
    public let speaker: Int64?
    /// How sure Soniox was of the words, 0 to 1, when it says
    public let sure: Float?
    public init(text: String, speaker: Int64?, sure: Float? = nil) { (self.text, self.speaker, self.sure) = (text, speaker, sure) }
}

public struct SonioxReply: Decodable, Sendable {
    public struct Token: Decodable, Sendable {
        public let text: String
        public let is_final: Bool?
        public let speaker: String?
        public let confidence: Float?
    }
    public let tokens: [Token]?
    public let error_code: Int?
    public let error_type: String?
    public var failed: Bool { error_code != nil || error_type != nil }
}

public struct SonioxTokens: Sendable {
    private var finals: [SonioxReply.Token] = []
    private var guess = ""

    public init() {}

    /// Takes a reply's tokens; returns the lines they closed, in order.
    public mutating func apply(_ tokens: [SonioxReply.Token]) -> [SonioxLine] {
        guess = ""
        var closed: [SonioxLine] = []
        for token in tokens {
            if token.is_final != true {
                guess += token.text
            } else if token.text == "<fin>" {
                closed.append(Self.line(finals))
                finals = []
            } else {
                finals.append(token)
            }
        }
        return closed
    }

    /// The line in progress as it stands
    public var preview: String { (finals.map(\.text).joined() + guess).trimmingCharacters(in: .whitespacesAndNewlines) }

    /// The speaker of a line is the one who said most of it; on a tie, the first to speak.
    static func line(_ tokens: [SonioxReply.Token]) -> SonioxLine {
        var said: [(speaker: String, count: Int)] = []
        for t in tokens {
            guard let s = t.speaker else { continue }
            let n = t.text.trimmingCharacters(in: .whitespacesAndNewlines).count
            if let i = said.firstIndex(where: { $0.speaker == s }) { said[i].count += n } else { said.append((s, n)) }
        }
        var most: (speaker: String, count: Int)?
        for s in said where s.count > (most?.count ?? -1) { most = s }
        let number = most.flatMap { Int64($0.speaker) }.flatMap { $0 >= 1 ? $0 : nil }
        let sure = tokens.compactMap(\.confidence)
        return SonioxLine(text: tokens.map(\.text).joined().trimmingCharacters(in: .whitespacesAndNewlines), speaker: number,
                          sure: sure.isEmpty ? nil : sure.reduce(0, +) / Float(sure.count))
    }
}

/// Samples as the 16-bit little-endian sound Soniox takes.
public func pcm16(_ samples: [Float]) -> Data {
    var out = Data(capacity: samples.count * 2)
    for s in samples {
        let v = UInt16(bitPattern: Int16((max(-1, min(1, s)) * 32_767).rounded()))
        out.append(UInt8(v & 0xff))
        out.append(UInt8(v >> 8))
    }
    return out
}
