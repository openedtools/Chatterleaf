// The recording screen in the same cut paper as Home (plan PAD10): torn bands that rise and fall
// with the voice, quiet paper buttons, the newest lines on small torn notes, and a vine that grows
// along the foot as the meeting goes on. Everything that moves steps at 12 frames a second.

import SwiftUI
import VaultKit

/// Torn paper bands that rise and fall with the voice; flat and still while paused
struct VoiceBands: View {
    /// The microphone's level, as the recorder gives it
    var level: Float
    /// Recording (moving) or paused (lying flat)
    var moving: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private struct Band {
        let base: Double, gain: Double, cycles: Double, phase: Double, drift: Double
        let color: Color
    }

    private static let bands: [Band] = [
        Band(base: 0.30, gain: 0.75, cycles: 1.6, phase: 0.4, drift: 0.09, color: Theme.sage.opacity(0.75)),
        Band(base: 0.44, gain: 1.0, cycles: 2.0, phase: 2.2, drift: -0.11, color: Theme.accentTint),
        Band(base: 0.58, gain: 0.9, cycles: 1.4, phase: 4.1, drift: 0.07, color: Theme.accent.opacity(0.45)),
        Band(base: 0.72, gain: 0.65, cycles: 1.8, phase: 1.3, drift: -0.08, color: Theme.accent.opacity(0.75)),
    ]

    var body: some View {
        TimelineView(.animation(minimumInterval: StopMotion.frame, paused: !moving || reduceMotion)) { context in
            // Whole frames only, so the paper steps instead of gliding
            let frame = floor(context.date.timeIntervalSinceReferenceDate / StopMotion.frame)
            let loud = moving ? Double(min(max(level, 0) * 4, 1)) : 0
            ZStack {
                ForEach(Self.bands.indices, id: \.self) { i in
                    let band = Self.bands[i]
                    let shift = moving && !reduceMotion ? frame.truncatingRemainder(dividingBy: 10_000) * band.drift : 0
                    let sheet = TornWave(base: band.base, amplitude: 2.5 + 24 * loud * band.gain, cycles: band.cycles, phase: band.phase + shift, seed: band.phase)
                    sheet.fill(band.color).background(sheet.fill(Theme.paper))
                        .shadow(color: paperShadow.opacity(0.14), radius: 3, y: -1.5)
                }
                // The page's own paper closes the bands off below, with a torn edge rather than a cut
                TornWave(base: 0.9, amplitude: 2, cycles: 2.6, phase: 0.8)
                    .fill(Theme.paper)
                    .shadow(color: paperShadow.opacity(0.12), radius: 3, y: -1.5)
            }
        }
        .overlay(PaperGrain().opacity(0.5))
        .clipped()
        .accessibilityHidden(true)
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

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(clock(line.start)).font(.caption.monospacedDigit()).foregroundStyle(Theme.inkMuted)
            Text(line.text).foregroundStyle(Theme.ink).fixedSize(horizontal: false, vertical: true)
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
