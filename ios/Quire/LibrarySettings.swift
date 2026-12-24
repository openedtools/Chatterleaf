// The library's folder, shared with the person's other devices (Settings, Library)

import RecordingKit
import SwiftUI
import VaultKit

struct LibrarySettings: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.openURL) private var openURL
    @State private var showDisclosure = false
    @State private var picking = false
    @State private var cannotShow = false
    /// An empty folder just chosen, waiting for a yes to start a library in it
    @State private var starting: URL?
    @State private var cannotStart = false

    /// The one line that says how sync is doing, and what only this device has
    private var syncLine: String {
        if case let .failed(why) = vault.state { return why }
        if vault.state == .loading { return "Reading your library." }
        let (here, coming) = (vault.onlyHere.count, vault.contents.waitingForICloud)
        if here > 0 { return Quire.here(here == 1 ? "1 meeting is only on this iPhone so far." : "\(here) meetings are only on this iPhone so far.") }
        if coming > 0 { return "Waiting for \(coming) file\(coming == 1 ? "" : "s") to arrive." }
        return "Up to date. \(vault.contents.meetings.count) meeting\(vault.contents.meetings.count == 1 ? "" : "s")."
    }

    var body: some View {
        SettingRow("sync", more: "Every device shows every meeting. Move and rename a meeting anywhere. Its transcript, notes and summary are changed on the device that recorded it, so two devices never disagree. Audio stays where it was recorded.") {
            if vault.folderName == nil { Button("Choose the folder") { showDisclosure = true }.settingLink() }
        } below: {
            if vault.folderName != nil {
                VStack(alignment: .leading, spacing: 8) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Folder").font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink)
                        Text(vault.place ?? "").font(.footnote).foregroundStyle(Theme.inkMuted).textSelection(.enabled)
                    }
                    .accessibilityElement(children: .combine)
                    Text(syncLine).font(.footnote).foregroundStyle(Theme.sage).accessibilityIdentifier("sync-line")
                    FlowRow(spacing: 22) {
                        Button("Sync now") { Task { await housekeeper.run(vault: vault); vault.reload() } }.settingLink()
                        if let url = vault.filesURL {
                            Button("Show in Files") { openURL(url) { if !$0 { cannotShow = true } } }.settingLink()
                        }
                        Button("Stop using this folder", role: .destructive) { vault.forget() }.settingLink(danger: true)
                    }
                }
            }
        }
        .alert("Use a Chatterleaf folder?", isPresented: $showDisclosure) {
            Button("Cancel", role: .cancel) {}
            Button("Choose the folder") { picking = true }
        } message: {
            Text(vaultDisclosure)
        }
        .alert("The Files app could not open this folder", isPresented: $cannotShow) {
            Button("OK", role: .cancel) {}
        } message: {
            Text("Open Files and go to: " + (vault.place ?? ""))
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { result in
            if case let .success(url) = result {
                use(url)
            }
        }
        .alert("Start a new library here?", isPresented: Binding(get: { starting != nil }, set: { if !$0 { starting = nil } }), presenting: starting) { url in
            Button("Cancel", role: .cancel) {}
            Button("Start here") {
                if VaultStore.startLibrary(in: url) { use(url) } else { cannotStart = true }
            }
        } message: { url in
            Text("\u{201C}\(url.lastPathComponent)\u{201D} is empty. If you already use Chatterleaf with this folder on another device, cancel and let the folder finish syncing first.")
        }
        .alert("A library could not be started there", isPresented: $cannotStart) { Button("OK", role: .cancel) {} } message: {
            Text("Choose another folder and try again.")
        }
    }

    /// Opens a chosen folder, or offers to start a library in an empty one.
    private func use(_ url: URL) {
        guard !VaultStore.isEmptyFolder(url) else {
            starting = url
            return
        }
        vault.open(url)
        Task { await housekeeper.run(vault: vault) }
    }
}
