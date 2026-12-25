// Promises, on the iPhone and iPad: what everyone agreed to do, in every meeting, to tick when it is
// done (the desktop's page). Read from the notes and summaries on this device; no AI is asked.

import RecordingKit
import SwiftUI
import VaultKit

/// Ticks no note can hold: what a summary says, and other devices' notes. On this device only.
@MainActor
@Observable
final class PromiseTicks {
    static let shared = PromiseTicks()
    private static let key = "promisesDone"
    private(set) var done = Set(UserDefaults.standard.stringArray(forKey: PromiseTicks.key) ?? [])
    func set(_ key: String, _ yes: Bool) {
        if yes { done.insert(key) } else { done.remove(key) }
        UserDefaults.standard.set(done.sorted(), forKey: Self.key)
    }
}

/// Reads the promises again when a meeting, a person or "which one is you" changed
private struct ReadsPromises: ViewModifier {
    @Environment(VaultStore.self) private var vault
    @AppStorage(mePersonKey) private var me = ""
    @Binding var book: PromiseBook?
    private struct Key: Equatable { let me: String; let people: [String]; let meetings: [String] }

    func body(content: Content) -> some View {
        // Every summary in the library is read, so away from the screen's own work
        content.task(id: Key(me: me, people: vault.people.map { "\($0.id) \($0.rev)" }, meetings: vault.allMeetings.map { "\($0.id) \($0.note.rev)" })) {
            let (me, people, all) = (me.isEmpty ? nil : me, vault.people, vault.allMeetings)
            let read = await Task.detached { PromiseBook(me: me, people: people, notes: newestFirst(all).map(\.note)) }.value
            if !Task.isCancelled { book = read }
        }
    }
}

/// How far back the page looks before it is asked for more
private let promiseDays = 90.0
private func promisesSince() -> Date { Date().addingTimeInterval(-promiseDays * 86_400) }

/// The iPhone's Home: how many are open
struct PromisesRow: View {
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(VaultStore.self) private var vault
    @State private var book: PromiseBook?
    var body: some View {
        let open = book.map { book in
            let kept = Kept(vault: vault, housekeeper: housekeeper)
            return book.groups(since: promisesSince()) { !kept.isDone($0) }.reduce(0) { $0 + $1.promises.count }
        }
        HomeRow(title: "Promises", detail: open.map { $0 == 0 ? "None open" : "\($0) open" }, opens: true)
            .modifier(ReadsPromises(book: $book))
    }
}

/// Where every promise's tick is kept, worked out once for a whole list
@MainActor
private struct Kept {
    let meetings: [String: VaultMeeting]
    private let mine: Set<String>
    private let ticks = PromiseTicks.shared.done
    init(vault: VaultStore, housekeeper: Housekeeper) {
        let all = vault.allMeetings
        meetings = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        mine = Set(all.filter { housekeeper.isPhoneMeeting($0.note) }.map(\.id))
    }
    /// Whether this device's notes hold it
    func inNotes(_ p: Promised) -> Bool { p.line != nil && mine.contains(p.meeting) }
    func isDone(_ p: Promised) -> Bool { p.done || (!inNotes(p) && ticks.contains(PromiseBook.key(p))) }
}

struct PhonePromises: View {
    @State private var person: String?
    @State private var meeting: VaultMeeting?
    var body: some View {
        PromisesPage(openMeeting: { meeting = $0 }, openPerson: { person = $0 })
            .navigationTitle("Promises").navigationBarTitleDisplayMode(.inline)
            .navigationDestination(isPresented: Binding(get: { person != nil }, set: { if !$0 { person = nil } })) { if let person { PhonePerson(id: person) } }
            .navigationDestination(isPresented: Binding(get: { meeting != nil }, set: { if !$0 { meeting = nil } })) { if let meeting { MeetingView(meeting: meeting) } }
    }
}

struct PromisesPage: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    let openMeeting: (VaultMeeting) -> Void
    let openPerson: (String) -> Void
    /// The iPad's page has no title bar
    var titled = false
    @State private var book: PromiseBook?
    @State private var showDone = false
    @State private var everyMeeting = false
    /// Ticked while the page is open: they stay where they are, to be taken back
    @State private var justTicked: Set<String> = []
    /// On the way to the file
    @State private var going: [String: Bool] = [:]
    @State private var refused: (key: String, why: String)?
    /// Under the words, past the tick box, which grows with the text
    @ScaledMetric(relativeTo: .title3) private var indent = 34.0

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                if titled { Text("Promises").font(.serif(.largeTitle)).foregroundStyle(Theme.ink).accessibilityAddTraits(.isHeader) }
                if let book { found(book) } else { ProgressView().frame(maxWidth: .infinity).padding(.top, 60) }
            }
            .padding(20).frame(maxWidth: 760).frame(maxWidth: .infinity)
        }
        .background(Theme.paper)
        .modifier(ReadsPromises(book: $book))
    }

    @ViewBuilder private func found(_ book: PromiseBook) -> some View {
        let names = Dictionary(vault.people.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let kept = Kept(vault: vault, housekeeper: housekeeper)
        let shown = { (p: Promised) in showDone || justTicked.contains(PromiseBook.key(p)) || !isDone(p, kept) }
        let groups = book.groups(since: everyMeeting ? nil : promisesSince(), names: names, shown: shown)
        let older = everyMeeting ? 0 : book.all.filter(shown).count - groups.reduce(0) { $0 + $1.promises.count }
        if book.all.isEmpty {
            EmptyPage(title: "No promises yet", detail: "In a meeting\u{2019}s notes, use Promise to mark a line. Action items in summaries show here too.").frame(maxWidth: .infinity)
        } else {
            Text("What everyone agreed to do, from your notes and summaries.").foregroundStyle(Theme.inkMuted)
            Toggle("Show done", isOn: $showDone).tint(Theme.accentStrong).foregroundStyle(Theme.ink).frame(minHeight: 44)
            if groups.isEmpty { EmptyPage(title: "Nothing open", detail: older > 0 ? "What is older than 90 days is not shown." : "Everything here is done.").frame(maxWidth: .infinity) }
            ForEach(groups) { group($0, kept) }
            if older > 0 { Button("Show \(older) older") { everyMeeting = true }.font(.subheadline).frame(minHeight: 44) }
            Text(here("A tick on a line of your notes changes the notes too. Other ticks stay on this iPhone.")).font(.footnote).foregroundStyle(Theme.inkMuted)
        }
    }

    private func group(_ g: PromiseGroup, _ kept: Kept) -> some View {
        // Only what is open, so a tick is seen to count
        let open = g.promises.filter { !isDone($0, kept) }.count
        return VStack(alignment: .leading, spacing: 0) {
            HStack {
                if let person = g.person {
                    Button { openPerson(person) } label: {
                        HStack(spacing: 6) {
                            Text(g.name).font(.headline).foregroundStyle(Theme.ink).multilineTextAlignment(.leading)
                            Image(systemName: "chevron.right").font(.footnote).foregroundStyle(Theme.inkMuted).accessibilityHidden(true)
                        }
                        .frame(minHeight: 44).contentShape(.rect)
                    }
                    .buttonStyle(.plain).accessibilityAddTraits(.isHeader)
                } else {
                    Text(g.name).font(.headline).foregroundStyle(Theme.ink).frame(minHeight: 44).accessibilityAddTraits(.isHeader)
                }
                Spacer(minLength: 8)
                Text(open == 0 ? "Done" : "\(open)").font(.subheadline.monospacedDigit()).foregroundStyle(Theme.inkMuted)
                    .accessibilityLabel(open == 0 ? "All done" : "\(open) open")
            }
            .padding(.horizontal, 16)
            ForEach(g.promises) { p in
                Rectangle().fill(Theme.line).frame(height: 1)
                row(p, kept)
            }
        }
        .background(Theme.surface, in: .rect(cornerRadius: 14)).overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.line))
    }

    private func isDone(_ p: Promised, _ kept: Kept) -> Bool { going[PromiseBook.key(p)] ?? kept.isDone(p) }

    private func row(_ p: Promised, _ kept: Kept) -> some View {
        let done = isDone(p, kept), key = PromiseBook.key(p), due = done ? nil : dueText(p)
        return VStack(alignment: .leading, spacing: 0) {
            Button { tick(p, !done) } label: {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Image(systemName: done ? "checkmark.square.fill" : "square").font(.title3).foregroundStyle(Theme.accentStrong)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(p.item.task).strikethrough(done).foregroundStyle(done ? Theme.inkMuted : Theme.ink).multilineTextAlignment(.leading)
                        if let due { Text(due).font(.footnote.weight(p.late ? .semibold : .regular)).foregroundStyle(p.late ? Theme.accentStrong : Theme.inkMuted) }
                    }
                }
                .padding(.top, 10).frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(.rect)
            }
            .buttonStyle(.plain).hoverEffect()
            .accessibilityElement(children: .ignore)
            .accessibilityLabel([p.item.task, due].compactMap(\.self).joined(separator: ", "))
            .accessibilityValue(done ? "Done" : "Not done").accessibilityAddTraits([.isButton, .isToggle])
            if let m = kept.meetings[p.meeting] {
                let label = meetingLabel(m.note)
                Button { openMeeting(m) } label: {
                    HStack(spacing: 6) {
                        Text("\(label.title), \(shortDate(label))").multilineTextAlignment(.leading)
                        Image(systemName: "chevron.right").imageScale(.small).accessibilityHidden(true)
                    }
                    .font(.footnote).foregroundStyle(Theme.inkMuted)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(.rect)
                }
                .buttonStyle(.plain).hoverEffect().padding(.leading, indent).accessibilityHint("Opens the meeting")
            }
            if let refused, refused.key == key { Text(refused.why).font(.footnote).foregroundStyle(Theme.warning).padding(.leading, indent).padding(.bottom, 10) }
        }
        .padding(.horizontal, 16)
    }

    private func tick(_ p: Promised, _ yes: Bool) {
        let key = PromiseBook.key(p)
        guard going[key] == nil else { return }
        refused = nil
        if yes { justTicked.insert(key) }
        guard let line = p.line, let meeting = vault.meeting(p.meeting), Kept(vault: vault, housekeeper: housekeeper).inNotes(p) else {
            // Another device's note already ticked there stays ticked
            if p.done, !yes { refused = (key, "This is ticked in notes from another device. Change it there.") } else { PromiseTicks.shared.set(key, yes) }
            return
        }
        going[key] = yes
        Task {
            let why = await tickLine(line, p.nth, yes, in: meeting, vault: vault, housekeeper: housekeeper)
            if let why {
                refused = (key, why)
                AccessibilityNotification.Announcement(why).post()
            } else {
                // The list is read again off the screen; until it says so, this does
                for _ in 0..<200 where book?.all.first(where: { PromiseBook.key($0) == key })?.done != yes { try? await Task.sleep(for: .milliseconds(50)) }
            }
            going[key] = nil
        }
    }
}
