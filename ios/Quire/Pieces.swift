// Small shared pieces of the screens: one-tap copy (the owner's request, 2026-11-03), the section
// tabs, and the decorative landscapes from the concept (hidden from VoiceOver).

import SwiftUI
import UIKit
import VaultKit
import RecordingKit

/// A transcript as plain text: one `[mm:ss] Speaker: text` line per segment. The time and the
/// speaker can each be left out (the owner's request, 2026-12-01), down to just the words; empty
/// lines are never copied.
func transcriptText(_ segments: [Segment], timestamps: Bool = true, speakers: Bool = true, paragraphs joined: Bool = true, breaks: [Double] = [], speakerName: (Int64?) -> String?) -> String {
    // Group first (a blank line sits inside its paragraph, as on screen), then drop the blanks
    let groups = joined ? paragraphs(of: segments, breaks: breaks) : segments.indices.map { [$0] }
    return groups.compactMap { group in
        let words = group.count == 1 ? segments[group[0]].text : joinedText(group.map { segments[$0] })
        guard !words.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        let first = segments[group[0]]
        let time = timestamps ? "[\(clock(first.start))] " : ""
        let name = speakers ? (speakerName(first.speaker).map { "\($0): " } ?? "") : ""
        return "\(time)\(name)\(words)"
    }.joined(separator: "\n")
}

let copyTimestampsKey = "copyTimestamps"
let copySpeakersKey = "copySpeakers"
let copyParagraphsKey = "copyParagraphs"

/// "Choose what to copy" beside Copy on the Transcript tab: timestamps and speaker names, kept
/// between uses (on, as copying always was, until turned off).
struct CopyChoices: View {
    @AppStorage(copyTimestampsKey) private var timestamps = true
    @AppStorage(copySpeakersKey) private var speakers = true
    @AppStorage(copyParagraphsKey) private var paragraphs = true

    var body: some View {
        Menu {
            Toggle("Timestamps", isOn: $timestamps)
            Toggle("Speaker names", isOn: $speakers)
            Toggle("Join into paragraphs", isOn: $paragraphs)
        } label: {
            Image(systemName: "slider.horizontal.3")
                .font(.subheadline.weight(.medium))
                .padding(.horizontal, 10).padding(.vertical, 7)
                .background(Theme.surface, in: Capsule())
                .foregroundStyle(Theme.ink)
        }
        .accessibilityLabel("Choose what to copy")
        .accessibilityHint("Timestamps, speaker names and paragraphs")
    }
}

/// Copies `text` in one tap and says so for two seconds
struct CopyButton: View {
    let text: String
    /// What is copied, for VoiceOver: "transcript", "summary"
    let what: String
    var iconOnly = false
    @State private var copied = false

    var body: some View {
        Button {
            UIPasteboard.general.string = text
            copied = true
            Task {
                try? await Task.sleep(for: .seconds(2))
                copied = false
            }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: copied ? "checkmark" : "doc.on.doc")
                if !iconOnly { Text(copied ? "Copied" : "Copy").lineLimit(1).fixedSize() }
            }
                .font(.subheadline.weight(.medium))
                .padding(.horizontal, 12).padding(.vertical, 6)
                .background(Theme.surface, in: Capsule())
                .overlay(Capsule().stroke(Theme.line))
        }
        .tint(Theme.ink)
        .disabled(text.isEmpty)
        .accessibilityLabel(copied ? "\(what.prefix(1).uppercased() + what.dropFirst()) copied" : "Copy the \(what)")
    }
}

/// Transcript, Summary, Notes: a pill control in the app's colours, as in the concept
struct SectionTabs: View {
    @Binding var selection: Int
    let titles: [String]

    var body: some View {
        HStack(spacing: 4) {
            ForEach(Array(titles.enumerated()), id: \.offset) { index, title in
                Button {
                    withAnimation(.easeOut(duration: 0.15)) { selection = index }
                } label: {
                    Text(title)
                        .font(.subheadline.weight(selection == index ? .semibold : .regular))
                        .foregroundStyle(Theme.ink)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(selection == index ? Theme.accent.opacity(0.22) : .clear, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selection == index ? .isSelected : [])
            }
        }
        .padding(4)
        .background(Theme.surface, in: Capsule())
        // Like the system's own bars, they stop growing before a word would break
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .lineLimit(1).minimumScaleFactor(0.7)
    }
}

/// When the app was started. Home's pieces arrive once, just after launch, and are still after that
/// (the owner found the endless sway and pulse silly, 2026-12-19).
/// When the app started: read in the App's init, so it is set at launch and not when first used
let appStarted = Date()

/// Rises a few points into place, once, in the moments after launch, as the paper settles, on the
/// opening's 12 frame clock. A tab switch or a return from another screen shows it at once, and so does Reduce Motion.
struct Arrives: ViewModifier {
    var order: Int

    func body(content: Content) -> some View {
        StopMotionClock { t in
            let p = StopMotion.progress(t, delay: 0.3 + Double(order) * 0.12, duration: 0.4)
            content.opacity(p).offset(y: (1 - p) * 12)
        }
    }
}

extension View {
    func arrives(_ order: Int) -> some View { modifier(Arrives(order: order)) }
}

/// The record button gives a little under the finger, with a tap felt in the hand.
struct PressableStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.93 : 1)
            .animation(.spring(duration: 0.3, bounce: 0.35), value: configuration.isPressed)
            .sensoryFeedback(.impact(weight: .medium), trigger: configuration.isPressed) { _, pressed in pressed }
    }
}

struct MoreAbout: View {
    let text: String
    @State private var open = false

    init(_ text: String) { self.text = text }

    // One labelled button (a DisclosureGroup adds an unlabelled arrow of its own)
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation { open.toggle() }
            } label: {
                Label("More about this", systemImage: open ? "chevron.down" : "chevron.right")
                    .font(.footnote)
                    .foregroundStyle(Theme.accentStrong)
            }
            .accessibilityValue(open ? "Open" : "Closed")
            if open {
                Text(text).font(.footnote).foregroundStyle(Theme.inkMuted)
            }
        }
    }
}
