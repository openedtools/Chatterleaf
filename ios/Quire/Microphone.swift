// Which microphone records (plan PAD12). The person picks it with Apple's own microphone menu,
// before a recording (in Recording options) or during one (under the time). Record my thoughts
// uses a connected headset, as it is just you. AirPods and other headsets record at full quality
// where they can (iOS 26), falling back to call quality where they cannot.

import AVFoundation
import AVKit
import SwiftUI

enum Microphone {
    /// The microphone chosen last, by its port's id, kept until another is chosen
    static let chosenKey = "chosenMicrophone"

    /// The audio session as recording wants it. Full-quality Bluetooth recording needs a category
    /// that plays and records, in the default mode; call quality stays as the fallback.
    static func configure(_ session: AVAudioSession = .sharedInstance()) throws {
        try session.setCategory(.playAndRecord, mode: .default, options: [.allowBluetoothHFP, .bluetoothHighQualityRecording])
    }

    /// The microphone to start with: for your thoughts a headset if one is connected, else the one
    /// chosen last if it is here, else iOS's own choice (nil)
    static func preferred(among inputs: [(uid: String, headset: Bool)], thoughts: Bool, chosen: String?) -> String? {
        if thoughts, let headset = inputs.first(where: \.headset) { return headset.uid }
        if let chosen, inputs.contains(where: { $0.uid == chosen }) { return chosen }
        return nil
    }

    static func isHeadset(_ port: AVAudioSession.Port) -> Bool {
        [.bluetoothHFP, .headsetMic, .usbAudio, .bluetoothLE].contains(port)
    }

    /// The name to show: the one recording now, or the one that will
    static var name: String {
        let session = AVAudioSession.sharedInstance()
        let named = [session.currentRoute.inputs.first?.portName, session.preferredInput?.portName]
            .compactMap { $0?.trimmingCharacters(in: .whitespaces) }
            .first { !$0.isEmpty }
        if let named { return named }
        return UIDevice.current.userInterfaceIdiom == .pad ? here("This iPad's microphone") : here("This iPhone's microphone")
    }
}

/// Apple's microphone menu, kept on a view so it can be presented from a SwiftUI button
@MainActor final class MicrophonePicker: NSObject, @preconcurrency AVInputPickerInteraction.Delegate {
    let interaction = AVInputPickerInteraction()
    var onDone: () -> Void = {}

    override init() {
        super.init()
        interaction.delegate = self
    }

    func present() {
        try? Microphone.configure()
        interaction.present()
    }

    func inputPickerInteractionDidEndDismissing(_ inputPickerInteraction: AVInputPickerInteraction) {
        let session = AVAudioSession.sharedInstance()
        if let uid = session.preferredInput?.uid ?? session.currentRoute.inputs.first?.uid {
            UserDefaults.standard.set(uid, forKey: Microphone.chosenKey)
        }
        onDone()
    }
}

private struct PickerAnchor: UIViewRepresentable {
    let picker: MicrophonePicker
    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        // Only an anchor for Apple's menu: the button beside it is what people and VoiceOver use
        view.isAccessibilityElement = false
        view.accessibilityElementsHidden = true
        view.addInteraction(picker.interaction)
        return view
    }
    func updateUIView(_ uiView: UIView, context: Context) {}
}

/// Opens Apple's panel of microphone modes. The panel is empty unless the app is using the microphone
/// (seen on a real iPhone, 2026-12-24), so before a recording the microphone is switched on for as long
/// as the panel is open. What it hears goes nowhere: nothing is kept or transcribed.
@MainActor enum VoicePanel {
    private static var engine: AVAudioEngine?
    private static var opening = false
    private static var watching: Task<Void, Never>?

    static func open() {
        // While recording the microphone is on already, and it is the recording's to manage
        guard !InProgress.any, !Recorder.pretends else { return AVCaptureDevice.showSystemUserInterface(.microphoneModes) }
        guard !opening else { return }
        opening = true
        Task {
            defer { opening = false }
            guard await AVAudioApplication.requestRecordPermission() else {
                if let url = URL(string: UIApplication.openSettingsURLString) { await UIApplication.shared.open(url) }
                return
            }
            close()
            listen()
            // A moment for iOS to notice the microphone is in use
            try? await Task.sleep(for: .milliseconds(500))
            // A recording was started meanwhile
            guard engine != nil else { return }
            AVCaptureDevice.showSystemUserInterface(.microphoneModes)
            watching = Task {
                // The panel lies over the app, which is not active until it closes
                try? await Task.sleep(for: .seconds(2))
                while !Task.isCancelled, UIApplication.shared.applicationState == .inactive { try? await Task.sleep(for: .milliseconds(300)) }
                if !Task.isCancelled { close() }
            }
        }
    }

    /// Lets the microphone go; also called as a recording starts, which then takes it
    static func close() {
        watching?.cancel()
        watching = nil
        guard let engine else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        self.engine = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private static func listen() {
        let session = AVAudioSession.sharedInstance()
        do {
            try Microphone.configure(session)
            try session.setActive(true)
            let new = AVAudioEngine()
            let format = new.inputNode.outputFormat(forBus: 0)
            engine = new
            guard Recorder.usable(format), new.inputNode.inputFormat(forBus: 0).sampleRate == format.sampleRate else { return }
            ignoreSound(of: new, format)
            new.prepare()
            try new.start()
        } catch {
            // The panel still opens, as it did before
        }
    }

    /// Outside the main actor, as the sound arrives on a thread of its own
    nonisolated private static func ignoreSound(of engine: AVAudioEngine, _ format: AVAudioFormat) {
        engine.inputNode.installTap(onBus: 0, bufferSize: 4096, format: format) { _, _ in }
    }
}

/// Voice Isolation, Apple's own setting that lifts voices out of the room. Only the person can turn
/// it on, in Apple's panel, so this says how it stands and opens that panel.
struct VoiceIsolation: View {
    var quiet = false
    @State private var on = AVCaptureDevice.preferredMicrophoneMode == .voiceIsolation

    var body: some View {
        Button { VoicePanel.open() } label: {
            if quiet {
                Label(on ? "Voice Isolation on" : "Turn on Voice Isolation", systemImage: on ? "person.wave.2.fill" : "person.wave.2")
                    .font(.footnote.weight(on ? .regular : .medium)).foregroundStyle(on ? Theme.sage : Theme.accentStrong)
            } else {
                Text(on ? "On" : "Turn on").foregroundStyle(on ? Theme.sage : Theme.accentStrong)
            }
        }
        .buttonStyle(.plain).frame(minHeight: quiet ? 32 : 44)
        .accessibilityLabel(on ? "Voice Isolation, on" : "Turn on Voice Isolation")
        .accessibilityHint("Opens Apple's microphone modes")
        // Changed in Control Center, outside the app
        .task {
            while !Task.isCancelled {
                on = AVCaptureDevice.preferredMicrophoneMode == .voiceIsolation
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}

/// "Microphone: AirPods Pro", which opens Apple's microphone menu
struct MicrophoneChoice: View {
    /// Told after the person picks, so a recording keeps that microphone
    var onPicked: () -> Void = {}
    /// Quiet text under the time on the recording screen, or a plain row in a form
    var quiet = false
    /// In Settings, where the row already says what it is
    var boxed = false
    @State private var picker = MicrophonePicker()
    @State private var name = Microphone.name

    var body: some View {
        ZStack {
            PickerAnchor(picker: picker).frame(width: 1, height: 1).accessibilityHidden(true)
            choice
        }
    }

    private var choice: some View {
        Button {
            picker.onDone = {
                name = Microphone.name
                onPicked()
            }
            picker.present()
        } label: {
            if quiet {
                Label(name, systemImage: "mic").font(.footnote).foregroundStyle(Theme.inkMuted)
            } else if boxed {
                HStack {
                    Text(name).foregroundStyle(Theme.ink)
                    Spacer(minLength: 8)
                    Image(systemName: "chevron.up.chevron.down").font(.footnote).foregroundStyle(Theme.inkMuted)
                }
                .settingBox()
            } else {
                LabeledContent("Microphone", value: name).foregroundStyle(Theme.ink)
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel("Microphone: \(name)")
        .accessibilityHint("Choose the microphone")
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: RunLoop.main)) { _ in
            name = Microphone.name
        }
    }
}

/// Under the time while recording: the microphone, Voice Isolation, and what turns speech into text
struct RecordingWith: View {
    let recorder: Recorder
    private var transcribedBy: String { recorder.transcribedBy }
    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 18) { parts }
            VStack(spacing: 4) { parts }
        }
    }

    @ViewBuilder private var parts: some View {
        MicrophoneChoice(onPicked: recorder.microphonePicked, quiet: true)
        VoiceIsolation(quiet: true)
        if !transcribedBy.isEmpty {
            Label(transcribedBy, systemImage: "text.quote").font(.footnote).foregroundStyle(Theme.inkMuted)
                .accessibilityLabel("Transcribed by \(transcribedBy)")
        }
        if recorder.choosesLanguage { RecordingLanguage(recorder: recorder) }
    }
}

/// The language Apple's model listens for, changed while the recording goes on. Only those already on
/// this device: fetching one would leave the meeting waiting.
struct RecordingLanguage: View {
    @Environment(ModelStore.self) private var models
    let recorder: Recorder
    @State private var here: [(id: String, name: String)] = []

    private func name(_ id: String) -> String { Locale.current.localizedString(forIdentifier: id) ?? id }

    var body: some View {
        let now = recorder.language ?? ""
        Menu {
            Picker("Language of this recording", selection: Binding(get: { now }, set: { next in Task { await recorder.listen(for: next) } })) {
                // The one in use is always in the list
                if !here.contains(where: { $0.id == now }) { Text(name(now)).tag(now) }
                ForEach(here, id: \.id) { Text($0.name).tag($0.id) }
            }
            Text("From the next words on, for this recording. Add languages in Settings when it ends.")
        } label: {
            Label(name(now), systemImage: "globe").font(.footnote.weight(.medium)).foregroundStyle(Theme.accentStrong)
        }
        .frame(minHeight: 32)
        // A file being transcribed now uses the same model
        .disabled(models.files > 0)
        .accessibilityLabel("Language of this recording").accessibilityValue(name(now))
        .task { here = await AppleSpeech.languagesHere() }
        if let note = recorder.languageNote { Text(note).font(.footnote).foregroundStyle(Theme.warning) }
    }
}
