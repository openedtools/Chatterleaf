// Cuts 16 kHz mono audio into pieces at pauses, so each piece can be transcribed as soon as the
// speaker stops (plan PI7). Loudness against the room's own noise: the speech model copes with
// silence itself, so the cut only has to land between words, not be exact. When in doubt, sound is
// passed on: a line too many can be deleted, words never written down are gone.

public struct AudioPiece: Equatable, Sendable {
    /// Seconds from the start of the recording
    public let start: Double
    public let samples: [Float]
    public var end: Double { start + Double(samples.count) / Double(PauseSegmenter.sampleRate) }

    public init(start: Double, samples: [Float]) {
        self.start = start
        self.samples = samples
    }
}

public struct PauseSegmenter: Sendable {
    public static let sampleRate = 16_000
    /// 30 ms frames
    static let frame = 480
    /// Silence this long after speech ends a piece
    public var pauseSeconds = 0.6
    /// Pieces shorter than this wait for more speech (unless the recording ends)
    public var minimumSeconds = 1.0
    /// A piece never grows past this, so a long monologue still shows lines
    public var maximumSeconds = 14.0
    /// The first piece comes sooner, so the person soon sees that it works: once there are
    /// `firstSeconds` since the first word a breath ends it, and it never waits past `firstMaximumSeconds`
    public var firstSeconds = 2.5
    public var firstPauseSeconds = 0.2
    public var firstMaximumSeconds = 8.0

    private var buffer: [Float] = []
    private var bufferStart = 0
    private var consumed = 0
    /// The room's own loudness: it drops at once to anything quieter and climbs slowly, doubling in
    /// about ten seconds, so a quiet voice never passes for the room
    private var room: Float = 0.002
    /// The loudest frame of the piece so far, and how it stood out from the room
    private var loudest: Float = 0
    private var stoodOut: Float = 0
    /// Below this is a microphone with nothing in front of it
    static let nothing: Float = 0.0006
    private var silentFrames = 0
    private var heardSpeech = false
    private var firstDone = false
    /// Frames since the first word of the first piece: quiet before it does not count
    private var firstFrames = 0
    private var pending: [Float] = []

    public init() {}

    private static func rms(_ frame: ArraySlice<Float>) -> Float {
        var sum: Float = 0
        for s in frame { sum += s * s }
        return (sum / Float(max(frame.count, 1))).squareRoot()
    }

    /// Adds audio; returns any pieces that are now complete.
    public mutating func push(_ samples: [Float]) -> [AudioPiece] {
        pending += samples
        var out: [AudioPiece] = []
        let frame = Self.frame
        // A read position rather than removing from the front, so an hour-long import stays linear
        var at = 0
        defer { pending.removeFirst(at) }
        while pending.count - at >= frame {
            let chunk = pending[at..<(at + frame)]
            at += frame
            let level = Self.rms(chunk)
            room = level < room ? max(level, 0.0001) : min(room * 1.002, level)
            loudest = max(loudest, level)
            stoodOut = max(stoodOut, level / room)
            let speech = level > max(room * 2.5, Self.nothing * 1.5)
            if speech {
                heardSpeech = true
                silentFrames = 0
            } else {
                silentFrames += 1
            }
            buffer += chunk
            consumed += frame
            let seconds = Double(buffer.count) / Double(Self.sampleRate)
            let silence = Double(silentFrames * frame) / Double(Self.sampleRate)
            let paused = silence >= pauseSeconds
            if heardSpeech && !firstDone { firstFrames += 1 }
            let sinceFirstWord = Double(firstFrames * frame) / Double(Self.sampleRate)
            let first = !firstDone && ((silence >= firstPauseSeconds && sinceFirstWord >= firstSeconds) || sinceFirstWord >= firstMaximumSeconds)
            if heardSpeech && (first || (paused && seconds >= minimumSeconds) || seconds >= maximumSeconds) {
                out.append(cut())
            } else if !heardSpeech && seconds >= maximumSeconds {
                if mayHoldWords { out.append(cut()) } else { drop() }
            }
        }
        return out
    }

    /// The line being spoken, from its `from`th sample on: nothing until a word is heard. It only
    /// grows until the line is cut, so what was read before need not be read again.
    public func openLine(from: Int) -> [Float] {
        heardSpeech && from < buffer.count ? Array(buffer[from...]) : []
    }

    /// Whether anything in the piece rose above the room, though not clearly enough to be speech: a
    /// voice only just over a fan. A steady hum varies by far less.
    private var mayHoldWords: Bool { heardSpeech || (loudest > Self.nothing && stoodOut > 1.7) }

    private mutating func drop() {
        bufferStart = consumed
        buffer = []
        (loudest, stoodOut) = (0, 0)
    }

    private mutating func cut() -> AudioPiece {
        let piece = AudioPiece(start: Double(bufferStart) / Double(Self.sampleRate), samples: buffer)
        bufferStart = consumed
        buffer = []
        heardSpeech = false
        firstDone = true
        silentFrames = 0
        (loudest, stoodOut) = (0, 0)
        return piece
    }

    /// The rest, when the recording stops or pauses.
    public mutating func flush() -> AudioPiece? {
        buffer += pending
        consumed += pending.count
        pending = []
        guard mayHoldWords, !buffer.isEmpty else {
            drop()
            return nil
        }
        return cut()
    }
}
