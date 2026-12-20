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

/// "Microphone: AirPods Pro", which opens Apple's microphone menu
struct MicrophoneChoice: View {
    /// Told after the person picks, so a recording keeps that microphone
    var onPicked: () -> Void = {}
    /// Quiet text under the time on the recording screen, or a plain row in a form
    var quiet = false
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
