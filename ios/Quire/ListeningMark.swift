// The app's mark while it listens: its sound wave moves gently, and stays still when the person
// asks iOS for less motion. The drawing is the desktop's (frontend/scripts/brand-mark.mjs).

import SwiftUI

/// A path written as SVG "M", "C" and "Z" with absolute numbers, which is all the mark uses
func svgPath(_ text: String) -> Path {
    var path = Path()
    for part in text.split(whereSeparator: { $0 == "Z" }).joined().replacingOccurrences(of: "C", with: "|C").split(separator: "|") {
        let n = part.dropFirst().split(separator: " ").compactMap { Double($0) }
        if part.first == "M", n.count == 2 { path.move(to: CGPoint(x: n[0], y: n[1])) }
        if part.first == "C", n.count == 6 {
            path.addCurve(to: CGPoint(x: n[4], y: n[5]), control1: CGPoint(x: n[0], y: n[1]), control2: CGPoint(x: n[2], y: n[3]))
        }
    }
    if text.hasSuffix("Z") { path.closeSubpath() }
    return path
}

struct ListeningMark: View {
    let moving: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private static let leaf = svgPath(markLeaf)
    private static let wave = svgPath(markWave)

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 30, paused: !moving || reduceMotion)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            let height = moving && !reduceMotion ? 0.85 + 0.17 * sin(t * 2.4) + 0.06 * sin(t * 5.1) : 1
            Canvas { canvas, size in
                canvas.scaleBy(x: size.width / 456, y: size.height / 456)
                canvas.translateBy(x: -28, y: -22)
                canvas.fill(Self.leaf, with: .color(Theme.accent))
                canvas.blendMode = .destinationOut
                // Taller and flatter around the wave's middle; the line keeps its thickness
                let about = CGAffineTransform(translationX: 0, y: 287).scaledBy(x: 1, y: height).translatedBy(x: 0, y: -287)
                canvas.stroke(Self.wave.applying(about), with: .color(.black), style: StrokeStyle(lineWidth: markWaveWidth, lineCap: .round, lineJoin: .round))
            }
        }
        .accessibilityHidden(true)
    }
}
