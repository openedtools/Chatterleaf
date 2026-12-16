// Phase W, W8: a private report of how a recording went, so a recording that ends early can be
// explained afterwards. One line every 30 seconds and one for each event: times, the phone's heat
// and free memory, whether the app was in front, the microphone's kind of connection, the audio
// file's size, and how the recording ended. It never holds meeting text, names or titles. It lives
// in the app's own storage, shown in Settings with Copy and Share; nothing is sent anywhere.

import Foundation
import MetricKit
import UIKit

@MainActor
final class RecordingDiary {
    nonisolated static var defaultDirectory: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Diary", isDirectory: true)
    }

    /// The kind of line that says the recording ended in a way Chatterleaf knew about
    nonisolated static let endKind = "end"
    /// Written on the next launch when a report has no end line: the app was ended by iOS
    nonisolated static let lostKind = "app-ended-without-stopping"

    private let url: URL
    private let started: Date

    init(directory: URL = RecordingDiary.defaultDirectory, started: Date = Date(), keeping: Int = 6) {
        self.started = started
        let fm = FileManager.default
        try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
        let stamp = DateFormatter()
        stamp.locale = Locale(identifier: "en_US_POSIX")
        stamp.dateFormat = "yyyyMMdd-HHmmss"
        url = directory.appendingPathComponent("recording-\(stamp.string(from: started)).txt")
        RecordingDiary.prune(directory, keeping: keeping, except: url)
        let day = DateFormatter()
        day.locale = Locale(identifier: "en_US_POSIX")
        day.dateFormat = "yyyy-MM-dd HH:mm:ss"
        append("# Recording started \(day.string(from: started)). Times in brackets are the phone's clock; +mm:ss counts from the start.\n")
    }

    /// One line: how long into the recording, the time of day, what happened, and details
    func note(_ kind: String, _ detail: String = "", elapsed: Double, at now: Date = Date()) {
        append(RecordingDiary.line(elapsed: elapsed, now: now, kind: kind, detail: detail))
    }

    nonisolated static func line(elapsed: Double, now: Date, kind: String, detail: String) -> String {
        let clock = DateFormatter()
        clock.locale = Locale(identifier: "en_US_POSIX")
        clock.dateFormat = "HH:mm:ss"
        let s = Int(max(0, elapsed).rounded())
        let length = s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, (s % 3600) / 60, s % 60) : String(format: "%02d:%02d", s / 60, s % 60)
        return "+\(length) [\(clock.string(from: now))] \(kind)\(detail.isEmpty ? "" : " " + detail)\n"
    }

    private func append(_ text: String) {
        guard let data = text.data(using: .utf8) else { return }
        if let handle = try? FileHandle(forWritingTo: url) {
            defer { try? handle.close() }
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: data)
        } else {
            try? data.write(to: url, options: .atomic)
        }
    }

    // MARK: Files

    nonisolated static func reports(in directory: URL = defaultDirectory) -> [URL] {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.lastPathComponent.hasPrefix("recording-") && $0.pathExtension == "txt" }
            .sorted { $0.lastPathComponent > $1.lastPathComponent }
    }

    private nonisolated static func prune(_ directory: URL, keeping: Int, except current: URL) {
        let old = reports(in: directory).filter { $0 != current }
        for url in old.dropFirst(max(0, keeping - 1)) { try? FileManager.default.removeItem(at: url) }
    }

    /// At launch: a report whose last line is not an end line belongs to a recording iOS ended
    /// before Chatterleaf could stop it. Says so, once.
    nonisolated static func closeStale(in directory: URL = defaultDirectory, now: Date = Date()) {
        guard let latest = reports(in: directory).first, let text = try? String(contentsOf: latest, encoding: .utf8) else { return }
        let last = text.split(separator: "\n").last.map(String.init) ?? ""
        guard !last.hasPrefix("#"), !last.contains("] \(endKind)"), !last.contains("] \(lostKind)") else { return }
        let clock = DateFormatter()
        clock.locale = Locale(identifier: "en_US_POSIX")
        clock.dateFormat = "HH:mm:ss"
        let note = "[\(clock.string(from: now))] \(lostKind) found when Chatterleaf opened again; the last line above is the last thing it knew\n"
        if let handle = try? FileHandle(forWritingTo: latest) {
            defer { try? handle.close() }
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: Data(note.utf8))
        }
    }

    /// What Settings shows: the newest reports, newest first, then what iOS reported about how
    /// the app was ended
    nonisolated static func fullReport(in directory: URL = defaultDirectory) -> String {
        var parts = [here("This report holds times and the phone's health only: never meeting text, names or titles. Nothing in it leaves this iPhone unless you copy or share it.")]
        let recent = reports(in: directory).prefix(3)
        if recent.isEmpty { parts.append("No recording has been made since this report was added.") }
        for url in recent { parts.append((try? String(contentsOf: url, encoding: .utf8)) ?? "") }
        if let exits = try? String(contentsOf: directory.appendingPathComponent(ExitReports.fileName), encoding: .utf8), !exits.isEmpty {
            parts.append("# What iOS says about how Chatterleaf was ended (counts for each day iOS reported; it can arrive a day late)\n" + exits)
        }
        return parts.joined(separator: "\n")
    }

    // MARK: The phone

    nonisolated static func thermalName(_ state: ProcessInfo.ThermalState) -> String {
        switch state {
        case .nominal: "nominal"
        case .fair: "fair"
        case .serious: "serious"
        case .critical: "critical"
        @unknown default: "unknown"
        }
    }

    /// Megabytes this app uses now, and how many more iOS would allow before ending it
    nonisolated static func memory() -> (used: Int, headroom: Int) {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let status = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
        }
        let used = status == KERN_SUCCESS ? Int(info.phys_footprint / 1_048_576) : -1
        return (used, Int(os_proc_available_memory() / 1_048_576))
    }

    static func appState() -> String {
        switch UIApplication.shared.applicationState {
        case .active: "front"
        case .inactive: "inactive"
        case .background: "background"
        @unknown default: "unknown"
        }
    }
}

/// What iOS itself says about how the app was ended (memory, a watchdog, a crash), delivered by
/// MetricKit up to a day after the fact. Counts only.
final class ExitReports: NSObject, MXMetricManagerSubscriber, @unchecked Sendable {
    static let fileName = "ios-exit-counts.txt"
    static let shared = ExitReports()

    func start() { MXMetricManager.shared.add(self) }

    func didReceive(_ payloads: [MXMetricPayload]) {
        let directory = RecordingDiary.defaultDirectory
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let day = DateFormatter()
        day.locale = Locale(identifier: "en_US_POSIX")
        day.dateFormat = "yyyy-MM-dd HH:mm"
        var text = ""
        for payload in payloads {
            guard let exits = payload.applicationExitMetrics else { continue }
            let b = exits.backgroundExitData
            let f = exits.foregroundExitData
            text += "\(day.string(from: payload.timeStampBegin)) to \(day.string(from: payload.timeStampEnd)): "
                + "in background: memory-limit \(b.cumulativeMemoryResourceLimitExitCount), memory-pressure \(b.cumulativeMemoryPressureExitCount), "
                + "watchdog \(b.cumulativeAppWatchdogExitCount), cpu-limit \(b.cumulativeCPUResourceLimitExitCount), crash \(b.cumulativeBadAccessExitCount + b.cumulativeIllegalInstructionExitCount + b.cumulativeAbnormalExitCount), "
                + "background-task-timeout \(b.cumulativeBackgroundTaskAssertionTimeoutExitCount), locked-file \(b.cumulativeSuspendedWithLockedFileExitCount), normal \(b.cumulativeNormalAppExitCount); "
                + "in front: memory-limit \(f.cumulativeMemoryResourceLimitExitCount), watchdog \(f.cumulativeAppWatchdogExitCount), "
                + "crash \(f.cumulativeBadAccessExitCount + f.cumulativeIllegalInstructionExitCount + f.cumulativeAbnormalExitCount), normal \(f.cumulativeNormalAppExitCount)\n"
        }
        guard !text.isEmpty else { return }
        let url = directory.appendingPathComponent(ExitReports.fileName)
        if let handle = try? FileHandle(forWritingTo: url) {
            defer { try? handle.close() }
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: Data(text.utf8))
        } else {
            try? Data(text.utf8).write(to: url, options: .atomic)
        }
    }
}
