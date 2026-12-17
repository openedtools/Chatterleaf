// The recording's card on the Lock Screen and in the Dynamic Island (plan AB), in the app's own
// drawn look. iOS runs this apart from the app and counts the time itself; the app only says when
// something changes, and every half minute that it is still recording.

import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct QuireCards: WidgetBundle {
    var body: some Widget { RecordingCardWidget() }
}

struct RecordingCardWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: RecordingCardAttributes.self) { context in
            LockScreenCard(state: context.state, stale: context.isStale)
                .widgetURL(recordingCardLink)
        } dynamicIsland: { context in
            let state = context.state
            let stale = context.isStale
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    LeafMark().frame(width: 40, height: 40).padding(.leading, 4).frame(maxHeight: .infinity)
                }
                DynamicIslandExpandedRegion(.center) {
                    Words(state: state, stale: stale).frame(maxWidth: .infinity, alignment: .leading)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    PauseButton(state: state, stale: stale).padding(.trailing, 4).frame(maxHeight: .infinity)
                }
            } compactLeading: {
                LeafMark().frame(width: 22, height: 22)
            } compactTrailing: {
                Glance(state: state, stale: stale)
            } minimal: {
                LeafMark().frame(width: 20, height: 20)
                    .accessibilityHidden(false)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(state.title(stale: stale))
            }
            .widgetURL(recordingCardLink)
            .keylineTint(Theme.accent)
        }
    }
}

private struct LockScreenCard: View {
    let state: CardState
    let stale: Bool
    /// The screen dimmed on the table: no bright cream in a dark room. Otherwise always cream: iOS
    /// settles the card's ground and its words apart, so "light or dark" left to it can come out
    /// as pale words on a pale card
    @Environment(\.isLuminanceReduced) private var dimmed

    var body: some View {
        HStack(spacing: 14) {
            LeafMark().frame(width: 46, height: 46)
            Words(state: state, stale: stale)
            Spacer(minLength: 8)
            PauseButton(state: state, stale: stale)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 16)
        .background(alignment: .bottom) { Hills().frame(height: 46).accessibilityHidden(true) }
        .background(Theme.paper)
        .environment(\.colorScheme, dimmed ? .dark : .light)
        .activityBackgroundTint(Theme.paper.fixed(dimmed ? .dark : .light))
        .activitySystemActionForegroundColor(Theme.ink.fixed(dimmed ? .dark : .light))
    }
}

private extension Color {
    /// This colour as it is in one look, whatever the phone is set to
    func fixed(_ style: UIUserInterfaceStyle) -> Color {
        Color(UIColor(self).resolvedColor(with: UITraitCollection(userInterfaceStyle: style)))
    }
}

/// What is going on, and for how long
private struct Words: View {
    let state: CardState
    let stale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(state.title(stale: stale)).font(.system(.headline, design: .serif)).foregroundStyle(Theme.ink)
            if let detail = state.detail(stale: stale) {
                Text(detail).font(.subheadline).foregroundStyle(Theme.inkMuted)
            } else {
                Clock(state: state).font(.title2.weight(.medium)).foregroundStyle(Theme.ink)
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.7)
        // iOS gives a card a fixed height; larger text than this would be cut off
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }
}

/// The time recorded: counted by iOS while recording, standing still otherwise
private struct Clock: View {
    let state: CardState

    var body: some View {
        if state.stage == .recording {
            Text(timerInterval: state.countsFrom...state.countsFrom.addingTimeInterval(86_400), countsDown: false).monospacedDigit()
        } else {
            Text(Duration.seconds(state.recorded.rounded(.down)), format: .time(pattern: state.recorded < 3600 ? .minuteSecond : .hourMinuteSecond)).monospacedDigit()
        }
    }
}

/// The right side of the Dynamic Island: the time, or a sign that something wants a look
private struct Glance: View {
    let state: CardState
    let stale: Bool

    var body: some View {
        Group {
            switch state.stage {
            case .recording where !stale:
                // A counting text asks for all the width there is, so it is given what it needs
                Text(verbatim: state.recorded < 3400 ? "00:00" : "0:00:00").monospacedDigit().hidden()
                    .overlay(alignment: .trailing) { Clock(state: state).multilineTextAlignment(.trailing) }
            case .paused, .refused: Image(systemName: "pause.fill")
            case .saving where !stale: Image(systemName: "ellipsis")
            default: Image(systemName: "exclamationmark.circle.fill")
            }
        }
        .font(.footnote.weight(.semibold))
        .foregroundStyle(Theme.accent)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(state.title(stale: stale))
    }
}

private struct PauseButton: View {
    let state: CardState
    let stale: Bool

    var body: some View {
        if state.stage == .paused || (state.stage == .recording && !stale) {
            let paused = state.stage == .paused
            Button(intent: SetRecordingPaused(paused: !paused)) {
                Image(systemName: paused ? "play.fill" : "pause.fill").font(.title3).foregroundStyle(Theme.onAccent)
                    .frame(width: 48, height: 48)
                    .background(Theme.accentStrong, in: Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(paused ? "Resume recording" : "Pause recording")
        }
    }
}

/// The app's leaf with its sound wave cut out, so whatever is behind shows through
private struct LeafMark: View {
    private static let leaf = svgPath(markLeaf)
    private static let wave = svgPath(markWave).strokedPath(StrokeStyle(lineWidth: markWaveWidth, lineCap: .round, lineJoin: .round))

    var body: some View {
        GeometryReader { space in
            let side = min(space.size.width, space.size.height)
            let fit = CGAffineTransform(scaleX: side / 456, y: side / 456).translatedBy(x: -28, y: -22)
            Self.leaf.subtracting(Self.wave).applying(fit).fill(Theme.accent)
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }
}

/// The app's paper hills, low and quiet behind the words
private struct Hills: View {
    private static let shapes = paperHills.map(svgPath)

    var body: some View {
        GeometryReader { space in
            let fit = CGAffineTransform(scaleX: space.size.width / 640, y: space.size.height / 180)
            ZStack {
                Self.shapes[0].applying(fit).fill(Theme.surface)
                Self.shapes[2].applying(fit).fill(Theme.sageTint)
            }
        }
    }
}
