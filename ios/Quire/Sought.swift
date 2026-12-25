// Opening a search result at the words that were found: the right tab, scrolled to them, with a
// tint for a few seconds.

import RecordingKit
import SwiftUI

/// Words found in one meeting, on the way to its page
struct Found: Equatable {
    let meeting: String
    let words: Sought
}

extension Sought {
    /// What `scrollTo` finds the tinted line by
    static let mark = "sought"
    static let shownFor = Duration.seconds(4)

    /// Beside a result, where its line comes from
    var whereText: String {
        switch place {
        case .notes: "In the notes"
        case .summary: "In the summary"
        case .transcript: "In the transcript"
        }
    }
}

extension EnvironmentValues {
    /// Set on the notes or the summary that has the words: its first line with them is tinted
    @Entry var sought: Sought?
}

extension View {
    /// The line that was looked for
    func sought(_ yes: Bool) -> some View { modifier(SoughtLine(yes: yes)) }
}

/// The line stays the same one as its tint goes, so VoiceOver, taken to it, stays there
private struct SoughtLine: ViewModifier {
    let yes: Bool
    @AccessibilityFocusState private var focused: Bool
    func body(content: Content) -> some View {
        content
            .background {
                if yes { RoundedRectangle(cornerRadius: 6).fill(Theme.accentTint).padding(.horizontal, -6).padding(.vertical, -3).id(Sought.mark) }
            }
            .accessibilityFocused($focused)
            .task(id: yes) {
                guard yes else { return }
                // Scrolled to first
                try? await Task.sleep(for: .milliseconds(700))
                if !Task.isCancelled { focused = true }
            }
    }
}

/// Scrolls to the words that were looked for, when this is where they are
struct SoughtScroll<Content: View>: View {
    let sought: Sought?
    let place: Sought.Place
    @ViewBuilder let content: Content
    @Environment(\.accessibilityReduceMotion) private var still

    private var here: Sought? { sought.flatMap { $0.place == place ? $0 : nil } }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView { content }
                .environment(\.sought, here)
                .task(id: here) {
                    guard here != nil else { return }
                    // Laid out first
                    try? await Task.sleep(for: .milliseconds(200))
                    withAnimation(still ? nil : .default) { proxy.scrollTo(Sought.mark, anchor: .center) }
                }
        }
    }
}
