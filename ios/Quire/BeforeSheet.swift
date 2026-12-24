// Before you meet (a prototype), on the iPhone and iPad: choose who, and one sheet says where you
// left off. It is read from the summaries and typed notes on this device; no AI is asked and nothing is sent.

import RecordingKit
import SwiftUI
import VaultKit

/// Which person this device belongs to. Kept here only: the library does not say
let mePersonKey = "mePerson"

struct BeforeButton: View {
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: "clock.arrow.circlepath").foregroundStyle(Theme.accentStrong).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text("Before you meet").font(.body.weight(.medium)).foregroundStyle(Theme.ink)
                    Text("See where you left off").font(.footnote).foregroundStyle(Theme.inkMuted)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.footnote).foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
            }
            .padding(.horizontal, 14).padding(.vertical, 8).frame(minHeight: 52)
            .background(Theme.surface, in: .rect(cornerRadius: 12)).overlay(RoundedRectangle(cornerRadius: 12).stroke(Theme.line)).contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

extension View {
    /// The sheet; a meeting tapped in it opens once the sheet has gone
    func beforeYouMeet(_ shown: Binding<Bool>, with person: String?, openMeeting: @escaping (VaultMeeting) -> Void) -> some View {
        modifier(BeforePresenter(shown: shown, person: person, openMeeting: openMeeting))
    }
}

private struct BeforePresenter: ViewModifier {
    @Binding var shown: Bool
    let person: String?
    let openMeeting: (VaultMeeting) -> Void
    @State private var next: VaultMeeting?

    func body(content: Content) -> some View {
        content.sheet(isPresented: $shown, onDismiss: { if let next { openMeeting(next) }; next = nil }) {
            BeforeSheet(chosen: person.map { [$0] } ?? []) { next = $0; shown = false }
        }
    }
}

private struct BeforeSheet: View {
    @Environment(VaultStore.self) private var vault
    @Environment(\.dismiss) private var dismiss
    @AppStorage(mePersonKey) private var me = ""
    @State var chosen: [String]
    let openMeeting: (VaultMeeting) -> Void
    @State private var before: BeforeYouMeet?
    @State private var choosing = false

    /// Before "Show all"
    private static let few = 5

    private struct Key: Equatable { let chosen: [String]; let me: String; let people: [String]; let meetings: [String] }

    private var mine: String? { me.isEmpty ? nil : samePeople(vault.people)[me] }

    var body: some View {
        let web = vault.web
        let names = Dictionary(web.people.map { ($0.id, $0.person.name) }, uniquingKeysWith: { a, _ in a })
        let who = chosen.compactMap { names[$0] }
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    people(web, names)
                    if who.isEmpty {
                        Text("Choose who you are about to meet.").foregroundStyle(Theme.inkMuted)
                    } else if let before {
                        found(before, who: who, web: web)
                    } else {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                    Text(here("Read from the summaries and notes on this iPhone. Nothing is sent.")).font(.footnote).foregroundStyle(Theme.inkMuted)
                }
                .padding(20).frame(maxWidth: 760).frame(maxWidth: .infinity)
            }
            .background(Theme.paper)
            .navigationTitle("Before you meet").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .navigationDestination(isPresented: $choosing) { BeforePeople(web: web, me: mine, chosen: $chosen) }
        }
        .tint(Theme.accentStrong)
        // Every summary in the library is read, so away from the screen's own work
        .task(id: Key(chosen: chosen, me: me, people: vault.people.map { "\($0.id) \($0.rev)" }, meetings: vault.allMeetings.map { "\($0.id) \($0.note.rev)" })) {
            let (asked, me, people, all) = (chosen, mine, vault.people, vault.allMeetings)
            let found = await Task.detached { BeforeYouMeet(asked, me: me, people: people, notes: newestFirst(all).map(\.note)) }.value
            if !Task.isCancelled { before = found }
        }
        .onAppear { choosing = chosen.isEmpty }
    }

    private func people(_ web: PeopleWeb, _ names: [String: String]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(web.people.filter { chosen.contains($0.id) }) { p in
                HStack(spacing: 12) {
                    PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: 40)
                    Text(p.person.name).font(.serifTitle(24)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                }
            }
            Button(chosen.isEmpty ? "Choose people" : "Change who", systemImage: "person.badge.plus") { choosing = true }.font(.subheadline).frame(minHeight: 44)
        }
    }

    @ViewBuilder private func found(_ b: BeforeYouMeet, who: [String], web: PeopleWeb) -> some View {
        let several = who.count > 1
        let last = b.together.first.flatMap { vault.meeting($0) }
        if let last {
            VStack(alignment: .leading, spacing: 8) {
                Text("\(b.together.count) meeting\(b.together.count == 1 ? "" : "s") together. The last one:").font(.subheadline).foregroundStyle(Theme.inkMuted)
                Button { openMeeting(last) } label: {
                    HStack(spacing: 10) {
                        MeetingLeaf(meeting: last, size: 24)
                        Text(meetingLabel(last.note).title).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                        Text(shortDate(meetingLabel(last.note))).font(.footnote).foregroundStyle(Theme.inkMuted)
                    }
                    .frame(minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        } else {
            Text(several ? "No meeting yet with all of them." : "No meeting together yet.").font(.subheadline).foregroundStyle(Theme.inkMuted)
        }
        Promises(title: several ? "They agreed to" : "\(who[0]) agreed to", promises: b.theirs, showOwner: several, few: Self.few, open: open)
        if let mine, web.people.contains(where: { $0.id == mine }) {
            Promises(title: "You agreed to", promises: b.yours, showOwner: false, few: Self.few, open: open)
            HStack(spacing: 6) {
                Text("You are \(web.people.first { $0.id == mine }?.person.name ?? "").").foregroundStyle(Theme.inkMuted)
                Button("Not you?") { me = "" }.frame(minHeight: 44)
            }
            .font(.footnote)
        } else {
            // A line written for "me" is known without asking
            if !b.yours.isEmpty { Promises(title: "You agreed to", promises: b.yours, showOwner: false, few: Self.few, open: open) }
            whoAreYou(web, more: !b.yours.isEmpty)
        }
        if !b.opening.isEmpty {
            Card {
                VStack(alignment: .leading, spacing: 6) {
                    Text("From your last notes").font(.headline).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                    ForEach(Array(b.opening.enumerated()), id: \.offset) { _, line in Text(line).foregroundStyle(Theme.ink) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        if !b.earlier.isEmpty {
            Card {
                VStack(alignment: .leading, spacing: 14) {
                    Text("What was decided").font(.headline).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                    ForEach(b.earlier) { e in
                        VStack(alignment: .leading, spacing: 6) {
                            if let m = vault.meeting(e.id) {
                                Button("\(meetingLabel(m.note).title), \(shortDate(meetingLabel(m.note)))") { openMeeting(m) }.font(.subheadline).multilineTextAlignment(.leading)
                            }
                            ForEach(Array(e.decisions.enumerated()), id: \.offset) { _, d in
                                HStack(alignment: .firstTextBaseline, spacing: 8) {
                                    Text("•").accessibilityHidden(true)
                                    Text(d)
                                }
                                .foregroundStyle(Theme.ink)
                            }
                        }
                    }
                }
            }
        }
    }

    private func open(_ id: String) { if let m = vault.meeting(id) { openMeeting(m) } }

    /// Asked once, for "You agreed to"
    private func whoAreYou(_ web: PeopleWeb, more: Bool) -> some View {
        Card {
            VStack(alignment: .leading, spacing: 8) {
                Text(more ? "Your name in summaries" : "You agreed to").font(.headline).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                Text(more ? "Say which name is yours to see what they say you agreed to too." : "Say which name is yours to see your side.").font(.subheadline).foregroundStyle(Theme.inkMuted)
                Menu("Which one is you?") {
                    ForEach(web.sorted(.most).filter { !chosen.contains($0.id) }.prefix(30)) { p in Button(p.person.name) { me = p.id } }
                }
                .frame(minHeight: 44)
            }
        }
    }
}

/// "Due Friday" as written, or the day itself once that has passed
func dueText(_ p: Promised) -> String? {
    if let day = p.day { return "Late, due \(day.formatted(.dateTime.month(.abbreviated).day()))" }
    return p.item.due.map { "Due \($0)" }
}

private struct Promises: View {
    let title: String
    let promises: [Promised]
    let showOwner: Bool
    let few: Int
    let open: (String) -> Void
    @Environment(VaultStore.self) private var vault
    @State private var all = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.headline).foregroundStyle(Theme.ink).padding(16).accessibilityAddTraits(.isHeader)
            if promises.isEmpty { Text("Nothing in the summaries or notes.").foregroundStyle(Theme.inkMuted).padding([.horizontal, .bottom], 16) }
            ForEach(all ? promises : Array(promises.prefix(few))) { p in
                Rectangle().fill(Theme.line).frame(height: 1)
                Button { open(p.meeting) } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(p.item.task).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                        Text(about(p)).font(.footnote).foregroundStyle(p.late ? Theme.accentStrong : Theme.inkMuted).multilineTextAlignment(.leading)
                    }
                    .padding(.horizontal, 16).padding(.vertical, 8).frame(maxWidth: .infinity, minHeight: 46, alignment: .leading).contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
            if !all, promises.count > few {
                Rectangle().fill(Theme.line).frame(height: 1)
                Button("Show all \(promises.count)") { all = true }.font(.subheadline).padding(.horizontal, 16).frame(minHeight: 46)
            }
        }
        .background(Theme.surface, in: .rect(cornerRadius: 14)).overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.line))
    }

    private func about(_ p: Promised) -> String {
        let meeting = vault.meeting(p.meeting).map { m in "\(meetingLabel(m.note).title), \(shortDate(meetingLabel(m.note)))" }
        return [showOwner ? p.item.owner : nil, dueText(p), meeting].compactMap(\.self).joined(separator: " · ")
    }
}

/// Who is about to be met, the people met last first
private struct BeforePeople: View {
    let web: PeopleWeb
    let me: String?
    @Binding var chosen: [String]
    @Environment(VaultStore.self) private var vault
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    var body: some View {
        let words = query.trimmingCharacters(in: .whitespaces)
        let people = web.sorted(.recent).filter { $0.id != me && (words.isEmpty || $0.person.name.range(of: words, options: [.caseInsensitive, .diacriticInsensitive]) != nil) }
        List {
            Section {
                if people.isEmpty { Text(words.isEmpty ? "Nobody else is named yet." : "Nobody by that name.").foregroundStyle(Theme.inkMuted) }
                ForEach(people) { p in
                    let on = chosen.contains(p.id)
                    Button { if on { chosen.removeAll { $0 == p.id } } else { chosen.append(p.id) } } label: {
                        HStack(spacing: 12) {
                            PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: 28)
                            Text(p.person.name).foregroundStyle(Theme.ink)
                            Spacer(minLength: 0)
                            if on { Image(systemName: "checkmark").foregroundStyle(Theme.accentStrong).accessibilityHidden(true) }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
                }
            }
            .listRowBackground(Theme.surface)
        }
        .searchable(text: $query, prompt: "Search by name")
        .scrollContentBackground(.hidden).background(Theme.paper)
        .navigationTitle("Who are you meeting?").navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Show") { dismiss() }.disabled(chosen.isEmpty) } }
    }
}
