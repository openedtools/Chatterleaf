// Sync with iCloud (Settings, Library): one switch, off until it is turned on. Meetings go in
// Chatterleaf's own folder in iCloud Drive, and API keys in iCloud Keychain, so the person's other
// devices have both with no Chatterleaf account and no folder to choose. Apple carries the files.

import Foundation
import Network
import Observation
import RecordingKit
import VaultKit

private let syncKey = "syncWithICloud"
private let sourceKey = "libraryInICloud"

enum ICloud {
    static let container = "iCloud.com.openedtools.notes"

    /// The switch: keys are kept in iCloud Keychain, and meetings in iCloud unless a folder is used
    static var isOn: Bool {
        get { UserDefaults.standard.bool(forKey: syncKey) }
        set { UserDefaults.standard.set(newValue, forKey: syncKey) }
    }

    /// The library is Chatterleaf's own folder in iCloud Drive, not one the person chose
    static var holdsLibrary: Bool {
        get { UserDefaults.standard.bool(forKey: sourceKey) }
        set { UserDefaults.standard.set(newValue, forKey: sourceKey) }
    }

    /// The library's folder, or nil when iCloud Drive is off or nobody is signed in. Can take a
    /// while the first time, so never on the main thread.
    nonisolated static func folder() async -> URL? {
        await Task.detached {
            #if DEBUG
            // Tests stand in for iCloud with a folder; an empty name is an iPhone with no iCloud
            if let path = ProcessInfo.processInfo.environment["QUIRE_ICLOUD_PATH"] { return path.isEmpty ? nil : URL(fileURLWithPath: path) }
            #endif
            guard let home = FileManager.default.url(forUbiquityContainerIdentifier: container) else { return nil }
            // What is in Documents is the folder "Chatterleaf" in the Files app
            let folder = home.appendingPathComponent("Documents", isDirectory: true)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            return folder
        }.value
    }

    nonisolated static func online() async -> Bool {
        #if DEBUG
        if ProcessInfo.processInfo.environment["QUIRE_ICLOUD_PATH"] != nil { return true }
        #endif
        return await withCheckedContinuation { continuation in
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { path in
                monitor.cancel()
                continuation.resume(returning: path.status == .satisfied)
            }
            monitor.start(queue: DispatchQueue(label: "quire.icloud-check"))
        }
    }

    static let unavailable = here("iCloud Drive can't be reached. In the Settings app, tap your name, then iCloud, and check that iCloud Drive is on, also for Chatterleaf.")
}

/// Looks at Chatterleaf's folder in iCloud: first what is in it anywhere, so a second device joins
/// the library instead of starting another, then every change another device makes.
@MainActor
final class ICloudWatch {
    private let query = NSMetadataQuery()
    private var observers: [NSObjectProtocol] = []
    private var gathered: CheckedContinuation<Bool, Never>?
    private var pending: Task<Void, Never>?

    /// Whether iCloud already has a library, once iCloud has said what it holds; nil when it did
    /// not answer in time
    static func hasLibrary(in folder: URL, wait: Duration = .seconds(30)) async -> Bool? {
        if FileManager.default.fileExists(atPath: folder.appendingPathComponent("quire-format.json").path) { return true }
        #if DEBUG
        if ProcessInfo.processInfo.environment["QUIRE_ICLOUD_PATH"] != nil { return false }
        #endif
        let watch = ICloudWatch()
        guard await watch.gather(for: wait) else { return nil }
        let found = watch.query.results.contains { ($0 as? NSMetadataItem)?.value(forAttribute: NSMetadataItemFSNameKey) as? String == "quire-format.json" }
        watch.stop()
        return found
    }

    private func gather(for wait: Duration) async -> Bool {
        start()
        let limit = Task { [weak self] in
            try? await Task.sleep(for: wait)
            if !Task.isCancelled { self?.answer(false) }
        }
        defer { limit.cancel() }
        return await withCheckedContinuation { continuation in
            gathered = continuation
            observers.append(NotificationCenter.default.addObserver(forName: .NSMetadataQueryDidFinishGathering, object: query, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.answer(true) }
            })
        }
    }

    private func answer(_ yes: Bool) {
        gathered?.resume(returning: yes)
        gathered = nil
        if !yes { stop() }
    }

    /// Calls `changed` a moment after files arrive, once for a burst of them
    func follow(_ changed: @escaping @MainActor () -> Void) {
        observers.append(NotificationCenter.default.addObserver(forName: .NSMetadataQueryDidUpdate, object: query, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.pending?.cancel()
                self?.pending = Task {
                    try? await Task.sleep(for: .seconds(2))
                    if !Task.isCancelled { changed() }
                }
            }
        })
        start()
    }

    private func start() {
        query.searchScopes = [NSMetadataQueryUbiquitousDocumentsScope]
        query.predicate = NSPredicate(format: "%K LIKE '*'", NSMetadataItemFSNameKey)
        query.start()
    }

    func stop() {
        query.stop()
        pending?.cancel()
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
    }
}

/// Turning the switch on and off, step by step, with what it is doing said in Settings
@MainActor
@Observable
final class ICloudSwitch {
    static let shared = ICloudSwitch()
    private(set) var isOn = ICloud.isOn
    private(set) var working = false
    var problem: String?

    /// The meetings of a folder in use now are copied into iCloud first. `keysOnly`: that folder goes on holding the meetings.
    func turnOn(vault: VaultStore, housekeeper: Housekeeper, keysOnly: Bool = false) async {
        guard !working else { return }
        (working, problem) = (true, nil)
        defer { working = false }
        // Keys first: were they to fail after the switch is on, they would look lost
        do { try Keychain.startSyncing() } catch {
            problem = "Your keys could not be put in iCloud Keychain, so nothing was changed. Try again."
            return
        }
        if !keysOnly, let why = await useLibrary(vault: vault, housekeeper: housekeeper) {
            problem = why
            return
        }
        ICloud.isOn = true
        isOn = true
        SavedKeys.shared.refresh()
    }

    private func useLibrary(vault: VaultStore, housekeeper: Housekeeper) async -> String? {
        guard let folder = await ICloud.folder() else { return ICloud.unavailable }
        guard await ICloud.online() else { return "You're offline. Connect to the internet, then turn this on, so Chatterleaf can see whether your other devices already have a library in iCloud." }
        switch await ICloudWatch.hasLibrary(in: folder) {
        case nil: return "iCloud did not answer. Try again in a moment."
        case false?:
            guard VaultStore.startLibrary(in: folder) else { return "Your library could not be started in iCloud Drive. Try again in a moment." }
        case true?:
            guard await arrived(folder) else { return "Your library in iCloud is still arriving. Try again in a moment." }
        }
        // Meetings in a folder chosen before come along; that folder is left as it is
        if let old = vault.rootURL, old.standardizedFileURL != folder.standardizedFileURL {
            if let why = await housekeeper.copyLibrary(from: old, to: folder) { return why }
        }
        vault.openICloud(folder)
        await housekeeper.run(vault: vault)
        return nil
    }

    /// The marker of a library another device started, asked for and waited for
    private func arrived(_ folder: URL) async -> Bool {
        let marker = folder.appendingPathComponent("quire-format.json")
        for _ in 0..<20 {
            try? FileManager.default.startDownloadingUbiquitousItem(at: marker)
            if let data = try? Data(contentsOf: marker), (try? parseMarker(data)) != nil { return true }
            try? await Task.sleep(for: .seconds(1))
        }
        return false
    }

    /// Meetings stay in iCloud for the other devices, and the keys stay on this one too
    func turnOff(vault: VaultStore) {
        problem = nil
        do { try Keychain.stopSyncing() } catch {
            problem = here("Your keys could not be kept on this iPhone, so nothing was changed. Try again.")
            return
        }
        ICloud.isOn = false
        isOn = false
        if ICloud.holdsLibrary { vault.forget() }
        SavedKeys.shared.refresh()
    }
}
