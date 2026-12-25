// The workspace's other pages (spec-ipad.md IP7): About. Settings is in
// SettingsView.swift, People in People.swift.

import RecordingKit
import SwiftUI
import VaultKit

struct AboutPage: View {
    var body: some View { NavigationStack { page } }

    private var page: some View {
        ScrollView {
            VStack(spacing: 14) {
                Image("Mark").resizable().frame(width: 96, height: 96).accessibilityHidden(true)
                Text("Chatterleaf").font(.serifTitle()).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                Text("Version \(versionAndBuild)").foregroundStyle(Theme.inkMuted)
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
