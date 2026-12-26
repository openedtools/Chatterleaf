// The iPad workspace's layout rules (spec-ipad.md PD5): plain functions, so what fits beside what
// is checked without a screen. The desktop's numbers where it has them (a 64-point rail, a divider
// from a fifth to four fifths).

/// How the sidebar is shown.
public enum SidebarMode: Equatable, Sendable {
    /// Beside the page
    case pinned
    /// Folded to icons
    case rail
    /// Open over the page, in a window too narrow for both; the rail stays beneath it
    case over
}

public struct WorkspaceLayout: Equatable, Sendable {
    public static let sidebarWidth: Double = 264
    public static let railWidth: Double = 64
    /// The narrowest page the sidebar may stay pinned beside
    static let pinnedContent: Double = 720
    /// The narrowest page that holds the transcript and the notes together
    static let splitContent: Double = 660
    /// The same at the accessibility text sizes, where words are two to three times as wide
    static let splitContentLargeText: Double = 1200

    public let sidebar: SidebarMode
    public let contentWidth: Double

    public init(width: Double, sidebarOpen: Bool) {
        if !sidebarOpen {
            sidebar = .rail
        } else {
            sidebar = width - Self.sidebarWidth >= Self.pinnedContent ? .pinned : .over
        }
        contentWidth = max(0, width - (sidebar == .pinned ? Self.sidebarWidth : Self.railWidth))
    }

    /// Whether a page this wide holds two panes side by side, rather than one at a time
    public static func splits(_ page: Double, largeText: Bool = false) -> Bool { page >= (largeText ? splitContentLargeText : splitContent) }
}

/// The transcript's share of the page when nothing was chosen. A little more than the desktop's
/// 0.3, because an iPad page is narrower than a desktop window.
public let defaultPaneRatio = 0.36
private let readablePane: Double = 260

/// The transcript's share of a page `width` points wide, kept between a fifth and four fifths and
/// with both panes wide enough to read. A missing or broken stored value gives the usual place.
public func paneRatio(_ wanted: Double, width: Double) -> Double {
    let wanted = wanted.isFinite && wanted > 0 ? wanted : defaultPaneRatio
    guard width >= readablePane * 2 else { return 0.5 }
    let least = max(0.2, readablePane / width)
    return min(max(wanted, least), 1 - least)
}
