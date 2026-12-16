// The workspace's other pages (spec-ipad.md IP7): People as a list beside the chosen person,
// Settings in the desktop's tabs, and About.

import RecordingKit
import SwiftUI
import VaultKit

struct PeoplePage: View {
    @Environment(VaultStore.self) private var vault
    let selected: String?
    let width: Double
    let go: (Page) -> Void
    @State private var query = ""

    private var people: [Person] {
        let words = query.trimmingCharacters(in: .whitespaces)
        return words.isEmpty ? vault.contents.people : vault.contents.people.filter { $0.name.range(of: words, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
    }

    private func meetings(of id: String) -> [VaultMeeting] {
        newestFirst(vault.contents.meetings.filter { $0.note.speakers.contains { $0.person == id } })
    }

    var body: some View {
        let both = WorkspaceLayout.splits(width)
        HStack(spacing: 0) {
            if both || selected == nil {
                list.frame(width: both ? 300 : nil).frame(maxWidth: both ? nil : .infinity)
                if both { Rectangle().fill(Theme.line).frame(width: 1).ignoresSafeArea() }
            }
            if let person = vault.contents.people.first(where: { $0.id == selected }) {
                detail(person, back: !both)
            } else if both {
                ContentUnavailableView(vault.contents.people.isEmpty ? "No people yet" : "Choose a person", systemImage: "person.2",
                                       description: Text(vault.contents.people.isEmpty ? "People you name on the desktop appear here." : "Their meetings show here."))
            }
        }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 0) {
            Label("People", systemImage: "person.2").font(.serif(.title2).weight(.semibold)).foregroundStyle(Theme.ink)
                .accessibilityAddTraits(.isHeader).padding(.horizontal, 18).padding(.top, 18)
            TextField("Search by name", text: $query, prompt: Text("Search by name...").foregroundStyle(Theme.inkMuted))
                .autocorrectionDisabled()
                .padding(.horizontal, 12).frame(minHeight: 44).overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.lineStrong)).padding(18)
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(people, id: \.id) { person in
                        let theirs = meetings(of: person.id)
                        Button { go(.people(person.id)) } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(person.name).font(.body.weight(.medium)).foregroundStyle(Theme.ink)
                                Text(count(theirs) + (theirs.first.map { " · last \(displayDate($0.note.created))" } ?? "")).font(.footnote).foregroundStyle(Theme.inkMuted)
                            }
                            .padding(.horizontal, 18).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading)
                            .background(person.id == selected ? Theme.surfaceHover : .clear).contentShape(.rect)
                        }
                        .buttonStyle(.plain).accessibilityAddTraits(person.id == selected ? .isSelected : [])
                        Rectangle().fill(Theme.line).frame(height: 1)
                    }
                }
            }
        }
    }

    private func count(_ meetings: [VaultMeeting]) -> String { "\(meetings.count) meeting\(meetings.count == 1 ? "" : "s")" }

    private func detail(_ person: Person, back: Bool) -> some View {
        let theirs = meetings(of: person.id)
        let others = Dictionary(grouping: theirs.flatMap { m in Set(m.note.speakers.compactMap(\.person)).subtracting([person.id]) }, by: \.self)
            .compactMap { id, times in vault.contents.person(id).map { (person: $0, times: times.count) } }
            .sorted { ($1.times, $0.person.name) < ($0.times, $1.person.name) }
        return ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if back { Button("All people", systemImage: "chevron.left") { go(.people(nil)) }.tint(Theme.accentStrong) }
                VStack(alignment: .leading, spacing: 4) {
                    Text(person.name).font(.serifTitle(28)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                    Text(count(theirs)).font(.subheadline).foregroundStyle(Theme.inkMuted)
                }
                if !person.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Card { VStack(alignment: .leading, spacing: 8) { Text("Notes").font(.headline).foregroundStyle(Theme.ink); MarkdownBlocks(text: person.body) } }
                }
                group("Meetings", empty: "No meetings.", rows: theirs.map { m in (m.id, m.note.title, subtitle(m.note), Page.meeting(m.id)) })
                if !others.isEmpty {
                    group("Meets most with", empty: "", rows: others.prefix(8).map { o in (o.person.id, o.person.name, "\(o.times) meeting\(o.times == 1 ? "" : "s") together", Page.people(o.person.id)) })
                }
                Label(here("People are named on your computer."), systemImage: "lock").font(.footnote).foregroundStyle(Theme.sage)
            }
            .padding(28).frame(maxWidth: 760).frame(maxWidth: .infinity)
        }
    }

    private func group(_ title: String, empty: String, rows: [(id: String, name: String, detail: String, page: Page)]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.headline).foregroundStyle(Theme.ink).padding(16).accessibilityAddTraits(.isHeader)
            if rows.isEmpty { Text(empty).foregroundStyle(Theme.inkMuted).padding([.horizontal, .bottom], 16) }
            ForEach(rows, id: \.id) { row in
                Rectangle().fill(Theme.line).frame(height: 1)
                Button { go(row.page) } label: {
                    HStack {
                        Text(row.name).foregroundStyle(Theme.ink)
                        Spacer()
                        Text(row.detail).font(.footnote).foregroundStyle(Theme.inkMuted)
                    }
                    .padding(.horizontal, 16).frame(minHeight: 48).contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
        .background(Theme.surface, in: .rect(cornerRadius: 14)).overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.line))
    }
}

struct SettingsPage: View {
    @Binding var group: SettingsGroup

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 0) {
                Text("Settings").font(.serifTitle()).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader).padding(.horizontal, 28).padding(.top, 18)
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
            .background(Theme.paper)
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
