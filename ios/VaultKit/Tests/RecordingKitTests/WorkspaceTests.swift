// The iPad workspace's layout rules (spec-ipad.md F-PAD-2, 3, 6): what fits beside what, decided
// without a screen. Widths are real iPad windows in points.

import Testing
@testable import RecordingKit

@Test func aFullScreenLandscapeWindowPinsTheSidebarAndSplitsTheMeeting() {
    let layout = WorkspaceLayout(width: 1376, sidebarOpen: true) // 13-inch, landscape
    #expect(layout.sidebar == .pinned)
    #expect(layout.contentWidth == 1112, "what is left beside the 264-point sidebar")
    #expect(WorkspaceLayout.splits(layout.contentWidth))
}

@Test func aFoldedSidebarIsARailOfIcons() {
    let layout = WorkspaceLayout(width: 1376, sidebarOpen: false)
    #expect(layout.sidebar == .rail)
    #expect(layout.contentWidth == 1312)
}

@Test func inPortraitTheOpenSidebarLiesOverThePageInsteadOfSqueezingIt() {
    let layout = WorkspaceLayout(width: 834, sidebarOpen: true) // 11-inch, portrait
    #expect(layout.sidebar == .over)
    #expect(layout.contentWidth == 770, "the page keeps the width it has beside the rail")
}

@Test func anIPadMiniInPortraitStillShowsTranscriptAndNotesTogether() {
    #expect(WorkspaceLayout.splits(WorkspaceLayout(width: 744, sidebarOpen: false).contentWidth))
}

@Test func aWindowTooNarrowForTwoPanesShowsOne() {
    #expect(!WorkspaceLayout.splits(WorkspaceLayout(width: 694, sidebarOpen: false).contentWidth))
}

@Test func veryLargeTextGetsOnePaneUnlessThePageIsWide() {
    let upright = WorkspaceLayout(width: 1032, sidebarOpen: true).contentWidth
    #expect(WorkspaceLayout.splits(upright))
    #expect(!WorkspaceLayout.splits(upright, largeText: true))
    #expect(WorkspaceLayout.splits(WorkspaceLayout(width: 1376, sidebarOpen: false).contentWidth, largeText: true))
}

@Test func theDividerStaysBetweenAFifthAndFourFifths() {
    #expect(paneRatio(0.05, width: 2000) == 0.2)
    #expect(paneRatio(0.95, width: 2000) == 0.8)
    #expect(paneRatio(0.45, width: 2000) == 0.45)
}

@Test func neitherPaneIsDraggedTooNarrowToRead() {
    // 260 points at least on each side of an 800-point page
    #expect(paneRatio(0.2, width: 800) == 0.325)
    #expect(paneRatio(0.8, width: 800) == 0.675)
}

@Test func aBrokenStoredDividerFallsBackToTheUsualPlace() {
    #expect(paneRatio(.nan, width: 1112) == 0.36)
    #expect(paneRatio(0, width: 1112) == 0.36, "0 is what an unset preference reads as")
}

@Test func aPageTooNarrowForTwoReadablePanesIsHalved() {
    #expect(paneRatio(0.7, width: 400) == 0.5)
}
