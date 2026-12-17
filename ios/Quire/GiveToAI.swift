// Giving an AI chat a whole folder of meetings, or one (plan PAA3, PAA4, PY9): copied as text, or
// shared as files. The text is made only when it is wanted, and goes only where the person sends it.

import CoreTransferable
import SwiftUI
import UniformTypeIdentifiers
import VaultKit

/// Meetings as one Markdown file, made when the share sheet asks for it. Nothing is kept on disk.
struct MeetingFile: Transferable, Sendable {
    let name: String
    let meetings: [VaultMeeting]
    /// The folder's name, or nil for one meeting
    let folder: String?
    /// The people in each meeting, by meeting and slot
    let names: [String: [Int64: String]]

    var text: String { bundleText(meetings, folder: folder) { slot, note in names[note.id]?[slot] ?? "Speaker" } }

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: UTType("net.daringfireball.markdown") ?? .plainText) { Data($0.text.utf8) }
            .suggestedFileName { "\($0.name).md" }
        // For apps that take words and no files
        ProxyRepresentation(exporting: \.text)
    }
}

extension VaultStore {
    func file(_ meetings: [VaultMeeting], folder: String?) -> MeetingFile {
        let names = meetings.map { m in
            (m.id, Dictionary(m.note.speakers.map { ($0.slot, speakerName($0.slot, in: m.note)) }, uniquingKeysWith: { a, _ in a }))
        }
        return MeetingFile(
            name: folder.map { fileName($0, fallback: "Meetings") } ?? meetings.first.map { fileName($0) } ?? "Meeting",
            meetings: meetings, folder: folder, names: Dictionary(names, uniquingKeysWith: { a, _ in a }))
    }
}

/// The same three choices as the desktop's menu. Nothing to give means nothing to press.
struct GiveToAIMenu: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    let meetings: [VaultMeeting]
    /// The folder's name, or nil for one meeting
    var folder: String? = nil

    var body: some View {
        let full = meetings.filter(hasContent)
        Section {
            Button("Copy everything for AI", systemImage: "doc.on.doc") { copy(vault.file(full, folder: folder)) }
            ShareLink(item: vault.file(full, folder: folder), preview: SharePreview(folder ?? full.first.map { meetingLabel($0.note).title } ?? "Meeting")) {
                Label("Export as one file", systemImage: "doc.text")
            }
            if folder != nil, full.count > 1 {
                ShareLink(items: full.map { vault.file([$0], folder: nil) }) { SharePreview($0.name) } label: {
                    Label("Export each as a file", systemImage: "doc.on.doc.fill")
                }
            }
        }
        .disabled(full.isEmpty)
    }

    private func copy(_ file: MeetingFile) {
        Task {
            let text = await Task.detached { file.text }.value
            UIPasteboard.general.string = text
            let words = text.split(whereSeparator: \.isWhitespace).count.formatted()
            housekeeper.copied = "Copied \(file.meetings.count) meeting\(file.meetings.count == 1 ? "" : "s"), about \(words) words"
        }
    }
}

/// Says for a few seconds what was copied
private struct CopiedNote: ViewModifier {
    @Environment(Housekeeper.self) private var housekeeper
    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if let copied = housekeeper.copied {
                    Label(copied, systemImage: "checkmark").font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink)
                        .padding(.horizontal, 16).padding(.vertical, 12)
                        .background(Theme.surface, in: .rect(cornerRadius: 18))
                        .overlay(RoundedRectangle(cornerRadius: 18).stroke(Theme.line))
                        .padding(.horizontal, 20).padding(.bottom, 72)
                        .transition(.opacity)
                        .allowsHitTesting(false)
                }
            }
            .animation(.easeOut(duration: 0.2), value: housekeeper.copied)
            .sensoryFeedback(.success, trigger: housekeeper.copied) { _, now in now != nil }
            .task(id: housekeeper.copied) {
                guard let copied = housekeeper.copied else { return }
                AccessibilityNotification.Announcement(copied).post()
                try? await Task.sleep(for: .seconds(4))
                if !Task.isCancelled { housekeeper.copied = nil }
            }
    }
}

extension View {
    func saysWhatWasCopied() -> some View { modifier(CopiedNote()) }
}
