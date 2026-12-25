// People on the iPhone and iPad (plan PY5 to PY8): naming who was in a meeting, the list, the web
// of who meets with whom, and a person's page.

import RecordingKit
import SwiftUI
import VaultKit

private func count(_ n: Int) -> String { "\(n) meeting\(n == 1 ? "" : "s")" }

/// Someone's initial on their folder's colour
struct PersonDot: View {
    let name: String
    let color: Color
    var size: CGFloat = 30
    var body: some View {
        Circle().fill(color).frame(width: size, height: size)
            .overlay(Text(String(name.prefix(1)).uppercased()).font(.system(size: size * 0.42, weight: .semibold)).foregroundStyle(Theme.onAccent))
            .accessibilityHidden(true)
    }
}

// ===== The list and the web =====

enum PeopleSpan: String, CaseIterable {
    case all, year, quarter
    var title: String {
        switch self {
        case .all: "All time"
        case .year: "Past year"
        case .quarter: "Past 3 months"
        }
    }
    var since: Date? {
        switch self {
        case .all: nil
        case .year: Calendar.current.date(byAdding: .year, value: -1, to: Date())
        case .quarter: Calendar.current.date(byAdding: .month, value: -3, to: Date())
        }
    }
}

/// Search, how to show people, and the people themselves. The iPhone's whole tab; on the iPad the
/// list sits beside the chosen person and the web takes the page.
struct PeopleBrowser: View {
    @Environment(VaultStore.self) private var vault
    var selected: String?
    let open: (String) -> Void
    let openMeeting: (VaultMeeting) -> Void
    @State private var preparing = false
    @AppStorage("peopleAsWeb") private var asWeb = false
    @AppStorage("peopleOrder") private var order = PeopleWeb.Order.name
    @AppStorage("peopleByFolder") private var byFolder = false
    @AppStorage("peopleSpan") private var span = PeopleSpan.all
    @State private var folder: String?
    @State private var query = ""

    private var web: PeopleWeb { vault.web(folder: folder, since: span.since) }

    var body: some View {
        let web = web
        VStack(spacing: 10) {
            HStack(spacing: 8) {
                Picker("Show people as", selection: $asWeb) {
                    Text("List").tag(false)
                    Text("Web").tag(true)
                }
                .pickerStyle(.segmented).frame(maxWidth: 220)
                Spacer(minLength: 0)
                options
            }
            .padding(.horizontal, 18)
            if !vault.people.isEmpty {
                BeforeButton { preparing = true }.padding(.horizontal, 18)
            }
            if folder != nil || span != .all {
                HStack {
                    Text([vault.folders.first { $0.id == folder }?.name, span == .all ? nil : span.title].compactMap(\.self).joined(separator: " · "))
                        .font(.footnote).foregroundStyle(Theme.inkMuted)
                    Spacer()
                    Button("Show everyone") { folder = nil; span = .all }.font(.footnote).tint(Theme.accentStrong)
                }
                .padding(.horizontal, 18)
            }
            if vault.people.isEmpty {
                Spacer()
                EmptyPage(title: "No people yet", detail: "Open a meeting and choose Add people. They appear here, with who meets with whom.")
                Spacer()
            } else if asWeb {
                WebPage(web: web.most(40), open: open)
            } else {
                search
                list(web)
            }
        }
        .padding(.top, 10)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .beforeYouMeet($preparing, with: nil, openMeeting: openMeeting)
        // A folder deleted meanwhile is no filter
        .onChange(of: vault.folders.map(\.id)) { _, ids in if let f = folder, !ids.contains(f) { folder = nil } }
    }

    private var options: some View {
        Menu {
            if !asWeb {
                Picker("Sort by", selection: $order) {
                    Text("Name").tag(PeopleWeb.Order.name)
                    Text("Most recent").tag(PeopleWeb.Order.recent)
                    Text("Most meetings").tag(PeopleWeb.Order.most)
                }
                Toggle("Group by folder", isOn: $byFolder)
                Divider()
            }
            Picker("Meetings from", selection: $span) { ForEach(PeopleSpan.allCases, id: \.self) { Text($0.title).tag($0) } }
            if !vault.folders.isEmpty {
                Picker("Folder", selection: $folder) {
                    Text("All folders").tag(String?.none)
                    ForEach(vault.folders, id: \.id) { Text($0.name).tag(Optional($0.id)) }
                }
                .pickerStyle(.menu)
            }
        } label: {
            Image(systemName: "line.3.horizontal.decrease").frame(width: 44, height: 44)
        }
        .tint(Theme.accentStrong).accessibilityLabel("Sort and filter people")
    }

    private var search: some View {
        TextField("Search by name", text: $query, prompt: Text("Search by name...").foregroundStyle(Theme.inkMuted))
            .autocorrectionDisabled()
            .padding(.horizontal, 12).frame(minHeight: 44).overlay(RoundedRectangle(cornerRadius: 8).stroke(Theme.lineStrong)).padding(.horizontal, 18)
    }

    private func list(_ web: PeopleWeb) -> some View {
        let words = query.trimmingCharacters(in: .whitespaces)
        let people = web.sorted(order).filter { words.isEmpty || $0.person.name.range(of: words, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if people.isEmpty {
                    Text(words.isEmpty ? "Nobody is named in these meetings." : "Nobody by that name.").foregroundStyle(Theme.inkMuted).padding(18)
                } else if byFolder {
                    ForEach(vault.folders, id: \.id) { f in section(f.name, color: vault.leafColor(f.id), people.filter { $0.folder == f.id }) }
                    let known = Set(vault.folders.map(\.id))
                    section("Not in a folder", color: Theme.leaf(nil), people.filter { p in p.folder.map { !known.contains($0) } ?? true })
                } else {
                    ForEach(people) { row($0) }
                }
            }
        }
    }

    @ViewBuilder private func section(_ title: String, color: Color, _ people: [PersonInWeb]) -> some View {
        if !people.isEmpty {
            HStack(spacing: 8) {
                LeafShape(color: color, size: 18)
                Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.ink)
                Text("\(people.count)").font(.footnote).foregroundStyle(Theme.inkMuted)
            }
            .padding(.horizontal, 18).padding(.top, 18).padding(.bottom, 6)
            .accessibilityElement(children: .combine).accessibilityAddTraits(.isHeader)
            ForEach(people) { row($0) }
        }
    }

    private func row(_ p: PersonInWeb) -> some View {
        VStack(spacing: 0) {
            Button { open(p.id) } label: {
                HStack(spacing: 12) {
                    PersonDot(name: p.person.name, color: vault.personColor(p.folder))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(p.person.name).font(.body.weight(.medium)).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                        Text(count(p.meetings) + (p.last.map { " · last \(displayDate($0))" } ?? "") + (byFolder ? "" : vault.folderName(p.folder).map { " · \($0)" } ?? "")).font(.footnote).foregroundStyle(Theme.inkMuted)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 18).padding(.vertical, 10)
                .background(p.id == selected ? Theme.surfaceHover : .clear).contentShape(.rect)
            }
            .buttonStyle(.plain).accessibilityAddTraits(p.id == selected ? .isSelected : [])
            Rectangle().fill(Theme.line).frame(height: 1).padding(.leading, 60)
        }
    }
}

/// The web, and below it whoever is chosen
private struct WebPage: View {
    @Environment(VaultStore.self) private var vault
    let web: PeopleWeb
    let open: (String) -> Void
    @State private var chosen: String?

    var body: some View {
        VStack(spacing: 0) {
            if web.links.isEmpty {
                Spacer()
                EmptyPage(title: "No connections yet", detail: "Two people are connected once they are both named in the same meeting.")
                Spacer()
            } else {
                PeopleWebView(web: web, chosen: $chosen)
                legend
                if web.left > 0 {
                    Text("The \(web.people.count) people met most. \(web.left) more are in the list, or choose a folder.")
                        .font(.footnote).foregroundStyle(Theme.inkMuted).multilineTextAlignment(.center).padding(.horizontal, 18).padding(.bottom, 8)
                }
                info
            }
        }
    }

    /// Which colour is which folder, in words
    @ViewBuilder private var legend: some View {
        let used = Set(web.people.compactMap(\.folder)), folders = vault.folders.filter { used.contains($0.id) }
        if !folders.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 14) {
                    ForEach(folders, id: \.id) { f in
                        HStack(spacing: 6) {
                            Circle().fill(vault.leafColor(f.id)).frame(width: 10, height: 10).accessibilityHidden(true)
                            Text(f.name).font(.caption).foregroundStyle(Theme.inkMuted)
                        }
                    }
                }
                .padding(.horizontal, 18).padding(.bottom, 10)
            }
            .scrollIndicators(.hidden).accessibilityElement(children: .combine).accessibilityLabel("Folder colours: \(folders.map(\.name).joined(separator: ", "))")
        }
    }

    private var info: some View {
        HStack(spacing: 12) {
            if let p = web.people.first(where: { $0.id == chosen }) {
                PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: 34)
                VStack(alignment: .leading, spacing: 2) {
                    Text(p.person.name).font(.body.weight(.semibold)).foregroundStyle(Theme.ink)
                    let others = web.meetsWith(p.id).prefix(3).map { "\($0.person.person.name) (\($0.meetings))" }
                    Text(count(p.meetings) + (vault.folderName(p.folder).map { ", mostly in \($0)" } ?? "") + (others.isEmpty ? "" : ". Mostly with " + others.joined(separator: ", "))).font(.footnote).foregroundStyle(Theme.inkMuted)
                }
                Spacer(minLength: 0)
                Button("Open") { open(p.id) }.buttonStyle(.bordered).tint(Theme.accentStrong).accessibilityLabel("Open \(p.person.name)")
            } else {
                Text("Tap someone to see who they meet with.").font(.footnote).foregroundStyle(Theme.inkMuted)
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 18).padding(.vertical, 12).frame(minHeight: 62)
        .background(Theme.surface)
    }
}

struct PeopleWebView: View {
    @Environment(VaultStore.self) private var vault
    let web: PeopleWeb
    @Binding var chosen: String?
    @State private var at: [String: (x: Double, y: Double)] = [:]
    @State private var zoom = 1.0
    @State private var move = CGSize.zero
    @GestureState private var pinch = 1.0
    @GestureState private var drag = CGSize.zero
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// What the places depend on
    private struct Key: Equatable { let size: CGSize, people: [String], links: [PeopleLink] }

    var body: some View {
        GeometryReader { geo in
            let near = Set(web.links.flatMap { $0.a == chosen ? [$0.b] : $0.b == chosen ? [$0.a] : [] } + [chosen].compactMap(\.self))
            ZStack {
                Canvas { canvas, _ in
                    for link in web.links.reversed() {
                        guard let a = at[link.a], let b = at[link.b] else { continue }
                        let lit = chosen == nil || link.a == chosen || link.b == chosen
                        var path = Path()
                        path.move(to: CGPoint(x: a.x, y: a.y))
                        // Bowed, as drawn by hand, and not through the middle of everything
                        path.addQuadCurve(
                            to: CGPoint(x: b.x, y: b.y),
                            control: CGPoint(x: (a.x + b.x) / 2 + (b.y - a.y) * 0.12, y: (a.y + b.y) / 2 - (b.x - a.x) * 0.12))
                        canvas.stroke(path, with: .color(lit ? Theme.lineStrong.opacity(chosen == nil ? 0.5 : 0.9) : Theme.line.opacity(0.7)),
                                      style: StrokeStyle(lineWidth: 1 + min(6, Double(link.meetings) * 0.9), lineCap: .round))
                    }
                }
                .accessibilityHidden(true)
                ForEach(web.sorted(.most)) { p in
                    if let place = at[p.id] { person(p, lit: chosen == nil || near.contains(p.id)).position(x: place.x, y: place.y) }
                }
            }
            .scaleEffect(zoom * pinch)
            .offset(x: move.width + drag.width, y: move.height + drag.height)
            .frame(width: geo.size.width, height: geo.size.height)
            .contentShape(.rect)
            .onTapGesture { chosen = nil }
            .gesture(
                MagnifyGesture().updating($pinch) { value, state, _ in state = value.magnification }
                    .onEnded { zoom = min(4, max(1, zoom * $0.magnification)); settle(geo.size) }
                    .simultaneously(with: DragGesture(minimumDistance: 8).updating($drag) { value, state, _ in if zoom > 1 { state = value.translation } }
                        .onEnded { if zoom > 1 { move.width += $0.translation.width; move.height += $0.translation.height; settle(geo.size) } }))
            .onChange(of: Key(size: geo.size, people: web.people.map(\.id), links: web.links), initial: true) { _, key in
                at = webLayout(web, width: key.size.width, height: key.size.height)
                if let c = chosen, at[c] == nil { chosen = nil }
            }
        }
        .clipped()
        .overlay(alignment: .topTrailing) {
            if zoom > 1 {
                Button("Show all") { zoom = 1; move = .zero }.font(.footnote).buttonStyle(.bordered).tint(Theme.accentStrong).padding(10)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("People web")
        .accessibilityZoomAction { action in zoom = action.direction == .zoomIn ? min(4, zoom * 1.5) : max(1, zoom / 1.5); if zoom == 1 { move = .zero } }
    }

    /// The drawing never leaves the window
    private func settle(_ size: CGSize) {
        let (x, y) = (size.width * (zoom - 1) / 2, size.height * (zoom - 1) / 2)
        move = CGSize(width: min(x, max(-x, move.width)), height: min(y, max(-y, move.height)))
    }

    private func person(_ p: PersonInWeb, lit: Bool) -> some View {
        let r = webRadius(p.meetings)
        return Button {
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { chosen = chosen == p.id ? nil : p.id }
        } label: {
            PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: r * 2)
                .overlay(Circle().stroke(chosen == p.id ? Theme.ink : Theme.paper, lineWidth: 2))
                .opacity(lit ? 1 : 0.35)
                // Paper under it, so a faded person does not show the lines behind
                .background(Theme.paper, in: .circle)
                .background(alignment: .top) {
                    Text(p.person.name.split(separator: " ").first.map(String.init) ?? p.person.name)
                        .font(.system(size: 11, weight: .medium)).foregroundStyle(lit ? Theme.ink : Theme.inkMuted).lineLimit(1).fixedSize()
                        .padding(.horizontal, 3).background(Theme.paper.opacity(0.8), in: .capsule)
                        .offset(y: r * 2 + 2)
                }
                .frame(width: max(44, r * 2), height: max(44, r * 2)).contentShape(.circle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(p.person.name), \(count(p.meetings))")
        .accessibilityAddTraits(chosen == p.id ? .isSelected : [])
    }
}

// ===== A person =====

struct PersonDetail: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    /// As it was opened; `samePeople` may have made it one with another since
    let id: String
    let openPerson: (String) -> Void
    let openMeeting: (VaultMeeting) -> Void
    @State private var newName: String?
    @State private var preparing = false
    @State private var agreed: [Agreed] = []

    /// Whose device this is, for what their notes say "me" took on
    @AppStorage(mePersonKey) private var me = ""

    private struct Agreed: Sendable { let meeting: VaultMeeting; let promise: Promised }
    private struct AgreedKey: Equatable { let id: String; let me: String; let people: [String]; let meetings: [String] }

    var body: some View {
        let web = vault.web, id = samePeople(vault.people)[id] ?? id
        if let p = web.people.first(where: { $0.id == id }) {
            let meetings = vault.meetings(with: id)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(spacing: 14) {
                        PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: 44)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(p.person.name).font(.serifTitle(28)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader)
                            Text([count(p.meetings), vault.folders.first { $0.id == p.folder }.map { "mostly in \($0.name)" }].compactMap(\.self).joined(separator: ", "))
                                .font(.subheadline).foregroundStyle(Theme.inkMuted)
                        }
                        Spacer(minLength: 0)
                        if p.person.updatedBy == phoneDeviceID() {
                            Button { newName = p.person.name } label: { Image(systemName: "pencil").frame(width: 44, height: 44) }
                                .tint(Theme.accentStrong).accessibilityLabel("Rename \(p.person.name)")
                        }
                    }
                    BeforeButton { preparing = true }
                    if !p.person.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Card { VStack(alignment: .leading, spacing: 8) { Text("Notes").font(.headline).foregroundStyle(Theme.ink); MarkdownBlocks(text: p.person.body) } }
                    }
                    promised
                    let others = web.meetsWith(id)
                    if !others.isEmpty {
                        group("Meets most with") {
                            ForEach(others.prefix(8), id: \.person.id) { o in
                                line { openPerson(o.person.id) } label: {
                                    PersonDot(name: o.person.person.name, color: vault.personColor(o.person.folder), size: 26)
                                    Text(o.person.person.name).foregroundStyle(Theme.ink)
                                    Spacer()
                                    Text("\(count(o.meetings)) together").font(.footnote).foregroundStyle(Theme.inkMuted)
                                }
                            }
                        }
                    }
                    group("Meetings") {
                        if meetings.isEmpty { Text("No meetings.").foregroundStyle(Theme.inkMuted).padding([.horizontal, .bottom], 16) }
                        ForEach(meetings) { m in
                            line { openMeeting(m) } label: {
                                MeetingLeaf(meeting: m, size: 24)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(meetingLabel(m.note).title).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                                    if let folder = vault.folderName(vault.home(of: m)) { Text(folder).font(.footnote).foregroundStyle(Theme.inkMuted) }
                                }
                                Spacer()
                                Text(shortDate(meetingLabel(m.note))).font(.footnote).foregroundStyle(Theme.inkMuted)
                            }
                        }
                    }
                }
                .padding(20).frame(maxWidth: 760).frame(maxWidth: .infinity)
            }
            .beforeYouMeet($preparing, with: id, openMeeting: openMeeting)
            // Every summary in the library is read, so away from the screen's own work
            .task(id: AgreedKey(id: id, me: me, people: vault.people.map { "\($0.id) \($0.rev)" }, meetings: vault.allMeetings.map { "\($0.id) \($0.note.rev)" })) {
                let (me, people, all) = (me.isEmpty ? nil : me, vault.people, vault.allMeetings)
                let found = await Task.detached {
                    let names = NamesKnown(people)
                    let there = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
                    let theirs = newestFirst(all).flatMap { VaultKit.promised(in: $0.note, me: me, names: names).filter { !$0.done && $0.by.contains(id) } }
                    return lateFirst(theirs).prefix(20).compactMap { p in there[p.meeting].map { Agreed(meeting: $0, promise: p) } }
                }.value
                if !Task.isCancelled { agreed = found }
            }
            .alert("Person's name", isPresented: Binding(get: { newName != nil }, set: { if !$0 { newName = nil } })) {
                TextField("Name", text: Binding(get: { newName ?? "" }, set: { newName = $0 }))
                Button("Cancel", role: .cancel) {}
                Button("Save") { if let name = newName { Task { await housekeeper.renamePerson(id, to: name, vault: vault) } } }
            }
        } else {
            EmptyPage(title: "Nobody here", detail: "This person is no longer in your library.").frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// What they agreed to do, from every summary and the typed notes, late ones first, then the newest meeting
    @ViewBuilder private var promised: some View {
        if !agreed.isEmpty {
            group("Agreed to do") {
                ForEach(Array(agreed.enumerated()), id: \.offset) { _, i in
                    line { openMeeting(i.meeting) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(i.promise.item.task).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                            Text([dueText(i.promise), i.meeting.note.title].compactMap(\.self).joined(separator: " · ")).font(.footnote).foregroundStyle(Theme.inkMuted)
                        }
                        Spacer(minLength: 0)
                    }
                }
            }
        }
    }

    private func line<L: View>(_ action: @escaping () -> Void, @ViewBuilder label: () -> L) -> some View {
        VStack(spacing: 0) {
            Rectangle().fill(Theme.line).frame(height: 1)
            Button(action: action) { HStack(spacing: 10) { label() }.padding(.horizontal, 16).padding(.vertical, 8).frame(minHeight: 46).contentShape(.rect) }
                .buttonStyle(.plain)
        }
    }

    private func group<C: View>(_ title: String, @ViewBuilder content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.headline).foregroundStyle(Theme.ink).padding(16).accessibilityAddTraits(.isHeader)
            content()
        }
        .background(Theme.surface, in: .rect(cornerRadius: 14)).overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.line))
    }
}

/// The iPhone's People tab
struct PeopleView: View {
    private struct PersonRoute: Hashable { let id: String }
    private struct MeetingRoute: Hashable { let id: String }
    @Environment(VaultStore.self) private var vault
    @State private var person: PersonRoute?
    @State private var meeting: VaultMeeting?

    var body: some View {
        PeopleBrowser(open: { person = PersonRoute(id: $0) }, openMeeting: { meeting = $0 })
            .background(Theme.paper)
            .navigationTitle("People").navigationBarTitleDisplayMode(.inline)
            .navigationDestination(item: $person) { PhonePerson(id: $0.id) }
            .navigationDestination(isPresented: Binding(get: { meeting != nil }, set: { if !$0 { meeting = nil } })) { if let meeting { MeetingView(meeting: meeting) } }
    }
}

private struct PhonePerson: View {
    let id: String
    @State private var next: String?
    @State private var meeting: VaultMeeting?

    var body: some View {
        PersonDetail(id: id, openPerson: { next = $0 }, openMeeting: { meeting = $0 })
            .background(Theme.paper)
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(isPresented: Binding(get: { next != nil }, set: { if !$0 { next = nil } })) { if let next { PhonePerson(id: next) } }
            .navigationDestination(isPresented: Binding(get: { meeting != nil }, set: { if !$0 { meeting = nil } })) { if let meeting { MeetingView(meeting: meeting) } }
    }
}

/// The iPad's People page: the list beside the chosen person, or the web across the page
struct PeoplePage: View {
    @Environment(VaultStore.self) private var vault
    @AppStorage("peopleAsWeb") private var asWeb = false
    let selected: String?
    let width: Double
    let go: (Page) -> Void
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        let both = WorkspaceLayout.splits(width, largeText: textSize.isAccessibilitySize) && !asWeb
        HStack(spacing: 0) {
            if both || selected == nil {
                VStack(alignment: .leading, spacing: 4) {
                    Label("People", systemImage: "person.2").font(.serif(.title2).weight(.semibold)).foregroundStyle(Theme.ink)
                        .accessibilityAddTraits(.isHeader).padding(.horizontal, 18).padding(.top, 18)
                    PeopleBrowser(selected: selected, open: { go(.people($0)) }, openMeeting: { go(.meeting($0.id)) })
                }
                .frame(width: both ? 320 : nil).frame(maxWidth: both ? nil : .infinity)
                if both { Rectangle().fill(Theme.line).frame(width: 1).ignoresSafeArea() }
            }
            if let selected {
                VStack(alignment: .leading, spacing: 0) {
                    if !both { Button("All people", systemImage: "chevron.left") { go(.people(nil)) }.tint(Theme.accentStrong).padding([.horizontal, .top], 20).frame(minHeight: 44) }
                    PersonDetail(id: selected, openPerson: { go(.people($0)) }, openMeeting: { go(.meeting($0.id)) })
                }
            } else if both, !vault.people.isEmpty {
                EmptyPage(title: "Choose a person", detail: "Their meetings, and who they meet with, show here.").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }
}

// ===== Naming =====

/// Who was in a meeting, under its title, and the way to say so
struct WhoWasThere: View {
    @Environment(VaultStore.self) private var vault
    let meeting: VaultMeeting
    let mine: Bool
    /// The meeting when it is new and has no file yet
    var unwritten: VaultMeeting?
    @State private var naming = false

    var body: some View {
        let names = meeting.note.speakers.filter { $0.person != nil }.map { vault.speakerName($0.slot, in: meeting.note) }
        // Not while the transcript is on its way: its voices are not known yet
        if mine, !awaitsTranscript(meeting) {
            Button { naming = true } label: {
                Label(names.isEmpty ? "Add people" : names.joined(separator: ", "), systemImage: names.isEmpty ? "person.badge.plus" : "person.2")
                    .multilineTextAlignment(.leading).lineLimit(2)
            }
            .font(.subheadline).foregroundStyle(Theme.accentStrong).frame(minHeight: 32)
            .accessibilityHint("Say who was in this meeting")
            .sheet(isPresented: $naming) { NamePeople(meeting: meeting, unwritten: unwritten) }
        } else if !names.isEmpty {
            Label(names.joined(separator: ", "), systemImage: "person.2").font(.subheadline).foregroundStyle(Theme.inkMuted).lineLimit(2)
        }
    }
}

private struct NamePeople: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.dismiss) private var dismiss
    let meeting: VaultMeeting
    let unwritten: VaultMeeting?
    private enum Choice: Hashable { case voice(Int64, in: String?), someone }
    @State private var choosing: Choice?

    var body: some View {
        let current = vault.meeting(meeting.id) ?? meeting
        let heard = Set((current.segments ?? []).compactMap(\.speaker)).sorted()
        let added = current.note.speakers.filter { !heard.contains($0.slot) }
        NavigationStack {
            List {
                if !heard.isEmpty {
                    Section("Voices in the recording") {
                        ForEach(heard, id: \.self) { slot in
                            let known = current.note.speakers.first { $0.slot == slot }?.person != nil
                            Button { choosing = .voice(slot, in: current.note.transcript?.sha256) } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        SpeakerChip(name: vault.speakerName(slot, in: current.note), slot: slot)
                                        Spacer()
                                        Text(known ? "Change" : "Who is this?").font(.footnote).foregroundStyle(Theme.accentStrong)
                                    }
                                    if let said = longestLine(slot, current.segments ?? []) { Text("\u{201C}\(said)\u{201D}").font(.footnote).foregroundStyle(Theme.inkMuted).lineLimit(2) }
                                }
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                            .swipeActions { if known { Button("Remove the name") { remove(slot, current) }.tint(Theme.accentStrong) } }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
                Section {
                    ForEach(added, id: \.slot) { person in
                        HStack {
                            let name = vault.speakerName(person.slot, in: current.note)
                            Text(name).foregroundStyle(Theme.ink)
                            Spacer()
                            Button { remove(person.slot, current) } label: { Image(systemName: "xmark").frame(width: 44, height: 32) }
                                .buttonStyle(.borderless).tint(Theme.inkMuted).accessibilityLabel("Remove \(name)")
                        }
                    }
                    Button("Add someone", systemImage: "person.badge.plus") { choosing = .someone }.tint(Theme.accentStrong)
                } header: {
                    Text(heard.isEmpty ? "Who was there" : "Also there")
                } footer: {
                    Text("Names stay in your library. They build the People web.")
                }
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden).background(Theme.paper)
            .navigationTitle("People in this meeting").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .navigationDestination(item: $choosing) { choice in
                let (slot, heardIn): (Int64?, String?) = if case let .voice(s, sha) = choice { (s, sha) } else { (nil, nil) }
                ChoosePerson(meeting: current, title: slot == nil ? "Add someone" : "Who is this?") { name in
                    Task { await housekeeper.name(current, slot: slot, heardIn: heardIn, as: name, unwritten: unwritten, vault: vault) }
                }
            }
        }
        .tint(Theme.accentStrong)
    }

    private func remove(_ slot: Int64, _ meeting: VaultMeeting) {
        Task { await housekeeper.unname(meeting, slot: slot, vault: vault) }
    }

    private func longestLine(_ slot: Int64, _ segments: [Segment]) -> String? {
        segments.filter { $0.speaker == slot }.max { $0.text.count < $1.text.count }?.text
    }
}

private struct ChoosePerson: View {
    @Environment(VaultStore.self) private var vault
    @Environment(\.dismiss) private var dismiss
    let meeting: VaultMeeting
    let title: String
    let choose: (String) -> Void
    @State private var typed = ""
    @FocusState private var typing: Bool

    var body: some View {
        let web = vault.web
        let name = personName(typed)
        // People from this folder first, then the ones met most
        let folder = vault.home(of: meeting)
        let same = samePeople(vault.people)
        let there = Set(meeting.note.speakers.compactMap { $0.person.flatMap { same[$0] } })
        let all = web.sorted(.most)
        let sorted = all.filter { folder != nil && $0.folder == folder } + all.filter { folder == nil || $0.folder != folder }
        let shown = sorted.filter { !there.contains($0.id) && (name == nil || $0.person.name.range(of: name!, options: [.caseInsensitive, .diacriticInsensitive]) != nil) }
        List {
            Section {
                TextField("Name", text: $typed).focused($typing).autocorrectionDisabled().textInputAutocapitalization(.words).submitLabel(.done)
                    .onSubmit { if let name { pick(name) } }
                if let name, !all.contains(where: { $0.person.name.lowercased() == name.lowercased() }) {
                    Button("Add \u{201C}\(name)\u{201D}", systemImage: "plus") { pick(name) }.tint(Theme.accentStrong)
                }
            }
            .listRowBackground(Theme.surface)
            if !shown.isEmpty {
                Section("People you know") {
                    ForEach(shown.prefix(30)) { p in
                        Button { pick(p.person.name) } label: {
                            HStack(spacing: 12) {
                                PersonDot(name: p.person.name, color: vault.personColor(p.folder), size: 26)
                                Text(p.person.name).foregroundStyle(Theme.ink)
                            }
                        }
                    }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden).background(Theme.paper)
        .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
        .onAppear { typing = all.isEmpty }
    }

    private func pick(_ name: String) {
        choose(name)
        dismiss()
    }
}
