// Sync with iCloud, or a folder shared with the person's other devices (Settings, Library)

import RecordingKit
import SwiftUI
import VaultKit

struct LibrarySettings: View {
    @Environment(VaultStore.self) private var vault
    @Environment(Housekeeper.self) private var housekeeper
    @Environment(\.openURL) private var openURL
    private let cloud = ICloudSwitch.shared
    @State private var asking = false
    @State private var moving = false
    @State private var stopping = false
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
        let (waiting, refused) = vault.leaving
        if refused > 0 { return "iCloud could not take \(refused) file\(refused == 1 ? "" : "s"). In the Settings app, tap your name, then iCloud, and check that there is space." }
        if waiting > 0 { return "\(waiting) file\(waiting == 1 ? " is" : "s are") on the way to iCloud." }
        return "Up to date. \(vault.contents.meetings.count) meeting\(vault.contents.meetings.count == 1 ? "" : "s")."
    }

    private var inICloud: Bool { vault.isChosen && ICloud.holdsLibrary }

    /// On asks first, and so does off; the switch itself moves only when it is done
    private var wanted: Binding<Bool> {
        Binding(get: { cloud.isOn }, set: { if $0 { asking = true } else { stopping = true } })
    }

    var body: some View {
        SettingRow("sync", more: "Every device shows every meeting. Move and rename a meeting anywhere. Its transcript, notes and summary are changed on the device that recorded it, so two devices never disagree. Audio and voices stay where they were recorded. Each device asks you itself before it sends anything to a service such as Soniox. If your devices have different keys for the same service, one of them is used on all of them.", small: true) {
            Toggle("Sync with iCloud", isOn: wanted).labelsHidden().tint(Theme.accentStrong).disabled(cloud.working)
        } below: {
            VStack(alignment: .leading, spacing: 12) {
                if cloud.working { ProgressView("Setting up iCloud").font(.footnote).tint(Theme.accentStrong) }
                if let problem = cloud.problem { Text(problem).font(.footnote).foregroundStyle(Theme.warning).accessibilityIdentifier("icloud-problem") }
                if vault.isChosen { library } else if !cloud.working {
                    if cloud.isOn {
                        Text("Only your keys sync now. Your meetings are not in iCloud.").font(.footnote).foregroundStyle(Theme.inkMuted)
                        Button("Keep my meetings in iCloud") { moving = true }.settingLink()
                    }
                    Button("Use a folder instead") { showDisclosure = true }.settingLink()
                }
            }
        }
        .alert("Sync with iCloud?", isPresented: $asking) {
            if vault.isChosen, !inICloud {
                Button("Move my meetings to iCloud") { turnOn() }
                Button("Keep my folder, sync only keys") { turnOn(keysOnly: true) }
            } else {
                Button("Turn on") { turnOn() }
            }
            Button("Cancel", role: .cancel) {}
        } message: { Text(vault.isChosen && !inICloud ? iCloudDisclosure + "\n\n" + movingNote : iCloudDisclosure) }
        .alert(vault.isChosen ? "Move your meetings to iCloud?" : "Keep your meetings in iCloud?", isPresented: $moving) {
            Button(vault.isChosen ? "Move my meetings to iCloud" : "Keep them in iCloud") { turnOn() }
            Button("Cancel", role: .cancel) {}
        } message: { Text(vault.isChosen ? iCloudDisclosure + "\n\n" + movingNote : iCloudDisclosure) }
        .alert("Stop syncing with iCloud?", isPresented: $stopping) {
            Button("Stop syncing", role: .destructive) { cloud.turnOff(vault: vault) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(inICloud ? here("Your meetings stay in iCloud Drive for your other devices, but no longer show on this iPhone, also the ones recorded here. Turn this on again to see them. Your keys stay on this iPhone too.")
                 : here("Your keys stay on this iPhone, and in iCloud Keychain for your other devices. Meetings go on syncing through your folder."))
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

    private func turnOn(keysOnly: Bool = false) {
        Task { await cloud.turnOn(vault: vault, housekeeper: housekeeper, keysOnly: keysOnly) }
    }

    /// Where the meetings are, and how sync is doing
    @ViewBuilder private var library: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 4) {
                Text(inICloud ? "Your meetings" : "Folder").font(.subheadline.weight(.medium)).foregroundStyle(Theme.ink)
                Text(vault.place ?? (inICloud ? "iCloud Drive › Chatterleaf" : "")).font(.footnote).foregroundStyle(Theme.inkMuted).textSelection(.enabled)
            }
            .accessibilityElement(children: .combine)
            Text(syncLine).font(.footnote).foregroundStyle(failed ? Theme.warning : Theme.sage).accessibilityIdentifier("sync-line")
            if cloud.isOn, !inICloud { Text("Your keys sync with iCloud. Your meetings sync through this folder.").font(.footnote).foregroundStyle(Theme.inkMuted) }
            FlowRow(spacing: 22) {
                Button("Sync now") {
                    Task {
                        await vault.waitForICloud()
                        await housekeeper.run(vault: vault)
                        vault.reload()
                    }
                }
                .settingLink()
                if let url = vault.filesURL {
                    Button("Show in Files") { openURL(url) { if !$0 { cannotShow = true } } }.settingLink()
                }
                if !inICloud {
                    if cloud.isOn { Button("Move my meetings to iCloud") { moving = true }.settingLink() }
                    Button("Stop using this folder", role: .destructive) { vault.forget() }.settingLink(danger: true)
                }
            }
            .disabled(cloud.working)
        }
    }

    private var failed: Bool { if case .failed = vault.state { true } else { false } }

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

private let movingNote = "Everything in your folder is copied to iCloud, and the folder stays as it is. A computer that uses that folder goes on using it, until you choose Chatterleaf's folder in iCloud Drive there."
