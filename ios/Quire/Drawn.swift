// The drawn look (plan PY1 to PY4): a leaf for every meeting, paper hills, a sprig. The shapes are
// the desktop's (frontend/scripts/brand-mark.mjs). All of it is decoration: VoiceOver skips it, and
// it stays still when the person asks for less motion.

import SwiftUI
import VaultKit

extension Theme {
    /// A folder's colour, by the order the folders were made; no folder is the app's own
    static func leaf(_ order: Int?) -> Color {
        guard let order else { return accent }
        return speakers[[2, 1, 3, 7][order % 4]].ink
    }
}

extension VaultStore {
    func leafColor(_ folder: String?) -> Color { Theme.leaf(folderOrder(folder, in: folders)) }
    /// Behind an initial: the app's leaf colour is too light for small letters, so its darker one
    func personColor(_ folder: String?) -> Color { folderOrder(folder, in: folders) == nil ? Theme.accentStrong : leafColor(folder) }
    /// Colour never says it alone (plan PY2)
    func folderName(_ folder: String?) -> String? { folder.flatMap { id in folders.first { $0.id == id }?.name } }
}

/// A meeting's own leaf: the vein is the rhythm of its talk, the colour its folder's
struct MeetingLeaf: View {
    @Environment(VaultStore.self) private var vault
    let meeting: VaultMeeting
    var size: CGFloat = 26

    var body: some View {
        LeafShape(vein: LeafVeins.of(meeting), color: vault.leafColor(vault.home(of: meeting)), size: size)
    }
}

/// Veins already worked out, by transcript: a long list draws each leaf many times
@MainActor
private enum LeafVeins {
    private static var known: [String: Path] = [:]
    private static let plain = svgPath(leafVein(nil))

    static func of(_ meeting: VaultMeeting) -> Path {
        guard let segments = meeting.segments, !segments.isEmpty, let sha = meeting.note.transcript?.sha256 else { return plain }
        if let path = known[sha] { return path }
        let path = svgPath(leafVein(leafRhythm(of: segments)))
        known[sha] = path
        return path
    }
}

struct LeafShape: View {
    var vein: Path = svgPath(markWave)
    let color: Color
    let size: CGFloat
    private static let leaf = svgPath(markLeaf)

    var body: some View {
        Canvas { canvas, box in
            canvas.scaleBy(x: box.width / 456, y: box.height / 456)
            canvas.translateBy(x: -28, y: -22)
            canvas.fill(Self.leaf, with: .color(color))
            canvas.blendMode = .destinationOut
            canvas.stroke(vein, with: .color(.black), style: StrokeStyle(lineWidth: 30, lineCap: .round, lineJoin: .round))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// A sprig in ink, its colour printed a little off the line as on an old plate. It sways.
struct Sprig: View {
    var color: Color = Theme.accent
    var height: CGFloat = 72
    var sways = true
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var leaning = false
    private static let stem = svgPath(sprigStem)
    private static let leaves = sprigLeaves.map(svgPath)

    var body: some View {
        Canvas { canvas, box in
            canvas.scaleBy(x: box.width / 84, y: box.height / 122)
            canvas.translateBy(x: 1, y: 2)
            var print = canvas
            print.translateBy(x: 2.5, y: 2)
            for leaf in Self.leaves { print.fill(leaf, with: .color(color.opacity(0.45))) }
            let ink = StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round)
            canvas.stroke(Self.stem, with: .color(Theme.ink.opacity(0.75)), style: ink)
            for leaf in Self.leaves { canvas.stroke(leaf, with: .color(Theme.ink.opacity(0.75)), style: ink) }
        }
        .frame(width: height * 84 / 122, height: height)
        .rotationEffect(.degrees(sways && !reduceMotion ? (leaning ? 3 : -2.5) : 0), anchor: .bottom)
        .animation(sways && !reduceMotion ? .easeInOut(duration: 4).repeatForever(autoreverses: true) : nil, value: leaning)
        .onAppear { leaning = true }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Paper hills under a low sun, across the top of Home. The front hill is the page itself.
struct PaperHills: View {
    var height: CGFloat = 150

    var body: some View {
        GeometryReader { geo in
            // As wide as the window, but never so narrow that the hills turn into spikes
            let width = max(geo.size.width, height * 2.6)
            ZStack(alignment: .bottomLeading) {
                Theme.accentTint
                Circle().fill(Theme.accent.opacity(0.75)).frame(width: 34, height: 34)
                    .position(x: geo.size.width * 0.72, y: height * 0.36)
                Canvas { canvas, box in
                    canvas.scaleBy(x: box.width / 640, y: box.height / 180)
                    canvas.fill(Self.hills[0], with: .color(Theme.sage.opacity(0.3)))
                    canvas.fill(Self.hills[1], with: .color(Theme.sage.opacity(0.55)))
                }
                .frame(width: width, height: height)
                Sprig(color: Theme.accent, height: height * 0.46).offset(x: geo.size.width * 0.09, y: -height * 0.12)
                Sprig(color: Theme.sage, height: height * 0.3).offset(x: geo.size.width * 0.09 + height * 0.26, y: -height * 0.12)
                Canvas { canvas, box in
                    canvas.scaleBy(x: box.width / 640, y: box.height / 180)
                    canvas.fill(Self.hills[2], with: .color(Theme.paper))
                }
                .frame(width: width, height: height)
            }
            .frame(width: geo.size.width, height: height, alignment: .bottomLeading)
            .clipped()
        }
        .frame(height: height)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private static let hills = paperHills.map(svgPath)
}

/// A line drawn by hand under a title
struct DrawnLine: View {
    var width: CGFloat = 96
    private static let line = svgPath(drawnUnderline)
    var body: some View {
        Canvas { canvas, box in
            canvas.scaleBy(x: box.width / 160, y: box.height / 12)
            canvas.stroke(Self.line, with: .color(Theme.accent.opacity(0.8)), style: StrokeStyle(lineWidth: 2.4, lineCap: .round))
        }
        .frame(width: width, height: width * 12 / 160)
        .accessibilityHidden(true)
    }
}

/// An empty screen: a sprig, what is missing, and how to change that
struct EmptyPage: View {
    let title: String
    let detail: String
    var body: some View {
        VStack(spacing: 10) {
            Sprig(height: 84).padding(.bottom, 6)
            Text(title).font(.serif(.title3).weight(.semibold)).foregroundStyle(Theme.ink)
            Text(detail).font(.subheadline).foregroundStyle(Theme.inkMuted).multilineTextAlignment(.center)
        }
        .padding(32)
        .frame(maxWidth: 420)
        .accessibilityElement(children: .combine)
    }
}
