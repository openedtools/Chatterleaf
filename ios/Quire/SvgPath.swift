// Reads the drawings kept as SVG paths (MarkShape, DrawingShapes), for the app and the Lock Screen card.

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
