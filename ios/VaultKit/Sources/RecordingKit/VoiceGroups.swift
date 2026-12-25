// From one voiceprint for each transcript line to a speaker for each line. The steps are the desktop's
// (desktop/src-tauri/src/who_spoke: label.rs and group.rs), so both count people the same way:
// 1. Most of what every voice in the recording shares (the room, the microphone) is taken away.
// 2. The longer lines are grouped by joining the two closest groups again and again, into the number
//    of people given. When it is not given, it is the number whose groups fit best: each line close
//    to its own group and far from the next. Groups with hardly any lines are not counted: a laugh,
//    or two people at once, is no person. (Tried on six real meetings and nine made-up ones.)
// 3. Every measured line goes to the nearest group's centre, and the centres are worked out again,
//    until nothing moves.
// 4. A line too short to measure takes the speaker before it, else the one after.
// 5. Speakers are numbered in the order they first speak.

import Foundation

/// The most people that are looked for
public let mostVoices = 8
/// Shorter speech than this says too little about a voice
public let shortestVoice = 0.4
/// A line longer than this is measured on its first part only
public let voiceMeasuredAtMost = 20.0

private let sharedShare: Float = 0.8
private let anchorSeconds = 1.0
/// People are counted on lines of this length, when there are a few: the longer a line, the more it
/// says about a voice
private let countedSeconds = 2.0
/// A group with less than this share of those lines is not counted as a person
private let leastShare = 0.03
private let mostAnchors = 800
/// Joined closer than this at the very top, everything is one voice
private let oneVoiceBelow = 0.45

public struct MeasuredLine: Sendable {
    public let seconds: Double
    /// Nil when the line could not be measured
    public let print: [Float]?
    public init(seconds: Double, print: [Float]?) { (self.seconds, self.print) = (seconds, print) }
}

/// The speaker of each line, from 1. Empty when no line could be measured: nothing is known then.
/// `people` is the number the person gave, if any.
public func groupVoices(_ lines: [MeasuredLine], people: Int?) -> [Int64] {
    let width = lines.lazy.compactMap { $0.print?.count }.first { $0 > 0 }
    let prints = lines.map { line in line.print.flatMap { p in p.count == width && p.allSatisfy(\.isFinite) && p.contains { $0 != 0 } ? unit(p) : nil } }
    let measured = lines.indices.filter { prints[$0] != nil }
    guard !measured.isEmpty, let width else { return [] }
    let own = measured.map { prints[$0]! }, seconds = measured.map { lines[$0].seconds }
    var shared = [Float](repeating: 0, count: width)
    for p in own { for d in 0..<width { shared[d] += p[d] / Float(own.count) } }
    let centred = own.map { p in unit((0..<width).map { p[$0] - sharedShare * shared[$0] }) }

    /// The lines at least this long, evenly thinned out when there are very many
    func lasting(_ least: Double) -> [Int] {
        let all = measured.indices.filter { seconds[$0] >= least }
        let step = max(1, (all.count + mostAnchors - 1) / mostAnchors)
        return stride(from: 0, to: all.count, by: step).map { all[$0] }
    }
    var anchors = lasting(anchorSeconds)
    if anchors.isEmpty { anchors = lasting(-.infinity) }
    let anchorPrints = anchors.map { centred[$0] }
    let count: Int
    if let people { count = min(max(1, people), anchors.count) } else {
        // One voice or more is judged on the voiceprints as they are: without the shared part even
        // one person looks spread out
        let long = lasting(countedSeconds)
        count = min(JoinTree((long.count < 4 ? anchors : long).map { own[$0] }).guess(), anchors.count)
    }
    let tree = JoinTree(anchorPrints)
    let groups: [Int?] = people == nil ? tree.cut(intoPeople: count) : tree.cut(into: count)
    let first = (0..<count).map { g in centre(anchorPrints.indices.lazy.filter { groups[$0] == g }.map { anchorPrints[$0] }, width) }

    var centres = first
    for _ in 0..<10 {
        let nearest = centred.map { closest($0, centres) }
        let moved = centres.indices.map { c in
            let mine = centred.indices.filter { nearest[$0] == c }, long = mine.filter { seconds[$0] >= anchorSeconds }
            return mine.isEmpty ? centres[c] : centre((long.isEmpty ? mine : long).map { centred[$0] }, width)
        }
        if moved == centres { break }
        centres = moved
    }
    var who = [Int?](repeating: nil, count: lines.count)
    for (k, i) in measured.enumerated() { who[i] = closest(centred[k], centres) }
    if people != nil, (0..<count).contains(where: { !who.contains($0) }) {
        // A group emptied on the way: the number the person gave is kept
        for (k, i) in measured.enumerated() { who[i] = closest(centred[k], first) }
        for (k, g) in zip(anchors, groups) where g != nil { who[measured[k]] = g }
    }
    for i in who.indices where who[i] == nil { who[i] = who[..<i].last { $0 != nil } ?? who[i...].first { $0 != nil } ?? nil }
    var numbers: [Int: Int64] = [:]
    return who.map { g in
        let g = g ?? 0
        if numbers[g] == nil { numbers[g] = Int64(numbers.count + 1) }
        return numbers[g]!
    }
}

private func unit(_ v: [Float]) -> [Float] {
    let size = v.reduce(0) { $0 + $1 * $1 }.squareRoot()
    return size > 0 ? v.map { $0 / size } : v
}

private func dot(_ a: [Float], _ b: [Float]) -> Float {
    a.withUnsafeBufferPointer { a in b.withUnsafeBufferPointer { b in
        var sum: Float = 0
        for i in 0..<min(a.count, b.count) { sum += a[i] * b[i] }
        return sum
    } }
}

private func centre(_ prints: some Sequence<[Float]>, _ width: Int) -> [Float] {
    var sum = [Float](repeating: 0, count: width)
    for p in prints { for d in 0..<width { sum[d] += p[d] } }
    return unit(sum)
}

private func closest(_ print: [Float], _ centres: [[Float]]) -> Int {
    centres.indices.max { dot(print, centres[$0]) < dot(print, centres[$1]) } ?? 0
}

/// The two closest groups joined again and again (average linkage on cosine distance)
struct JoinTree {
    private let leaves: Int
    /// Which two were joined at each step; the group made at step s is `leaves + s`
    private var joins: [(Int, Int)] = []
    private(set) var heights: [Double] = []
    /// How far each is from each, row after row
    private var apart: [Double] = []

    init(_ prints: [[Float]]) {
        let n = prints.count
        leaves = n
        guard n > 1 else { return }
        var d = [Double](repeating: .infinity, count: n * n)
        for i in 0..<n { for j in i + 1..<n {
            let near = max(0, 1 - Double(dot(prints[i], prints[j])))
            (d[i * n + j], d[j * n + i]) = (near, near)
        } }
        apart = d
        var size = [Double](repeating: 1, count: n), name = Array(0..<n), alive = Array(0..<n)
        d.withUnsafeMutableBufferPointer { d in
            for step in 0..<n - 1 {
                var (keep, gone, least) = (0, 0, Double.infinity)
                for (at, i) in alive.enumerated() { for j in alive[(at + 1)...] where d[i * n + j] < least { (keep, gone, least) = (i, j, d[i * n + j]) } }
                joins.append((name[keep], name[gone]))
                heights.append(least)
                let (a, b) = (size[keep], size[gone])
                alive.removeAll { $0 == gone }
                for k in alive where k != keep {
                    let mean = (a * d[keep * n + k] + b * d[gone * n + k]) / (a + b)
                    (d[keep * n + k], d[k * n + keep]) = (mean, mean)
                }
                size[keep] += b
                name[keep] = n + step
            }
        }
    }

    /// The group of each leaf when the tree is cut into this many, numbered by first leaf
    func cut(into count: Int) -> [Int] {
        var parent = Array(0..<max(1, 2 * leaves))
        func root(_ x: Int) -> Int { var x = x; while parent[x] != x { x = parent[x] }; return x }
        for (step, join) in joins.prefix(max(0, leaves - count)).enumerated() { (parent[join.0], parent[join.1]) = (leaves + step, leaves + step) }
        var numbers: [Int: Int] = [:]
        return (0..<leaves).map { leaf in
            let r = root(leaf)
            if numbers[r] == nil { numbers[r] = numbers.count }
            return numbers[r]!
        }
    }

    /// How many people: one when even the last two groups joined are close, else the number of groups
    /// that fit best
    func guess() -> Int {
        guard leaves > 1, let top = heights.last, top >= oneVoiceBelow else { return 1 }
        if leaves == 2 { return 2 }
        var best = (count: 2, fit: -Double.infinity)
        for count in 2...min(mostVoices, leaves - 1) {
            let fit = fit(cut(into: count), count)
            if fit > best.fit { best = (count, fit) }
        }
        return max(1, solid(cut(into: best.count)).count)
    }

    /// The groups that hold enough to be a person, the largest first
    private func solid(_ groups: [Int]) -> [Int] {
        var size = [Int: Int]()
        for g in groups { size[g, default: 0] += 1 }
        return size.filter { Double($0.value) >= leastShare * Double(leaves) }.sorted { ($1.value, $0.key) < ($0.value, $1.key) }.map(\.key)
    }

    /// This many groups that are each a person, for a guessed number: cut until so many hold enough,
    /// so that a laugh standing apart does not push two people into one group. What is in none of
    /// them is nil. When no cut has so many, the plain cut.
    func cut(intoPeople count: Int) -> [Int?] {
        for more in count...max(count, leaves) {
            let groups = cut(into: more), people = solid(groups)
            if people.count >= count { return groups.map { people.prefix(count).firstIndex(of: $0) } }
        }
        return cut(into: count)
    }

    /// How well groups fit, at most 1 (the silhouette): a line alone in its group counts as nothing
    private func fit(_ groups: [Int], _ count: Int) -> Double {
        var size = [Double](repeating: 0, count: count)
        for g in groups { size[g] += 1 }
        var sum = 0.0
        for i in 0..<leaves where size[groups[i]] > 1 {
            var far = [Double](repeating: 0, count: count)
            for j in 0..<leaves where j != i { far[groups[j]] += apart[i * leaves + j] }
            let own = far[groups[i]] / (size[groups[i]] - 1)
            let next = (0..<count).lazy.filter { $0 != groups[i] }.map { far[$0] / size[$0] }.min() ?? own
            if max(own, next) > 0 { sum += (next - own) / max(own, next) }
        }
        return sum / Double(leaves)
    }
}
