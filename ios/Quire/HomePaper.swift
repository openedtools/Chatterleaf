// Home's paper scene (plan PAD2, PAD3; the owner chose the layered paper concept, 2026-12-19):
// torn paper layers like sound waves under a low paper sun, and the app's leaf, its vein a line of
// sound, as the record button. When the app opens the layers settle into place one after another and
// the vein draws itself, at 12 frames a second like stop motion (the owner: "it will look cuter");
// then everything is still. Reduce Motion: already settled.

import SwiftUI
import UIKit

/// Paper casts a dark shadow in light and dark mode alike (Theme.ink turns pale in dark mode)
let paperShadow = Color.black

/// The layers, back to front. Colours come from the theme, so dark mode follows.
private struct PaperLayer {
    let base: Double      // where the edge sits, as a share of the band's height
    let amplitude: Double // in points
    let cycles: Double
    let phase: Double
    let color: Color
}

private let paperLayers: [PaperLayer] = [
    PaperLayer(base: 0.24, amplitude: 13, cycles: 1.15, phase: 0.4, color: Theme.sage.opacity(0.42)),
    PaperLayer(base: 0.36, amplitude: 15, cycles: 0.9, phase: 2.1, color: Theme.accentTint),
    PaperLayer(base: 0.47, amplitude: 17, cycles: 1.35, phase: 4.0, color: Theme.accent.opacity(0.36)),
    PaperLayer(base: 0.59, amplitude: 14, cycles: 1.05, phase: 1.2, color: Theme.surface),
    PaperLayer(base: 0.70, amplitude: 16, cycles: 1.3, phase: 3.3, color: Theme.accent.opacity(0.55)),
    PaperLayer(base: 0.80, amplitude: 12, cycles: 0.85, phase: 5.1, color: Theme.accent.opacity(0.74)),
    // The page itself, so the scene ends in a torn edge rather than a straight line
    PaperLayer(base: 0.93, amplitude: 7, cycles: 1.0, phase: 0.9, color: Theme.paper),
]

/// One sheet of paper: a soft wave with a slightly torn edge, filled to the bottom.
struct TornWave: Shape {
    var base: Double
    var amplitude: Double
    var cycles: Double
    var phase: Double
    /// Fixes the torn unevenness when the wave moves, so only its swell changes (the voice bands)
    var seed: Double? = nil

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let step = 2.0
        var x = 0.0
        while x <= rect.width + step {
            let u = x / max(rect.width, 1) * 2 * .pi * cycles + phase
            let wave = 0.75 * sin(u) + 0.25 * sin(2.4 * u + 1.3)
            // A torn edge: small, fixed unevenness, the same on every redraw
            let tear = (TornWave.hash(x * 0.37 + (seed ?? phase) * 11) - 0.5) * 1.6
            let y = rect.height * base + amplitude * wave + tear
            if x == 0 { path.move(to: CGPoint(x: x, y: y)) } else { path.addLine(to: CGPoint(x: x, y: y)) }
            x += step
        }
        // Past the bottom, so no edge or shadow shows where the scene ends
        path.addLine(to: CGPoint(x: rect.width + step, y: rect.height + 60))
        path.addLine(to: CGPoint(x: 0, y: rect.height + 60))
        path.closeSubpath()
        return path
    }

    private static func hash(_ v: Double) -> Double {
        let s = sin(v * 12.9898) * 43758.5453
        return s - floor(s)
    }
}

/// Fine paper grain, made once.
struct PaperGrain: View {
    /// Black specks of varying strength, made from one buffer of bytes (quick, once)
    private static let tile: UIImage = {
        let size = 96
        var bytes = [UInt8](repeating: 0, count: size * size * 4)
        var seed: UInt64 = 0x9E3779B97F4A7C15
        for i in 0..<(size * size) {
            seed = seed &* 6364136223846793005 &+ 1442695040888963407
            let v = Double(seed >> 33) / Double(1 << 31)
            // Premultiplied black: colour bytes stay 0, only the alpha varies
            bytes[i * 4 + 3] = UInt8(255 * (0.015 + 0.035 * v))
        }
        let image = bytes.withUnsafeMutableBytes { buffer -> CGImage? in
            CGContext(data: buffer.baseAddress, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
                      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)?.makeImage()
        }
        return image.map { UIImage(cgImage: $0) } ?? UIImage()
    }()

    var body: some View {
        Image(uiImage: Self.tile).resizable(resizingMode: .tile).allowsHitTesting(false).accessibilityHidden(true)
    }
}

/// The opening's clock: 12 frames a second, like stop motion, then it stops (plan PAD2)
enum StopMotion {
    static let frame = 1.0 / 12
    /// How long the whole opening takes
    static let length = 1.8

    /// 0 to 1 for a piece that starts `delay` seconds in and takes `duration`, eased to rest
    static func progress(_ t: Double, delay: Double, duration: Double) -> Double {
        let x = min(max((t - delay) / duration, 0), 1)
        return 1 - pow(1 - x, 3)
    }
}

/// Gives its content the seconds since the opening began, on the 12 frame clock; a large number
/// once it is over, after the first seconds of the app, or with Reduce Motion
struct StopMotionClock<Content: View>: View {
    /// How long this piece moves; the leaf's paper rings run a little past the opening
    var length = StopMotion.length
    @ViewBuilder var content: (Double) -> Content
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var start = Date()
    @State private var over = Date().timeIntervalSince(appStarted) > 3

    var body: some View {
        TimelineView(.animation(minimumInterval: StopMotion.frame, paused: over || reduceMotion)) { context in
            content(over || reduceMotion ? 100 : context.date.timeIntervalSince(start))
        }
        .task {
            guard !over else { return }
            try? await Task.sleep(for: .seconds(length))
            over = true
        }
    }
}

/// The paper scene. `leaf` sits in the middle of the layers when given.
struct PaperBand<Leaf: View>: View {
    var height: CGFloat = 300
    @ViewBuilder var leaf: Leaf

    var body: some View {
        GeometryReader { geo in
            StopMotionClock { t in
                ZStack(alignment: .topLeading) {
                    let sun = StopMotion.progress(t, delay: 0.35, duration: 0.6)
                    Circle().fill(Theme.accent.opacity(0.42))
                        .frame(width: 74, height: 74)
                        .position(x: geo.size.width * 0.8, y: height * (0.34 - 0.14 * sun))
                        .opacity(sun > 0 ? 1 : 0)
                    ForEach(paperLayers.indices, id: \.self) { i in
                        let layer = paperLayers[i]
                        let sheet = sheetShape(layer)
                        let p = StopMotion.progress(t, delay: Double(i) * 0.08, duration: 0.45)
                        // Each sheet is solid: its colour over the page's paper, so nothing shows through
                        sheet.fill(layer.color).background(sheet.fill(Theme.paper))
                            .shadow(color: paperShadow.opacity(0.14), radius: 3, y: -1.5)
                            .offset(y: (1 - p) * (26 + CGFloat(i) * 6))
                            .opacity(p > 0 ? 1 : 0)
                    }
                    // More grain on the coloured sheets than on the page around them
                    PaperGrain()
                        .mask {
                            ZStack {
                                sheetShape(paperLayers[0]).fill(.black)
                                sheetShape(paperLayers[paperLayers.count - 1]).fill(.black).blendMode(.destinationOut)
                            }
                            .compositingGroup()
                        }
                        .opacity(t > 0.5 ? 1 : 0)
                    // The last sheet is the page: the same faint grain as the page below it
                    PaperGrain().opacity(0.45)
                        .mask(sheetShape(paperLayers[paperLayers.count - 1]).fill(.black))
                    leaf.position(x: geo.size.width / 2, y: height * 0.52)
                }
            }
        }
        .frame(height: height)
        // Cut at the scene's bottom, so the page below has no edge or shadow
        .clipped()
    }

    private func sheetShape(_ layer: PaperLayer) -> TornWave {
        TornWave(base: layer.base, amplitude: layer.amplitude, cycles: layer.cycles, phase: layer.phase)
    }
}

/// The app's leaf in cut paper: it drops onto the paper, then its vein, a line of sound, draws itself.
struct RecordLeaf: View {
    var size: CGFloat = 150

    var body: some View {
        StopMotionClock(length: 2.7) { t in
            let land = StopMotion.progress(t, delay: 0.55, duration: 0.35)
            let vein = StopMotion.progress(t, delay: 0.85, duration: 0.7)
            ZStack {
                // Three discs of cut paper ripple a little way out from behind the leaf once it has
                // landed, like concept 4: the first nearly solid, each further one fainter, then
                // they tuck back behind it. The leaf says "press me" once (plan PAD9).
                ForEach(0..<3, id: \.self) { i in
                    let d = Double(i)
                    let grow = StopMotion.progress(t, delay: 1.3 + 0.16 * d, duration: 0.45)
                    let tuck = StopMotion.progress(t, delay: 2.15 + 0.08 * (2 - d), duration: 0.35)
                    let out = grow * (1 - tuck)
                    TornCircle(seed: d * 3.1)
                        .fill(Theme.paper)
                        .overlay(PaperGrain().opacity(0.6).mask(TornCircle(seed: d * 3.1)))
                        .shadow(color: paperShadow.opacity(0.16), radius: 3, y: 2)
                        .frame(width: size, height: size)
                        .scaleEffect(0.7 + [0.42, 0.62, 0.82][i] * out)
                        .opacity(grow > 0 && tuck < 1 ? [0.95, 0.7, 0.45][i] : 0)
                        .zIndex(-d)
                        .allowsHitTesting(false)
                }
                LeafOutline().fill(Theme.accent)
                    .overlay(PaperGrain().opacity(0.7).mask(LeafOutline()))
                    .overlay(LeafOutline().stroke(Color.white.opacity(0.22), lineWidth: 1.2))
                    .shadow(color: paperShadow.opacity(0.28), radius: 4 + 6 * land, x: 2, y: 2 + 5 * land)
                LeafVein().trim(from: 0, to: vein)
                    .stroke(Theme.paper, style: StrokeStyle(lineWidth: size * 26 / 456, lineCap: .round, lineJoin: .round))
            }
            .scaleEffect(1.12 - 0.12 * land)
            .opacity(land > 0 ? 1 : 0)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// A disc cut from paper by hand: round, with a slightly uneven, torn rim
struct TornCircle: Shape {
    var seed: Double = 0

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let c = CGPoint(x: rect.midX, y: rect.midY)
        let r = min(rect.width, rect.height) / 2
        let steps = 180
        for k in 0...steps {
            let a = Double(k) / Double(steps) * 2 * .pi
            // A gentle wobble plus fine fibres, fixed so the rim is the same on every frame
            let wobble = 0.014 * sin(3 * a + seed) + 0.01 * sin(7 * a + seed * 2)
            let fibre = (TornCircle.hash(Double(k) * 0.71 + seed) - 0.5) * 0.02
            let rr = r * (1 + wobble + fibre)
            let p = CGPoint(x: c.x + rr * cos(a), y: c.y + rr * sin(a))
            if k == 0 { path.move(to: p) } else { path.addLine(to: p) }
        }
        path.closeSubpath()
        return path
    }

    private static func hash(_ v: Double) -> Double {
        let s = sin(v * 12.9898) * 43758.5453
        return s - floor(s)
    }
}

/// The leaf and its vein, in the same frame as LeafShape (drawn in a 456 point square)
private func markTransform(_ rect: CGRect) -> CGAffineTransform {
    CGAffineTransform(translationX: -28, y: -22)
        .concatenating(CGAffineTransform(scaleX: rect.width / 456, y: rect.height / 456))
        .concatenating(CGAffineTransform(translationX: rect.minX, y: rect.minY))
}

struct LeafOutline: Shape {
    private static let leaf = svgPath(markLeaf)
    func path(in rect: CGRect) -> Path { Self.leaf.applying(markTransform(rect)) }
}

struct LeafVein: Shape {
    private static let vein = svgPath(markWave)
    func path(in rect: CGRect) -> Path { Self.vein.applying(markTransform(rect)) }
}

// MARK: Other pages in the same paper (plan PAD5): quieter than Home, so lists stay easy to read

/// A short strip of pale torn paper behind a page's title
struct PaperStrip: View {
    var height: CGFloat = 190
    private static let layers: [PaperLayer] = [
        PaperLayer(base: 0.55, amplitude: 9, cycles: 1.1, phase: 0.7, color: Theme.sage.opacity(0.22)),
        PaperLayer(base: 0.72, amplitude: 10, cycles: 0.85, phase: 2.6, color: Theme.accentTint.opacity(0.8)),
        PaperLayer(base: 0.9, amplitude: 6, cycles: 1.0, phase: 4.4, color: Theme.paper),
    ]

    var body: some View {
        ZStack {
            ForEach(Self.layers.indices, id: \.self) { i in
                let l = Self.layers[i]
                TornWave(base: l.base, amplitude: l.amplitude, cycles: l.cycles, phase: l.phase)
                    .fill(l.color)
                    .shadow(color: paperShadow.opacity(0.08), radius: 2, y: -1)
            }
        }
        .frame(height: height)
        .clipped()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Home's title and date, pinned at the top on the page's own paper (plan PAD8). As the page
/// scrolls the title shrinks, the date folds away and a torn edge shows the page passing under.
struct HomeHeader: View {
    /// 0 at rest, 1 once scrolled far enough
    var shrink: CGFloat
    /// The title's full height, so the header gives back the room the shrunk title no longer uses
    @State private var titleHeight: CGFloat = 0
    @State private var dateHeight: CGFloat = 0

    var body: some View {
        VStack(spacing: 6 * (1 - shrink)) {
            Text("Record & Transcribe").font(.serif(.largeTitle)).foregroundStyle(Theme.ink)
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { titleHeight = $0 }
                .scaleEffect(1 - 0.38 * shrink)
                .frame(height: titleHeight > 0 ? titleHeight * (1 - 0.38 * shrink) : nil)
                .accessibilityAddTraits(.isHeader)
            Text(Date.now.formatted(.dateTime.weekday(.wide).day().month(.wide))).font(.subheadline).foregroundStyle(Theme.inkMuted)
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { dateHeight = $0 }
                .opacity(Double(1 - shrink * 1.6))
                .frame(height: dateHeight > 0 ? dateHeight * (1 - shrink) : nil, alignment: .top)
                .clipped()
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24)
        .padding(.top, 8 - 6 * shrink)
        .padding(.bottom, 4 + 6 * shrink)
        .background {
            ZStack(alignment: .bottom) {
                Theme.paper
                PaperGrain().opacity(0.45)
            }
            .ignoresSafeArea(edges: .top)
            // A torn edge below, with a soft shadow, once something passes under it
            .overlay(alignment: .bottom) {
                // TornWave fills below its edge; turned over, the paper is above it. Only a thin
                // strip is kept, grained like the rest, so it adds no edge of its own higher up.
                let edge = TornWave(base: 0.5, amplitude: 2.5, cycles: 3.2, phase: 1.7)
                edge.fill(Theme.paper)
                    .overlay(PaperGrain().opacity(0.45).mask(edge))
                    .scaleEffect(x: 1, y: -1)
                    .frame(height: 12)
                    .clipped()
                    .offset(y: 6)
                    .shadow(color: paperShadow.opacity(0.18 * Double(shrink)), radius: 3, y: 2)
                    .opacity(shrink > 0 ? 1 : 0)
            }
        }
    }
}

/// The page under a list or form: paper, faint grain, and a pale torn strip behind the title
struct PaperPage: ViewModifier {
    /// The strip behind the title; off where the page sits under someone else's header
    var strip = true
    /// How far the list has scrolled: the strip fades as the rows pass over it
    @State private var scrolled: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(.hidden)
            // Only while the strip fades: past 90 points the value stops changing, so nothing redraws
            .onScrollGeometryChange(for: CGFloat.self) { strip ? min(max($0.contentOffset.y + $0.contentInsets.top, 0), 90) : 0 } action: { _, y in scrolled = y }
            .background(alignment: .top) {
                if strip { PaperStrip().ignoresSafeArea(edges: .top).opacity(Double(max(0, 1 - scrolled / 90))) }
            }
            .background { PaperGrain().opacity(0.45).ignoresSafeArea() }
            .background(Theme.paper.ignoresSafeArea())
    }
}

extension View {
    func paperPage(strip: Bool = true) -> some View { modifier(PaperPage(strip: strip)) }

    /// The page's large title in the app's serif, like Home's, over the paper strip; the bar
    /// behind it stays clear so the paper shows through when the list scrolls
    func paperTitle(_ title: String) -> some View {
        navigationTitle(title)
            .toolbar {
                ToolbarItem(placement: .largeTitle) {
                    Text(title).font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                }
            }
            .toolbarBackground(.hidden, for: .navigationBar)
    }

    /// A plain row on paper: no box, a fine line between rows
    func paperRow() -> some View {
        listRowBackground(Color.clear).listRowSeparatorTint(Theme.line)
    }
}

/// A small, still scrap of the paper scene for an empty page, its edges fading into the page
struct PaperScrap: View {
    var body: some View {
        PaperBand(height: 120) { LeafOutline().fill(Theme.accent).frame(width: 48, height: 48).shadow(color: paperShadow.opacity(0.2), radius: 4, y: 3) }
            .frame(width: 240)
            .mask(RadialGradient(colors: [.black, .black, .clear], center: .center, startRadius: 10, endRadius: 125))
            .accessibilityHidden(true)
    }
}
