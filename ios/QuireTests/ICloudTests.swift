// Sync with iCloud: keys go in iCloud Keychain and come back, and the library goes in iCloud's
// folder. A folder on this Mac stands in for iCloud; everything is made up.

import Foundation
import RecordingKit
import Testing
import VaultKit
@testable import Quire

private func temp(_ name: String) throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

@Suite(.serialized) @MainActor struct ICloudTests {
    private let account = CloudProvider.groq.rawValue

    /// Leaves the Keychain and the switch as they were found
    private func clean(_ work: () async throws -> Void) async rethrows {
        func wipe() {
            Keychain.wipe()
            ICloud.isOn = false
            ICloud.holdsLibrary = false
            unsetenv("QUIRE_ICLOUD_PATH")
            unsetenv("QUIRE_ICLOUD_ACCOUNT")
            PendingFolders().forgetMoved()
        }
        wipe()
        defer { wipe() }
        try await work()
    }

    @Test func turningItOnSharesTheKeysAndOffKeepsThemHereAndThere() async throws {
        try await clean {
            try Keychain.save("made-up-a", account: account)
            #expect(Keychain.read(account: account, synced: true) == nil, "off: on this device only")
            try Keychain.startSyncing()
            ICloud.isOn = true
            #expect(Keychain.read(account: account, synced: true) == "made-up-a")
            // A new key while on goes to every device
            try Keychain.save("made-up-b", account: account)
            #expect(Keychain.read(account: account, synced: true) == "made-up-b")
            #expect(Keychain.read(account: account) == "made-up-b")
            try Keychain.stopSyncing()
            ICloud.isOn = false
            #expect(Keychain.read(account: account) == "made-up-b", "the one last used, not the old one")
            #expect(Keychain.read(account: account, synced: true) == "made-up-b", "still there for the other devices")
            // Off: removing it here leaves the other devices' alone
            Keychain.remove(account: account)
            #expect(Keychain.read(account: account) == nil)
            #expect(Keychain.read(account: account, synced: true) == "made-up-b")
        }
    }

    @Test func aKeyFromAnotherDeviceIsUsedAndRemovingItWhileOnRemovesItEverywhere() async throws {
        try await clean {
            try Keychain.write("from-the-ipad", account: sonioxAccount, synced: true)
            try Keychain.write("mine", account: sonioxAccount, synced: false)
            SavedKeys.shared.refresh()
            try Keychain.startSyncing()
            #expect(Keychain.read(account: sonioxAccount, synced: true) == "from-the-ipad", "never written over")
            ICloud.isOn = true
            #expect(Keychain.read(account: sonioxAccount) == "from-the-ipad")
            SavedKeys.shared.removeSoniox()
            #expect(!SavedKeys.shared.soniox)
            #expect(Keychain.read(account: sonioxAccount, synced: true) == nil)
            #expect(Keychain.read(account: sonioxAccount, synced: false) == nil)
        }
    }

    @Test func aKeyThatArrivesTurnsNothingOn() async throws {
        let d = UserDefaults.standard
        let before = (d.object(forKey: cloudAllowedKey), d.object(forKey: transcriptionEngineKey), d.object(forKey: sonioxAgreedKey))
        defer { d.set(before.0, forKey: cloudAllowedKey); d.set(before.1, forKey: transcriptionEngineKey); d.set(before.2, forKey: sonioxAgreedKey) }
        try await clean {
            for key in [cloudAllowedKey, transcriptionEngineKey, sonioxAgreedKey] { d.removeObject(forKey: key) }
            try Keychain.write("from-the-ipad", account: sonioxAccount, synced: true)
            ICloud.isOn = true
            SavedKeys.shared.refresh()
            #expect(SavedKeys.shared.soniox)
            #expect(activeSonioxKey() == nil, "this device has not agreed to send anything")
        }
    }

    @Test func theFirstDeviceStartsALibraryAndTheNextJoinsIt() async throws {
        try await clean {
            let icloud = try temp("icloud")
            setenv("QUIRE_ICLOUD_PATH", icloud.path, 1)
            let (cloud, vault, keeper) = (ICloudSwitch.shared, VaultStore(), Housekeeper())
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(cloud.problem == nil && cloud.isOn && ICloud.holdsLibrary)
            #expect(vault.rootURL?.path == icloud.path)
            let marker = try Data(contentsOf: icloud.appendingPathComponent("quire-format.json"))
            cloud.turnOff(vault: vault)
            #expect(!cloud.isOn && !vault.isChosen && vault.state == .none)
            #expect(FileManager.default.fileExists(atPath: icloud.appendingPathComponent("quire-format.json").path), "what is in iCloud stays")
            // Again, as another device would: the same library, not a new one
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(try Data(contentsOf: icloud.appendingPathComponent("quire-format.json")) == marker)
            // At the next launch the folder is found by itself, and counts as chosen before it is
            let next = VaultStore()
            #expect(next.isChosen && next.rootURL == nil && next.state == .loading)
            await next.waitForICloud()
            #expect(next.rootURL?.path == icloud.path)
            cloud.turnOff(vault: vault)
        }
    }

    @Test func withoutICloudNothingChanges() async throws {
        try await clean {
            setenv("QUIRE_ICLOUD_PATH", "", 1)
            try Keychain.save("made-up", account: account)
            let (cloud, vault) = (ICloudSwitch.shared, VaultStore())
            await cloud.turnOn(vault: vault, housekeeper: Housekeeper())
            #expect(cloud.problem == ICloud.unavailable)
            #expect(!cloud.isOn && !ICloud.holdsLibrary && !vault.isChosen)
            #expect(Keychain.read(account: account, synced: true) == nil, "no key goes when it did not turn on")
            #expect(Keychain.read(account: account) == "made-up")
            cloud.problem = nil
        }
    }

    @Test func aChosenFoldersMeetingsComeAlongOrStayWhereTheyAre() async throws {
        try await clean {
            let (icloud, old) = (try temp("icloud"), try temp("folder"))
            #expect(VaultStore.startLibrary(in: old))
            var s = RecordingSession(folder: try temp("local"), title: "Bench vote", started: Date().addingTimeInterval(-120), deviceID: "dev-0000aaaa", transcriptOnly: true)
            try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
            try s.finish(at: Date(), duration: 60)
            _ = try VaultWriter(root: old).moveIn(note: s.noteURL, folderID: nil)
            setenv("QUIRE_ICLOUD_PATH", icloud.path, 1)
            let (cloud, vault, keeper) = (ICloudSwitch.shared, VaultStore(), Housekeeper())
            vault.open(old, remember: false)
            // Only the keys: the folder goes on
            await cloud.turnOn(vault: vault, housekeeper: keeper, keysOnly: true)
            #expect(cloud.isOn && !ICloud.holdsLibrary && vault.rootURL?.path == old.path)
            // And then the meetings
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(cloud.problem == nil && vault.rootURL?.path == icloud.path)
            #expect(try VaultReader(root: icloud).read().meetings.map(\.id) == [s.id])
            #expect(try VaultReader(root: old).read().meetings.map(\.id) == [s.id], "the folder stays as it was")
            cloud.turnOff(vault: vault)
        }
    }

    @Test func aKeyRemovedOnAnotherDeviceDoesNotComeBackFromThisOne() async throws {
        try await clean {
            try Keychain.save("made-up", account: account)
            try Keychain.startSyncing()
            ICloud.isOn = true
            // The other device's "Remove from all": the synced key only; this one's own copy is not read
            try Keychain.write("", account: account, synced: true)
            #expect(Keychain.read(account: account) == nil)
            try Keychain.stopSyncing()
            ICloud.isOn = false
            #expect(Keychain.read(account: account) == nil, "gone here too")
            try Keychain.startSyncing()
            #expect(Keychain.read(account: account, synced: true) == nil, "and not sent back to the others")
            // iCloud Keychain off is not a removal
            try Keychain.save("another", account: account)
            try Keychain.stopSyncing()
            Keychain.wipe()
            try Keychain.write("only-here", account: account, synced: false)
            try Keychain.stopSyncing()
            #expect(Keychain.read(account: account) == "only-here")
        }
    }

    @Test func removingAKeyAsksAgainBeforeSendingWhenOneArrives() async throws {
        try await clean {
            let provider = CloudProvider.groq
            defer { setAgreed(false, to: provider) }
            try SavedKeys.shared.save("made-up", for: provider)
            setAgreed(true, to: provider)
            SavedKeys.shared.remove(provider)
            #expect(!agreed(to: provider))
        }
    }

    @Test func workWaitingBehindTheMoveFindsTheNewLibrary() async throws {
        try await clean {
            let (icloud, old) = (try temp("icloud"), try temp("folder"))
            #expect(VaultStore.startLibrary(in: old) && VaultStore.startLibrary(in: icloud))
            let (vault, keeper) = (VaultStore(), Housekeeper())
            vault.open(old, remember: false)
            async let moved = keeper.moveLibrary(from: old, to: icloud, evenWithout: false) { vault.openICloud(icloud); return nil }
            await Task.yield()
            async let edited = keeper.edit(newULID(at: Date()), vault: vault) { _ in }
            let result = await moved
            #expect(result.problem == nil && vault.rootURL?.path == icloud.path)
            _ = await edited
            vault.forget()
        }
    }

    @Test func aFolderThatCannotBeOpenedIsNotLeftBehind() async throws {
        try await clean {
            setenv("QUIRE_ICLOUD_PATH", try temp("icloud").path, 1)
            UserDefaults.standard.set(Data("not a bookmark".utf8), forKey: "vaultBookmark")
            defer { UserDefaults.standard.removeObject(forKey: "vaultBookmark") }
            let (cloud, vault) = (ICloudSwitch.shared, VaultStore())
            #expect(vault.isChosen && vault.rootURL == nil && !vault.knowsFolders)
            await cloud.turnOn(vault: vault, housekeeper: Housekeeper())
            #expect(cloud.problem != nil && !cloud.isOn && !ICloud.holdsLibrary)
            #expect(UserDefaults.standard.data(forKey: "vaultBookmark") != nil, "the folder is still the chosen one")
            cloud.problem = nil
        }
    }

    @Test func aTranscriptThatCannotBeReadStopsTheFirstTryAndIsSaidAfterTheSecond() async throws {
        try await clean {
            let (icloud, old) = (try temp("icloud"), try temp("folder"))
            #expect(VaultStore.startLibrary(in: old))
            var s = RecordingSession(folder: try temp("local"), title: "Bench vote", started: Date().addingTimeInterval(-120), deviceID: "dev-0000aaaa", transcriptOnly: true)
            try s.add(text: "Two more benches.", start: 0.5, end: 2.5)
            try s.finish(at: Date(), duration: 60)
            _ = try VaultWriter(root: old).moveIn(note: s.noteURL, folderID: nil)
            let side = try #require(FileManager.default.contentsOfDirectory(atPath: old.path).first { $0.hasSuffix(".transcript.json") })
            try FileManager.default.removeItem(at: old.appendingPathComponent(side))
            setenv("QUIRE_ICLOUD_PATH", icloud.path, 1)
            let (cloud, vault, keeper) = (ICloudSwitch.shared, VaultStore(), Housekeeper())
            vault.open(old, remember: false)
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(cloud.problem?.hasPrefix("1 file in your folder can't be read") == true)
            #expect(!cloud.isOn && vault.rootURL?.path == old.path, "the folder goes on")
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(cloud.problem?.contains("except 1 file") == true)
            #expect(cloud.isOn && vault.rootURL?.path == icloud.path)
            cloud.turnOff(vault: vault)
        }
    }

    @Test func anotherAppleAccountsICloudIsNotUsedWithoutAsking() async throws {
        try await clean {
            let icloud = try temp("icloud")
            setenv("QUIRE_ICLOUD_PATH", icloud.path, 1)
            let (cloud, vault, keeper) = (ICloudSwitch.shared, VaultStore(), Housekeeper())
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            vault.iCloudAccountChanged()
            await vault.waitForICloud()
            #expect(vault.rootURL?.path == icloud.path, "the same account: found again")
            setenv("QUIRE_ICLOUD_ACCOUNT", "b", 1)
            vault.iCloudAccountChanged()
            await vault.waitForICloud()
            #expect(vault.rootURL == nil && vault.isChosen && vault.state == .failed(ICloud.otherAccount))
            #expect(!vault.knowsFolders, "the folder used last is kept, not forgotten")
            // Off and on again is the yes
            cloud.turnOff(vault: vault)
            await cloud.turnOn(vault: vault, housekeeper: keeper)
            #expect(vault.rootURL?.path == icloud.path)
            cloud.turnOff(vault: vault)
        }
    }

    @Test func foldersStandForOthersOnlyWhileICloudHoldsTheLibrary() throws {
        let folders = PendingFolders(defaults: UserDefaults(suiteName: "icloud-\(UUID().uuidString)")!)
        folders.adopt(["phone": "a"])
        folders.adoptMoved(["a": "b"])
        folders.set("m", "a")
        #expect(folders.get("m") == "b")
        folders.forgetMoved()
        #expect(folders.get("m") == "a", "back in the old folder")
        #expect(folders.adopted == ["phone": "a"])
    }
}
