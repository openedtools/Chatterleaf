// Shows and changes the Lock Screen card (plan AB). One at a time; the recorder says what is true.

import ActivityKit
import UIKit

@MainActor
final class RecordingCard {
    static let shared = RecordingCard()
    private typealias Card = Activity<RecordingCardAttributes>

    /// Kept after the person swipes the card away, so it does not come back during that recording
    private var card: String?
    private var latest: CardState?
    /// Changes go to iOS one after another, so an old one can never land on top of a new one
    private var sending: Task<Void, Never>?

    private init() {
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            // iOS only allows a new card while the app is open: one it refused is asked for again
            Task { @MainActor in
                let me = RecordingCard.shared
                if me.card == nil, let latest = me.latest { me.show(latest) }
            }
        }
    }

    func show(_ state: CardState) {
        let content = ActivityContent(state: state, staleDate: state.staysTrueFor.map { Date(timeIntervalSinceNow: $0) })
        switch state.stage {
        case .over, .stopped:
            latest = nil
            guard let ending = card else { return }
            card = nil
            // One that ended by itself stays to be seen; iOS takes it away after some hours
            let alone = state.stage == .stopped
            send {
                await Self.end(ending, content, stays: alone)
            }
        case .recording, .paused, .refused, .saving:
            latest = state
            if let card { return send { await Self.update(card, content) } }
            guard state.stage != .saving, ActivityAuthorizationInfo().areActivitiesEnabled else { return }
            let earlier = Card.activities.map(\.id)
            card = try? Card.request(attributes: RecordingCardAttributes(), content: content).id
            if card != nil { send { for old in earlier { await Self.end(old, nil, stays: false) } } }
        }
    }

    /// The recording ended by itself: the phone says so now, not when somebody happens to look
    func alarm(title: LocalizedStringResource = "Recording stopped", body: LocalizedStringResource = "Open Chatterleaf to see it") {
        guard let card, let latest else { return }
        send {
            await Self.update(card, ActivityContent(state: latest, staleDate: latest.staysTrueFor.map { Date(timeIntervalSinceNow: $0) }),
                              alert: AlertConfiguration(title: title, body: body, sound: .default))
            // The card's last change must not cut the alert short
            try? await Task.sleep(for: .seconds(2))
        }
    }

    /// Cards of a recording that iOS ended together with the app: they must not go on counting
    func closeLeftovers() {
        for old in Card.activities where old.id != card && old.activityState != .ended && old.activityState != .dismissed {
            var state = old.content.state
            state.stage = .stopped
            let content = ActivityContent(state: state, staleDate: nil)
            let id = old.id
            send { await Self.end(id, content, stays: true) }
        }
    }

    /// Waits until iOS has everything sent so far
    func settled() async { await sending?.value }

    private nonisolated static func update(_ id: String, _ content: ActivityContent<CardState>, alert: AlertConfiguration? = nil) async {
        for card in Card.activities where card.id == id { await card.update(content, alertConfiguration: alert) }
    }

    private nonisolated static func end(_ id: String, _ content: ActivityContent<CardState>?, stays: Bool) async {
        for card in Card.activities where card.id == id { await card.end(content, dismissalPolicy: stays ? .default : .immediate) }
    }

    private func send(_ change: @escaping @Sendable () async -> Void) {
        // The last change often comes as the app is about to be put to sleep
        let awake = Awake()
        sending = Task { [sending] in
            await sending?.value
            await change()
            awake.end()
        }
    }
}

/// A little time from iOS to finish something, given back when done or when iOS asks for it
@MainActor
private final class Awake {
    private var time = UIBackgroundTaskIdentifier.invalid

    init() {
        time = UIApplication.shared.beginBackgroundTask(withName: "Lock Screen card") { MainActor.assumeIsolated { self.end() } }
    }

    func end() {
        guard time != .invalid else { return }
        UIApplication.shared.endBackgroundTask(time)
        time = .invalid
    }
}
