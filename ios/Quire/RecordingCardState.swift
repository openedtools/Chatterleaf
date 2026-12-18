// The Lock Screen card (plan AB): what the app tells it, the words it shows, and its one button.
// In the app and in the card's own small program (QuireCard), which iOS runs apart from the app.
// A locked phone can be read by anyone, so no meeting's name, people or words ever come here.

import ActivityKit
import AppIntents
import Foundation

/// Opens the app at the recording; only ever sent by the card itself
let recordingCardLink = URL(string: "chatterleaf://recording")!

struct RecordingCardAttributes: ActivityAttributes {
    typealias ContentState = CardState
}

struct CardState: Codable, Hashable, Sendable {
    enum Stage: String, Codable, Sendable {
        case recording, paused
        /// Resume was tried and iOS kept the microphone: only opening the app can help
        case refused
        case saving
        /// It ended without the person asking: a call took the microphone, or the phone ran hot
        case stopped
        /// Ended by the person: the card goes away
        case over
    }

    var stage: Stage
    /// When the recording would have begun had it never been paused, so iOS can count by itself
    var countsFrom: Date
    /// The time recorded, for every stage where it stands still
    var recorded: Double

    var title: String {
        switch stage {
        case .recording: "Recording"
        case .paused, .refused: "Paused"
        case .saving: "Saving"
        case .stopped, .over: "Recording stopped"
        }
    }

    /// The line under the title, when there is more to say than the time. `stale`: the app has not
    /// been heard from, so the card must not go on claiming that it records.
    func detail(stale: Bool) -> String? {
        switch stage {
        // The timer is the proof that it records: it is never swapped for a question
        case .recording: nil
        case .paused: stale ? "Open Chatterleaf to check" : nil
        case .over: nil
        case .refused: "Open Chatterleaf to resume"
        case .saving: stale ? "Open Chatterleaf to finish" : "Finishing the transcript"
        case .stopped: "Open Chatterleaf to see it"
        }
    }

    func title(stale: Bool) -> String { title }

    /// How long this can be believed without another word from the app
    var staysTrueFor: TimeInterval? {
        switch stage {
        // iOS delays a locked phone's card updates, so a quiet spell is no sign of trouble. If the
        // recording stops, the app says so with an alert, and a card left by an ended app is closed
        // at the next launch
        case .recording: nil
        // The app speaks after each line while it finishes
        case .saving: 90
        // iOS puts a paused app to sleep and may end it, so a long pause is worth a look
        case .paused: 1800
        case .refused, .stopped, .over: nil
        }
    }
}

/// Where the button's press arrives in the app; the card's own program leaves it empty.
@MainActor enum RecordingControl {
    static var setPaused: (@MainActor @Sendable (Bool) async -> Void)?
}

/// Pause or Resume without unlocking. It says which of the two it wants, so a second tap on a card
/// that has not caught up cannot undo the first. `AudioRecordingIntent` is what lets iOS give the
/// microphone back while the phone is locked.
struct SetRecordingPaused: LiveActivityIntent, AudioRecordingIntent {
    static let title: LocalizedStringResource = "Pause or resume the recording"
    static let isDiscoverable = false

    @Parameter(title: "Paused") var paused: Bool

    init() {}
    init(paused: Bool) { self.paused = paused }

    func perform() async throws -> some IntentResult {
        await RecordingControl.setPaused?(paused)
        return .result()
    }
}
