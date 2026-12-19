// The workspace's other pages (spec-ipad.md IP7): Settings in the desktop's tabs, and About.
// People is in People.swift.

import RecordingKit
import SwiftUI
import VaultKit

struct SettingsPage: View {
    @Binding var group: SettingsGroup

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 0) {
                Text("Settings").font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader).padding(.horizontal, 28).padding(.top, 18)
                ScrollView(.horizontal) {
                    HStack(spacing: 4) {
                        ForEach(SettingsGroup.allCases) { tab in
                            let on = tab == group
                            Button { group = tab } label: {
                                Label(tab.rawValue, systemImage: tab.symbol).font(.subheadline.weight(on ? .semibold : .regular))
                                    .foregroundStyle(on ? Theme.accentStrong : Theme.inkMuted)
                                    .padding(.horizontal, 14).frame(minHeight: 46)
                                    .overlay(alignment: .bottom) { if on { Rectangle().fill(Theme.accentStrong).frame(height: 2) } }
                                    .contentShape(.rect)
                            }
                            .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
                        }
                    }
                    .padding(.horizontal, 20)
                }
                .scrollIndicators(.hidden).padding(.top, 8)
                Rectangle().fill(Theme.line).frame(height: 1)
                SettingsForm(group: group).id(group)
                    .scrollContentBackground(.hidden)
                    .frame(maxWidth: 760).frame(maxWidth: .infinity)
            }
            .background(alignment: .top) { PaperStrip(height: 118).ignoresSafeArea(edges: .top) }
            .background { PaperGrain().blendMode(.multiply).opacity(0.45).ignoresSafeArea() }
            .background(Theme.paper.ignoresSafeArea())
            .toolbarVisibility(.hidden, for: .navigationBar)
            .navigationTitle("Settings")
        }
    }
}

struct AboutPage: View {
    var body: some View { NavigationStack { page } }

    private var page: some View {
        ScrollView {
            VStack(spacing: 14) {
                Image("Mark").resizable().frame(width: 96, height: 96).accessibilityHidden(true)
                Text("Chatterleaf").font(.serifTitle()).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                Text("Version \(appVersion)").foregroundStyle(Theme.inkMuted)
                Text(here("Meeting notes that stay yours. Recording and transcription happen on this iPhone unless you choose a cloud service, and your meetings are plain files in a folder you choose."))
                    .foregroundStyle(Theme.ink).multilineTextAlignment(.center).frame(maxWidth: 460)
                VStack(spacing: 12) {
                    NavigationLink("Your privacy") { PrivacyView() }
                    Link("Help and feedback", destination: supportURL)
                    NavigationLink("Licences") { LicencesView() }
                }
                .tint(Theme.accentStrong).padding(.top, 12)
            }
            .padding(.top, 120).padding(24).frame(maxWidth: .infinity)
        }
        .background(Theme.paper)
    }
}
