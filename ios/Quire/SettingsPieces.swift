// The pieces Settings is made of (the desktop's design, brought to iPad and iPhone 2026-12-23):
// a sheet of paper with a torn top edge, a row for each setting, and cards to choose from.

import RecordingKit
import SwiftUI

/// Which part of Settings shows, kept while other pages are open, and a way to open one from anywhere
@MainActor @Observable
final class SettingsRequest {
    static let shared = SettingsRequest()
    var part = SettingsPart.recording
    /// The setting to scroll to and tint for a moment
    var row: String?
    /// Grows each time a part is asked for, so asking twice opens it twice
    private(set) var asked = 0

    func open(_ part: SettingsPart, row: String? = nil) {
        self.part = part
        self.row = row
        asked += 1
    }
}

private struct SettingsWideKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues {
    /// Room for a setting's control beside its words
    var settingsWide: Bool {
        get { self[SettingsWideKey.self] }
        set { self[SettingsWideKey.self] = newValue }
    }
}

/// A lifted sheet, its top edge torn
struct SettingsSheet<Content: View>: View {
    @ViewBuilder let content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background {
                VStack(spacing: -1) {
                    TornWave(base: 0.45, amplitude: 1.6, cycles: 7.3, phase: 0.9).fill(Theme.sheet).frame(height: 9).clipped()
                    UnevenRoundedRectangle(bottomLeadingRadius: 4, bottomTrailingRadius: 4).fill(Theme.sheet)
                }
                .padding(.top, -7)
                .compositingGroup()
                .shadow(color: paperShadow.opacity(0.10), radius: 1, y: 1)
                .shadow(color: paperShadow.opacity(0.09), radius: 12, y: 8)
            }
    }
}

/// One setting: its name, a plain line and "More about this" on the left, its control beside or
/// under them, and whatever needs the whole width below.
struct SettingRow<Control: View, Below: View>: View {
    private let info: SettingInfo
    private let hint: String
    private let more: String?
    private let small: Bool
    private let control: Control
    private let below: Below
    @Environment(\.settingsWide) private var wide
    @Environment(\.dynamicTypeSize) private var textSize

    /// `small`: a switch or a word, which stays on the line even on an iPhone
    init(_ id: String, hint: String? = nil, more: String? = nil, small: Bool = false, @ViewBuilder control: () -> Control, @ViewBuilder below: () -> Below) {
        info = allSettings.first { $0.id == id } ?? allSettings[0]
        self.hint = here(hint ?? info.hint)
        self.more = more
        self.small = small
        self.control = control()
        self.below = below()
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(here(info.label)).font(.body.weight(.semibold)).foregroundStyle(Theme.ink)
            Text(hint).font(.subheadline).foregroundStyle(Theme.inkMuted).fixedSize(horizontal: false, vertical: true)
            if let more { MoreAbout(here(more)).padding(.top, 2) }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if textSize.isAccessibilitySize || !(wide || small) {
                VStack(alignment: .leading, spacing: 10) {
                    words
                    control
                }
            } else {
                HStack(alignment: .center, spacing: wide ? 32 : 16) {
                    words.frame(maxWidth: .infinity, alignment: .leading)
                    if wide { control.frame(width: 250, alignment: .leading) } else { control }
                }
            }
            below
        }
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            if SettingsRequest.shared.row == info.id { RoundedRectangle(cornerRadius: 6).fill(Theme.accentTint).padding(.horizontal, -10) }
        }
        .overlay(alignment: .top) { Theme.line.frame(height: 1) }
        .id(info.id)
    }
}

extension SettingRow where Below == EmptyView {
    init(_ id: String, hint: String? = nil, more: String? = nil, small: Bool = false, @ViewBuilder control: () -> Control) {
        self.init(id, hint: hint, more: more, small: small, control: control) { EmptyView() }
    }
}

/// A sage switch whose words are the row's own
struct SettingSwitch: View {
    let id: String
    @Binding var on: Bool
    var body: some View {
        Toggle(here(allSettings.first { $0.id == id }?.label ?? ""), isOn: $on).labelsHidden().tint(Theme.sage)
    }
}

extension View {
    /// The pale box a menu or a field sits in
    func settingBox() -> some View {
        padding(.horizontal, 10).frame(minHeight: 44)
            .background(Theme.paper, in: .rect(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).stroke(Theme.lineStrong.opacity(0.45)))
    }

    /// A word that does something, in terracotta
    @ViewBuilder func settingLink(danger: Bool = false) -> some View {
        if danger { buttonStyle(.borderless).foregroundStyle(Theme.danger).frame(minHeight: 44) }
        else { buttonStyle(.borderless).tint(Theme.accentStrong).frame(minHeight: 44) }
    }
}

/// A short list with one chosen, each with a line saying what it does (the desktop's Choices)
struct ChoiceList<Value: Hashable>: View {
    @Binding var chosen: Value
    let choices: [(value: Value, title: String, line: String)]

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(choices, id: \.value) { choice in
                let on = choice.value == chosen
                Button { chosen = choice.value } label: {
                    HStack(alignment: .top, spacing: 12) {
                        Image(systemName: on ? "largecircle.fill.circle" : "circle").font(.title3)
                            .foregroundStyle(on ? Theme.accentStrong : Theme.lineStrong)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(choice.title).foregroundStyle(Theme.ink)
                            Text(choice.line).font(.subheadline).foregroundStyle(Theme.inkMuted).fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: 0)
                    }
                    .multilineTextAlignment(.leading).padding(.vertical, 6).frame(minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityElement(children: .ignore).accessibilityLabel(choice.title).accessibilityValue(choice.line)
                .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
                .accessibilityAction { chosen = choice.value }
            }
        }
    }
}

/// One of several things to choose from; what the chosen one still needs opens under it
struct ChoiceCard<Detail: View>: View {
    let on: Bool
    let title: String
    let line: String
    var available = true
    let choose: () -> Void
    @ViewBuilder let detail: Detail

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button(action: choose) {
                HStack(alignment: .top, spacing: 12) {
                    Image(systemName: on ? "largecircle.fill.circle" : "circle").font(.title3)
                        .foregroundStyle(on ? Theme.accentStrong : Theme.lineStrong).accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(title).font(.body.weight(.semibold)).foregroundStyle(available ? Theme.ink : Theme.inkMuted)
                        Text(line).font(.subheadline).foregroundStyle(Theme.inkMuted).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 0)
                }
                .multilineTextAlignment(.leading).contentShape(.rect)
            }
            .buttonStyle(.plain).disabled(!available)
            .accessibilityElement(children: .ignore).accessibilityLabel(title).accessibilityValue(line)
            .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { if available { choose() } }
            if on { VStack(alignment: .leading, spacing: 10) { detail }.padding(.leading, 34).frame(maxWidth: .infinity, alignment: .leading) }
        }
        .padding(14)
        .background(on ? Theme.accentTint.opacity(0.55) : Theme.paper, in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(on ? Theme.accentStrong.opacity(0.55) : Theme.line))
    }
}
