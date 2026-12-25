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
private let accountKey = "iCloudAccount"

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

    /// Which Apple Account's iCloud this is: a token that names nobody, or nil when it is off
    private static func account() -> NSObject? {
        #if DEBUG
        let test = ProcessInfo.processInfo.environment
        if let path = test["QUIRE_ICLOUD_PATH"] { return path.isEmpty ? nil : (test["QUIRE_ICLOUD_ACCOUNT"] ?? "a") as NSString }
        #endif
        return FileManager.default.ubiquityIdentityToken as? NSObject
    }

    /// Remembers whose iCloud the person turned this on for
    static func rememberAccount() {
        let data = account().flatMap { try? NSKeyedArchiver.archivedData(withRootObject: $0, requiringSecureCoding: false) }
        UserDefaults.standard.set(data, forKey: accountKey)
    }

    /// False only when another account is signed in now. With nobody signed in there is no folder.
    static func sameAccount() -> Bool {
        guard let now = account(), let data = UserDefaults.standard.data(forKey: accountKey),
              let reader = try? NSKeyedUnarchiver(forReadingFrom: data) else { return true }
        reader.requiresSecureCoding = false
        guard let then = reader.decodeObject(forKey: NSKeyedArchiveRootObjectKey) as? NSObject else { return true }
        return then.isEqual(now)
    }

    static let otherAccount = here("iCloud on this iPhone is not the one your library is in: another Apple Account may be signed in. Recordings stay on this iPhone. To use this iCloud, turn Sync with iCloud off and on again.")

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
    /// not answer in time, or has files but not yet the one that says it is a library
    static func hasLibrary(in folder: URL, wait: Duration = .seconds(30)) async -> Bool? {
        if FileManager.default.fileExists(atPath: folder.appendingPathComponent("quire-format.json").path) { return true }
        #if DEBUG
        if ProcessInfo.processInfo.environment["QUIRE_ICLOUD_PATH"] != nil { return false }
        #endif
        let watch = ICloudWatch()
        guard await watch.gather(for: wait) else { return nil }
        let items = watch.query.results.compactMap { $0 as? NSMetadataItem }
        watch.stop()
        let found = items.contains { $0.value(forAttribute: NSMetadataItemFSNameKey) as? String == "quire-format.json" }
        guard found else { return items.isEmpty ? false : nil }
        // Joined only once every name is here, or a folder on its way would be made a second time
        let paths = items.compactMap { ($0.value(forAttribute: NSMetadataItemURLKey) as? URL)?.path }
        for _ in 0..<20 {
            if await Task.detached(operation: { paths.allSatisfy(here(_:)) }).value { return true }
            try? await Task.sleep(for: .seconds(1))
        }
        return nil
    }

    /// The file, or what iCloud leaves in its place until it is downloaded
    private nonisolated static func here(_ path: String) -> Bool {
        let url = URL(fileURLWithPath: path)
        return FileManager.default.fileExists(atPath: path)
            || FileManager.default.fileExists(atPath: url.deletingLastPathComponent().appendingPathComponent(".\(url.lastPathComponent).icloud").path)
    }

    /// Files on their way to iCloud, and those it refused (no space left, most often)
    var leaving: (waiting: Int, refused: Int) {
        var (waiting, refused) = (0, 0)
        for case let item as NSMetadataItem in query.results where item.value(forAttribute: NSMetadataUbiquitousItemIsUploadedKey) as? Bool == false {
            if item.value(forAttribute: NSMetadataUbiquitousItemUploadingErrorKey) != nil { refused += 1 } else { waiting += 1 }
        }
        return (waiting, refused)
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
                // One already waiting takes this in too: during a long sync the list still moves
                guard let self, self.pending == nil else { return }
                self.pending = Task {
                    try? await Task.sleep(for: .seconds(2))
                    self.pending = nil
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

    /// Files of the old folder that could not be read stopped the last try: the next goes on without them
    private var evenWithout = false

    /// The meetings of a folder in use now are copied into iCloud first. `keysOnly`: that folder goes on holding the meetings.
    func turnOn(vault: VaultStore, housekeeper: Housekeeper, keysOnly: Bool = false) async {
        guard !working else { return }
        (working, problem) = (true, nil)
        defer { working = false }
        if keysOnly {
            problem = shareKeys()
        } else {
            problem = await useLibrary(vault: vault, housekeeper: housekeeper)
        }
    }

    /// The last step, with nothing to wait for in it: until here nothing has changed
    private func shareKeys() -> String? {
        // On already (only the meetings are moving): a key removed on another device stays removed
        if !ICloud.isOn {
            do { try Keychain.startSyncing() } catch { return "Your keys could not be put in iCloud Keychain, so sync is still off. Try again." }
        }
        ICloud.isOn = true
        isOn = true
        SavedKeys.shared.refresh()
        return nil
    }

    private func useLibrary(vault: VaultStore, housekeeper: Housekeeper) async -> String? {
        let old = ICloud.holdsLibrary ? nil : vault.rootURL
        if old == nil, vault.isChosen, !ICloud.holdsLibrary {
            return "Your folder can't be opened right now, so its meetings can't be copied. Choose it again below, or stop using it first."
        }
        guard let folder = await ICloud.folder() else { return ICloud.unavailable }
        guard await ICloud.online() else { return "You're offline. Connect to the internet, then turn this on, so Chatterleaf can see whether your other devices already have a library in iCloud." }
        switch await ICloudWatch.hasLibrary(in: folder) {
        case nil: return "iCloud has not sent everything yet. Try again in a moment."
        case false?:
            guard await Task.detached(operation: { VaultStore.startLibrary(in: folder) }).value else { return "Your library could not be started in iCloud Drive. Try again in a moment." }
        case true?:
            guard await arrived(folder) else { return "Your library in iCloud is still arriving. Try again in a moment." }
        }
        // Meetings in a folder chosen before come along; that folder is left as it is
        let source = old.flatMap { $0.standardizedFileURL == folder.standardizedFileURL ? nil : $0 }
        let moved = await housekeeper.moveLibrary(from: source, to: folder, evenWithout: evenWithout) {
            if let why = self.shareKeys() { return why }
            ICloud.rememberAccount()
            vault.openICloud(folder)
            return nil
        }
        if let why = moved.problem { return why }
        let files = "\(moved.unreadable) file\(moved.unreadable == 1 ? "" : "s")"
        if moved.unreadable > 0, !evenWithout {
            evenWithout = true
            return "\(files) in your folder can't be read, perhaps because iCloud is still bringing them. Your folder is still in use. Wait a moment and try again; if they still can't be read then, your meetings move without them."
        }
        evenWithout = false
        await housekeeper.run(vault: vault)
        return moved.unreadable > 0 ? "Your meetings are in iCloud now, except \(files) that could not be read. Your folder still has everything it had." : nil
    }

    /// The marker of a library another device started, asked for and waited for
    private func arrived(_ folder: URL) async -> Bool {
        let marker = folder.appendingPathComponent("quire-format.json")
        for _ in 0..<20 {
            try? FileManager.default.startDownloadingUbiquitousItem(at: marker)
            // Reading may wait for a download: never on the main thread
            if await Task.detached(operation: { (try? Data(contentsOf: marker)).map { (try? parseMarker($0)) != nil } ?? false }).value { return true }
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
