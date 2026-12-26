// The app's leaf cut from coloured paper by hand (owner, 2026-12-20): a torn rim where the paper's
// pale core shows through, fibres and an uneven tone in the colour, fine grain, and a soft shadow,
// so the leaf itself is paper like the scene around it. Used on Home and on the recording screen.

import SwiftUI

/// The leaf's outline as torn paper: the mark's leaf, its rim nudged in and out a little by a fixed
/// pattern, so the tear is the same on every frame. `grow` pushes the whole rim out (for the pale core).
struct TornLeafShape: Shape {
    var seed: Double = 0
    /// How rough the tear is, in the 456 point frame of the mark
    var tear: Double = 4
    var grow: Double = 0

    func path(in rect: CGRect) -> Path {
        let points = TornLeaf.outline(seed: seed, tear: tear, grow: grow)
        var path = Path()
        path.addLines(points)
        path.closeSubpath()
        return path.applying(markTransform(rect))
    }
}

enum TornLeaf {
    /// Points every 3 units along the mark's leaf, with the outward direction at each
    private static let rim: [(point: CGPoint, out: CGVector)] = {
        let leaf = svgPath(markLeaf)
        var line: [CGPoint] = []
        var current = CGPoint.zero
        func add(_ p: CGPoint) { line.append(p); current = p }
        leaf.forEach { element in
            switch element {
            case .move(let p): add(p)
            case .line(let p): add(p)
            case .quadCurve(let p, let c):
                let a = current
                for k in 1...12 {
                    let t = CGFloat(k) / 12, u = 1 - t
                    add(CGPoint(x: u * u * a.x + 2 * u * t * c.x + t * t * p.x, y: u * u * a.y + 2 * u * t * c.y + t * t * p.y))
                }
            case .curve(let p, let c1, let c2):
                let a = current
                for k in 1...16 {
                    let t = CGFloat(k) / 16, u = 1 - t
                    let x = u * u * u * a.x + 3 * u * u * t * c1.x + 3 * u * t * t * c2.x + t * t * t * p.x
                    let y = u * u * u * a.y + 3 * u * u * t * c1.y + 3 * u * t * t * c2.y + t * t * t * p.y
                    add(CGPoint(x: x, y: y))
                }
            case .closeSubpath: break
            }
        }
        // Even spacing, so the tear's fibres are the same size all the way round
        var even: [CGPoint] = []
        guard var last = line.first else { return [] }
        even.append(last)
        var carry: CGFloat = 0
        for p in line.dropFirst() + [line[0]] {
            var dx = p.x - last.x, dy = p.y - last.y
            var length = hypot(dx, dy)
            while carry + length >= 3 {
                let step = 3 - carry
                let q = CGPoint(x: last.x + dx * step / length, y: last.y + dy * step / length)
                even.append(q)
                last = q; dx = p.x - last.x; dy = p.y - last.y; length = hypot(dx, dy); carry = 0
            }
            carry += length
            last = p
        }
        let n = even.count
        return even.indices.map { i in
            let before = even[(i - 1 + n) % n], after = even[(i + 1) % n]
            var normal = CGVector(dx: after.y - before.y, dy: before.x - after.x)
            let size = max(hypot(normal.dx, normal.dy), 0.0001)
            normal = CGVector(dx: normal.dx / size, dy: normal.dy / size)
            // Point it out of the leaf
            if leaf.contains(CGPoint(x: even[i].x + normal.dx * 2, y: even[i].y + normal.dy * 2)) {
                normal = CGVector(dx: -normal.dx, dy: -normal.dy)
            }
            return (even[i], normal)
        }
    }()

    nonisolated(unsafe) private static var cache: [String: [CGPoint]] = [:] // guarded by lock
    private static let lock = NSLock()

    static func outline(seed: Double, tear: Double, grow: Double) -> [CGPoint] {
        let key = "\(seed)|\(tear)|\(grow)"
        lock.lock(); defer { lock.unlock() }
        if let done = cache[key] { return done }
        let points = rim.enumerated().map { i, r -> CGPoint in
            let k = Double(i)
            // A slow wander, as scissors and fingers never follow a line, plus fine torn fibres
            let wander = 0.55 * sin(k * 0.071 + seed) + 0.3 * sin(k * 0.19 + seed * 2.3)
            let fibre = (hash(k * 0.91 + seed * 7) - 0.5) * 0.75
            // The pale core shows unevenly: wide where the paper tore at a slant, almost none elsewhere
            let core = grow * (1 + 0.8 * sin(k * 0.043 + seed * 1.7) + 0.25 * sin(k * 0.13 + seed))
            let d = CGFloat(core + tear * (wander + fibre))
            return CGPoint(x: r.point.x + r.out.dx * d, y: r.point.y + r.out.dy * d)
        }
        cache[key] = points
        return points
    }

    private static func hash(_ v: Double) -> Double {
        let s = sin(v * 12.9898) * 43758.5453
        return s - floor(s)
    }
}

/// Light streaks and darker flecks, like the fibres in coloured craft paper; made once
struct PaperFibres: View {
    private static let tile: UIImage = {
        let size: CGFloat = 160
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: size, height: size))
        return renderer.image { context in
            let ctx = context.cgContext
            var seed: UInt64 = 0x2545F4914F6CDD1D
            func next() -> CGFloat {
                seed = seed &* 6364136223846793005 &+ 1442695040888963407
                return CGFloat(seed >> 33) / CGFloat(1 << 31)
            }
            ctx.setLineCap(.round)
            // Pale fibres: short, gently bent, lying in every direction
            for _ in 0..<140 {
                let x = next() * size, y = next() * size
                let angle = next() * .pi * 2, length = 4 + next() * 12
                let bend = (next() - 0.5) * 6
                ctx.setStrokeColor(UIColor.white.withAlphaComponent(0.04 + 0.08 * next()).cgColor)
                ctx.setLineWidth(0.4 + next() * 0.7)
                ctx.move(to: CGPoint(x: x, y: y))
                ctx.addQuadCurve(to: CGPoint(x: x + cos(angle) * length, y: y + sin(angle) * length),
                                 control: CGPoint(x: x + cos(angle) * length / 2 - sin(angle) * bend,
                                                  y: y + sin(angle) * length / 2 + cos(angle) * bend))
                ctx.strokePath()
            }
            // Darker flecks
            for _ in 0..<70 {
                let r = 0.3 + next() * 0.8
                ctx.setFillColor(UIColor.black.withAlphaComponent(0.06 + 0.1 * next()).cgColor)
                ctx.fillEllipse(in: CGRect(x: next() * size, y: next() * size, width: r, height: r))
            }
        }
    }()

    var body: some View {
        Image(uiImage: Self.tile).resizable(resizingMode: .tile).allowsHitTesting(false).accessibilityHidden(true)
    }
}

/// The paper's pale core, which shows where coloured paper is torn; the same in light and dark
private let tornCore = Color(red: 0.97, green: 0.93, blue: 0.87)

/// The leaf as a piece of torn coloured paper, without the vein (callers draw the line or vein on top)
struct PaperLeaf: View {
    var color: Color = Theme.accent
    var seed: Double = 0
    /// The leaf's width; textures and the tear keep their size on small leaves
    var size: CGFloat = 150

    var body: some View {
        // Small leaves get a finer tear and less of a rim, so they stay crisp
        let small = size < 60
        let leaf = TornLeafShape(seed: seed, tear: small ? 2.5 : 4)
        ZStack {
            TornLeafShape(seed: seed + 5.3, tear: small ? 3 : 6, grow: small ? 4 : 7).fill(tornCore.opacity(0.92))
            leaf.fill(color)
                .overlay(
                    // An uneven tone: lighter where the light falls, a little deeper at the foot
                    LinearGradient(colors: [Color.white.opacity(0.16), .clear, Color.black.opacity(0.12)],
                                   startPoint: .topTrailing, endPoint: .bottomLeading)
                        .mask(leaf))
                .overlay(PaperFibres().opacity(small ? 0.6 : 1).mask(leaf))
                .overlay(PaperGrain().mask(leaf))
        }
        .compositingGroup()
        .shadow(color: paperShadow.opacity(0.3), radius: small ? 2 : 4, x: 1.5, y: small ? 1.5 : 3)
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
