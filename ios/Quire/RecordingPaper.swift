// The recording screen in the same cut paper as Home (plan PAD10): a line into the leaf that
// waves only when someone speaks, quiet paper buttons, the newest lines on small torn notes, and a vine that grows
// along the foot as the meeting goes on. Everything that moves steps at 12 frames a second.

import RecordingKit
import SwiftUI
import VaultKit

/// A quiet line that runs into the leaf in the middle. It stays flat while the room is quiet and
/// waves inside the leaf only while someone speaks, like the mark, so it shows at a glance that the microphone
/// hears you; paused, it lies flat. Inside the leaf the line turns to paper, like the mark's own wave.
struct LeafLine: View {
    /// How much someone is speaking, 0 to 1, from the recorder
    var voice: Float
    /// Recording, rather than paused or stopped
    var moving: Bool
    var leafSize: CGFloat = 100
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let loud = moving ? CGFloat(voice) : 0
        TimelineView(.animation(minimumInterval: StopMotion.frame, paused: loud == 0)) { context in
            // Whole frames only, so the line steps like stop motion instead of gliding
            let frame = floor(context.date.timeIntervalSinceReferenceDate / StopMotion.frame)
            let phase = reduceMotion ? 0 : frame.truncatingRemainder(dividingBy: 1_000) * 1.3
            // The wave stays inside the leaf, like the mark's own wave: the leaf is the one that chatters.
            // As tall as the mark's wave at full voice; ordinary talk reaches most of it (square root)
            let amplitude = leafSize * 0.27 * CGFloat(sqrt(Double(loud)))
            ZStack {
                Canvas { ctx, size in
                    let line = Self.line(width: size.width, mid: size.height / 2, center: size.width / 2, amplitude: amplitude, spread: leafSize * 0.22, phase: phase)
                    ctx.stroke(line, with: .color(Theme.sage), style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
                }
                // The leaf is torn from coloured paper, like Home's (owner, 2026-12-20)
                PaperLeaf(size: leafSize)
                // Inside the leaf the line turns to paper, like the mark's own wave
                Canvas { ctx, size in
                    let mid = size.height / 2, center = size.width / 2
                    let line = Self.line(width: size.width, mid: mid, center: center, amplitude: amplitude, spread: leafSize * 0.22, phase: phase)
                    ctx.clip(to: TornLeafShape(tear: leafSize < 60 ? 2.5 : 4).path(in: CGRect(x: center - leafSize / 2, y: mid - leafSize / 2, width: leafSize, height: leafSize)))
                    ctx.stroke(line, with: .color(Theme.paper), style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
                }
            }
        }
        .accessibilityHidden(true)
    }

    /// Flat outside the leaf; inside it the line rises and falls with the voice
    static func line(width: CGFloat, mid: CGFloat, center: CGFloat, amplitude: CGFloat, spread: CGFloat, phase: Double) -> Path {
        var path = Path()
        var x: CGFloat = 0
        while x <= width {
            let d = (x - center) / spread
            let swell = amplitude * CGFloat(exp(-Double(d * d)))
            let y = mid + swell * CGFloat(sin(Double(x) / 6.5 + phase) * (0.7 + 0.3 * sin(Double(x) / 17 - phase * 0.6)))
            if x == 0 { path.move(to: CGPoint(x: x, y: y)) } else { path.addLine(to: CGPoint(x: x, y: y)) }
            x += 2
        }
        return path
    }
}

/// A slip of paper with a slightly uneven, torn rim, for buttons and notes
struct TornSlip: Shape {
    var seed: Double = 0

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let step: CGFloat = 3
        let r: CGFloat = 6
        func jitter(_ v: Double) -> CGFloat { CGFloat((TornSlip.hash(v + seed) - 0.5) * 1.6) }
        // Along the four sides, each point nudged a little in or out
        var points: [CGPoint] = []
        var x = rect.minX + r
        while x < rect.maxX - r { points.append(CGPoint(x: x, y: rect.minY + jitter(Double(x) * 0.31))); x += step }
        var y = rect.minY + r
        while y < rect.maxY - r { points.append(CGPoint(x: rect.maxX + jitter(Double(y) * 0.47 + 7), y: y)); y += step }
        x = rect.maxX - r
        while x > rect.minX + r { points.append(CGPoint(x: x, y: rect.maxY + jitter(Double(x) * 0.29 + 13))); x -= step }
        y = rect.maxY - r
        while y > rect.minY + r { points.append(CGPoint(x: rect.minX + jitter(Double(y) * 0.41 + 19), y: y)); y -= step }
        guard let first = points.first else { return Path(rect) }
        path.move(to: first)
        for p in points.dropFirst() { path.addLine(to: p) }
        path.closeSubpath()
        return path
    }

    private static func hash(_ v: Double) -> Double {
        let s = sin(v * 12.9898) * 43758.5453
        return s - floor(s)
    }
}

/// Pause, Resume and Stop: quiet cut-paper buttons that give under the finger
struct PaperButtonStyle: ButtonStyle {
    /// Stop is terracotta; the others are pale paper
    var filled = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.medium))
            .foregroundStyle(filled ? Theme.onAccent : Theme.ink)
            .padding(.horizontal, 20).frame(minHeight: 48)
            .background {
                TornSlip(seed: filled ? 5 : 1).fill(filled ? Theme.accentStrong : Theme.surface)
                    .overlay(PaperGrain().opacity(0.55).mask(TornSlip(seed: filled ? 5 : 1)))
                    .shadow(color: paperShadow.opacity(configuration.isPressed ? 0.08 : 0.18), radius: configuration.isPressed ? 1.5 : 3, y: configuration.isPressed ? 1 : 2.5)
            }
            .scaleEffect(configuration.isPressed ? 0.96 : 1)
            .opacity(enabled ? 1 : 0.5)
            .animation(.spring(duration: 0.25, bounce: 0.3), value: configuration.isPressed)
            .sensoryFeedback(.impact(weight: .light), trigger: configuration.isPressed) { _, pressed in pressed }
            .contentShape(.rect)
    }
}

/// One of the newest lines of the transcript, on a small torn note
struct PaperNote: View {
    let line: Segment
    let index: Int
    var bookmarks: [Double] = []
    var sure: Float?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(clock(line.start)).font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
            LineWords(text: line.text, sure: sure).foregroundStyle(Theme.ink).fixedSize(horizontal: false, vertical: true)
            BookmarkMarks(times: bookmarks)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 14).padding(.vertical, 11)
        .background {
            TornSlip(seed: Double(index % 7) * 2.3).fill(Theme.surface)
                .overlay(PaperGrain().opacity(0.5).mask(TornSlip(seed: Double(index % 7) * 2.3)))
                .shadow(color: paperShadow.opacity(0.12), radius: 2.5, y: 2)
        }
        // A little askew, as notes laid down by hand are
        .rotationEffect(.degrees(index.isMultiple(of: 2) ? -0.5 : 0.4))
        .accessibilityElement(children: .combine)
    }
}

let showUnsureKey = "showConfidenceIndicator"

/// A live line's words, with a small question mark after them when the model was unsure
struct LineWords: View {
    let text: String
    let sure: Float?
    @AppStorage(showUnsureKey) private var show = true

    var body: some View {
        if show, let unsure = Unsure(sure) {
            let mark = Text(Image(systemName: unsure == .very ? "questionmark.circle.fill" : "questionmark.circle"))
                .font(.footnote).foregroundStyle(unsure == .very ? Theme.accentStrong : Theme.warning)
            Text("\(text) \(mark)").accessibilityLabel("\(text) \(unsure.words).")
        } else {
            Text(text)
        }
    }
}

/// A thin vine along the foot of the screen that grows as the meeting goes on: a leaf a minute,
/// closer together for long meetings. It stops while paused, since the time stops.
struct GrowingVine: View {
    /// Seconds recorded so far
    var seconds: Double

    var body: some View {
        Canvas { context, size in
            let inset: CGFloat = 6
            let width = size.width - inset * 2
            // The width holds 15 minutes; a longer meeting is drawn closer together
            let span = max(15 * 60, seconds)
            // At most 14 leaves across, so they never crowd
            let every = 60 * max(1, ceil(span / 60 / 14))
            let grown = width * CGFloat(min(seconds / span, 1))
            let mid = size.height * 0.62
            func stemY(_ x: CGFloat) -> CGFloat { mid + 2.5 * sin(x / 26) }

            var stem = Path()
            stem.move(to: CGPoint(x: inset, y: stemY(0)))
            var x: CGFloat = 0
            while x < grown { x = min(x + 3, grown); stem.addLine(to: CGPoint(x: inset + x, y: stemY(x))) }
            context.stroke(stem, with: .color(Theme.sage), style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))

            let leafSize: CGFloat = 18
            var k = 1.0
            while k * every <= seconds {
                let at = width * CGFloat(k * every / span)
                let up = Int(k).isMultiple(of: 2)
                let leaf = LeafOutline().path(in: CGRect(x: 0, y: 0, width: leafSize, height: leafSize))
                var place = CGAffineTransform(translationX: inset + at, y: stemY(at))
                place = place.rotated(by: up ? -0.9 : 0.35)
                place = place.translatedBy(x: -leafSize * 0.15, y: -leafSize * 0.85)
                context.fill(leaf.applying(place), with: .color(Theme.sage.opacity(up ? 0.95 : 0.75)))
                k += 1
            }
            // A small bud at the growing tip
            if grown > 1 {
                context.fill(Path(ellipseIn: CGRect(x: inset + grown - 2.5, y: stemY(grown) - 2.5, width: 5, height: 5)), with: .color(Theme.sage))
            }
        }
        .frame(height: 34)
        .accessibilityHidden(true)
    }
}
