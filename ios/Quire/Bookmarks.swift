// Bookmarks seen: the button that says it worked, the mark beside the words it was made at, and the
// marks along a kept recording that jump to their moment.

import RecordingKit
import SwiftUI

/// The bookmark button of a recording. It fills for a moment once the bookmark is made; iOS holds
/// back its little taps while the microphone is on, so what is seen has to say it.
struct BookmarkButton: View {
    let recorder: Recorder
    @State private var just = false
    @State private var fading: Task<Void, Never>?

    var body: some View {
        Button {
            guard let at = recorder.bookmark() else { return }
            withAnimation(.spring(duration: 0.3, bounce: 0.4)) { just = true }
            AccessibilityNotification.Announcement("Bookmarked at \(clock(at))").post()
            fading?.cancel()
            fading = Task {
                try? await Task.sleep(for: .seconds(2.5))
                if !Task.isCancelled { withAnimation { just = false } }
            }
        } label: {
            Image(systemName: just ? "bookmark.fill" : "bookmark").foregroundStyle(just ? Theme.accentStrong : Theme.ink)
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(PaperButtonStyle())
        .accessibilityLabel("Bookmark this moment")
    }
}

/// Under the buttons: the bookmarks made so far, the newest first said
struct BookmarksMade: View {
    let times: [Double]
    var body: some View {
        if let last = times.last {
            Label(times.count == 1 ? "Bookmarked at \(clock(last))" : "Bookmarked at \(clock(last)) · \(times.count) bookmarks", systemImage: "bookmark.fill")
                .font(.footnote).foregroundStyle(Theme.accentStrong)
                .contentTransition(.numericText()).animation(.default, value: times)
        }
    }
}

/// Beside the words a bookmark was made at
struct BookmarkMarks: View {
    let times: [Double]
    var body: some View {
        ForEach(times, id: \.self) { time in
            Label("Bookmark \(clock(time))", systemImage: "bookmark.fill")
                .font(.caption.weight(.medium)).foregroundStyle(Theme.accentStrong)
                .padding(.horizontal, 8).padding(.vertical, 3).background(Theme.accentTint, in: .capsule)
        }
    }
}

/// The bookmarks of a kept recording: each one plays from its moment
struct BookmarkJumps: View {
    let times: [Double]
    let go: (Double) -> Void
    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(times, id: \.self) { time in
                    Button { go(time) } label: {
                        Label(clock(time), systemImage: "bookmark.fill").font(.subheadline.weight(.medium).monospacedDigit())
                            .padding(.horizontal, 12).frame(minHeight: 44)
                            .foregroundStyle(Theme.accentStrong).background(Theme.accentTint, in: .capsule).contentShape(.capsule)
                    }
                    .buttonStyle(.plain).accessibilityLabel("Go to the bookmark at \(clock(time))")
                }
            }
        }
        .scrollIndicators(.hidden)
    }
}

/// Small marks along the player's line, where the bookmarks are
struct BookmarkTicks: View {
    let times: [Double]
    let duration: Double
    var body: some View {
        GeometryReader { space in
            // The line starts and ends about half a knob in from the edges
            let inset = 14.0, width = max(0, space.size.width - 2 * inset)
            ForEach(times, id: \.self) { time in
                Capsule().fill(Theme.accentStrong).frame(width: 3, height: 8)
                    .position(x: inset + width * min(1, time / max(duration, 1)), y: 4)
            }
        }
        .frame(height: times.isEmpty ? 0 : 8)
        .allowsHitTesting(false).accessibilityHidden(true)
    }
}
