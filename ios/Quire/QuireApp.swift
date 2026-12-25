// Chatterleaf for iPhone (spec-ios.md): the vault reader, recording, and from I3 retention and the
// vault writer, run at launch, on return to the foreground and in a background task.

import BackgroundTasks
import SwiftUI

@main
struct QuireApp: App {
    @State private var vault: VaultStore
    @State private var models = ModelStore()
    @State private var housekeeper: Housekeeper
    @State private var assistant = Assistant()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        // The opening plays in the first seconds after launch, timed from here
        _ = appStarted
        learnDeviceName()
        useDesktopFontsInBars()
        #if DEBUG
        // UI tests start each run with no saved choices, like a fresh install (debug builds only)
        if ProcessInfo.processInfo.environment["QUIRE_FRESH_DEFAULTS"] != nil, let id = Bundle.main.bundleIdentifier {
            UserDefaults.standard.removePersistentDomain(forName: id)
        }
        #endif
        clearOldSharedCopies()
        // A recording iOS ended before Chatterleaf could stop it is said so in the report, and iOS's own account of how the app was ended is collected (Phase W, W8)
        RecordingDiary.closeStale()
        ExitReports.shared.start()
        // The Lock Screen card: none can be true yet, and its button reaches the recording here
        RecordingCard.shared.closeLeftovers()
        RecordingControl.setPaused = { paused in
            if paused { Recorder.current?.pause() } else { Recorder.current?.resume() }
            await RecordingCard.shared.settled()
        }
        let vault = VaultStore()
        let housekeeper = Housekeeper()
        _vault = State(initialValue: vault)
        _housekeeper = State(initialValue: housekeeper)
        // iOS gives no timer guarantee: this runs when iOS decides (PI17)
        // On the main queue: the handler is written in main-actor code, and on a background queue
        // Swift's run-time check would stop the app when iOS starts the task
        BGTaskScheduler.shared.register(forTaskWithIdentifier: Housekeeper.taskID, using: .main) { task in
            nonisolated(unsafe) let task = task
            let work = Task { @MainActor in
                Housekeeper.scheduleBackground()
                await vault.waitForICloud()
                await housekeeper.run(vault: vault)
                task.setTaskCompleted(success: !Task.isCancelled)
            }
            // iOS ends the time it gave: stop, and the next run carries on (every step is safe to repeat)
            task.expirationHandler = { work.cancel() }
        }
    }

    var body: some Scene {
        WindowGroup {
            // The app's own terracotta for links and buttons, never the system blue
            RootView().saysWhatWasCopied().environment(vault).environment(models).environment(housekeeper).environment(assistant)
                .tint(Theme.accentStrong)
                // Text that names no style: the desktop's typeface on iPad, Apple's own choice on iPhone
                .font(deviceName == "iPad" ? .body : nil)
                .onReceive(NotificationCenter.default.publisher(for: UIContentSizeCategory.didChangeNotification)) { _ in useDesktopFontsInBars() }
                .onReceive(NotificationCenter.default.publisher(for: .NSUbiquityIdentityDidChange).receive(on: RunLoop.main)) { _ in vault.iCloudAccountChanged() }
        }
        .commands { WorkspaceCommands() }
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active:
                // A key may have come from another device, or iCloud Drive been turned on
                SavedKeys.shared.refresh()
                Task {
                    await vault.waitForICloud()
                    await housekeeper.run(vault: vault)
                }
            case .background: Housekeeper.scheduleBackground()
            default: break
            }
        }
    }
}
