// The desktop's typefaces on iPad (the owner's yes, 2026-12-15): Source Sans 3 for text and Source
// Serif 4 for titles, under the names ios/scripts/make-fonts.py gives them. The iPhone keeps Apple's.

import SwiftUI
import UIKit

/// These stand in for SwiftUI's text styles of the same names everywhere in the app, so no screen
/// has to ask for them. Each still grows with the person's text size.
extension Font {
    static var largeTitle: Font { sans(.largeTitle, 34) }
    static var title: Font { sans(.title, 28) }
    static var title2: Font { sans(.title2, 23) }
    static var title3: Font { sans(.title3, 21) }
    static var headline: Font { sans(.headline, 18).weight(.semibold) }
    static var body: Font { sans(.body, 18) }
    static var callout: Font { sans(.callout, 17) }
    static var subheadline: Font { sans(.subheadline, 16) }
    static var footnote: Font { sans(.footnote, 14) }
    static var caption: Font { sans(.caption, 13) }

    /// Source Sans is drawn smaller than Apple's font at the same size, so the small styles get a point more
    private static func sans(_ style: TextStyle, _ size: CGFloat) -> Font {
        deviceName == "iPad" ? .custom("QuireSans-Regular", size: size, relativeTo: style) : .system(style)
    }

    static func serif(_ style: TextStyle) -> Font {
        let size: CGFloat = switch style {
        case .largeTitle: 34
        case .title: 28
        case .title2: 22
        default: 20
        }
        return deviceName == "iPad" ? .custom("QuireSerif-Regular", size: size, relativeTo: style) : .system(style, design: .serif)
    }
}

extension Font {
    /// The serif used for page titles, as on the desktop. A text style, so it follows the
    /// person's text size, also when it changes while the app is open
    static func serifTitle(_ size: CGFloat = 30) -> Font { serif(size >= 30 ? .largeTitle : .title) }
}

/// The bars at the top of sheets are UIKit's, so they are told separately, at launch and again
/// when the text size changes
@MainActor func useDesktopFontsInBars() {
    guard deviceName == "iPad" else { return }
    // A bar does not grow with its title, so the largest text sizes stop where they still fit
    func font(_ name: String, _ size: CGFloat, _ style: UIFont.TextStyle) -> UIFont? {
        UIFont(name: name, size: size).map { UIFontMetrics(forTextStyle: style).scaledFont(for: $0, maximumPointSize: size * 1.4) }
    }
    let bar = UINavigationBar.appearance()
    if let small = font("QuireSans-SemiBold", 18, .headline) { bar.titleTextAttributes = [.font: small] }
    if let large = font("QuireSerif-Regular", 34, .largeTitle) { bar.largeTitleTextAttributes = [.font: large] }
}
