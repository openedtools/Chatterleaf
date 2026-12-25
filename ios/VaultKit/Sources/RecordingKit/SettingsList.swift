// Settings as the desktop lays them out: sections, every setting with one plain line, the search
// over them, and the sentence that says what leaves the device. No views here.

import Foundation

public enum SettingsPart: String, CaseIterable, Identifiable, Hashable, Sendable {
    case recording, transcription, summaries, library, privacy, general, about
    public var id: String { rawValue }
    public var title: String { rawValue.capitalized }

    public var lede: String {
        switch self {
        case .recording: "What Chatterleaf listens to when you record."
        case .transcription: "How speech becomes text: on this iPhone, unless you choose a service."
        case .summaries: "Which model writes summaries and names, and answers Ask."
        case .library: "Where your meetings are kept, and your other devices."
        case .privacy: "What leaves this iPhone, and how long recordings are kept."
        case .general: "How Chatterleaf looks, and what Copy takes along."
        case .about: "This version, help and licences."
        }
    }

    public var symbol: String {
        switch self {
        case .recording: "mic"
        case .transcription: "doc.text"
        case .summaries: "list.bullet"
        case .library: "folder"
        case .privacy: "lock"
        case .general: "gearshape"
        case .about: "info.circle"
        }
    }
}

public struct SettingInfo: Identifiable, Sendable, Equatable {
    public let id: String
    public let part: SettingsPart
    public let label, hint, words: String
    init(_ id: String, _ part: SettingsPart, _ label: String, _ hint: String, _ words: String) {
        (self.id, self.part, self.label, self.hint, self.words) = (id, part, label, hint, words)
    }
}

public let allSettings: [SettingInfo] = [
    .init("microphone", .recording, "Microphone", "The microphone to record from. Remembered for next time.", "mic input device headset airpods bluetooth"),
    .init("voice-isolation", .recording, "Voice Isolation", "Apple's setting that lifts voices out of a noisy room.", "microphone mode noise quiet hear standard wide spectrum"),
    .init("transcript-only", .recording, "Transcript only: do not save audio", "Saves the words and no audio file.", "no audio privacy consent words only"),
    .init("report", .recording, "Recording report", "What happened during the last recordings, to send if something went wrong.", "problem help log interrupted"),
    .init("speech-model", .transcription, "Speech model", "What turns speech into text.", "parakeet apple soniox whisper download language transcribe engine cloud key"),
    .init("confidence-dots", .transcription, "Show unsure words", "A small question mark beside a line the model was unsure of, while recording.", "confidence dots indicator accuracy"),
    .init("speaker-model", .transcription, "Speaker model", "Tells who said each line of a meeting whose audio is here.", "detect speakers voices people who diarization download"),
    .init("detect-on-save", .transcription, "Detect speakers when a recording ends", "Works for recordings that keep their audio. Thoughts are left out.", "automatic auto voices people who spoke"),
    .init("summary-model", .summaries, "Who writes summaries", "Used for summaries, names, Ask and the transcript check.", "ai model provider claude anthropic openai gpt gemini google groq openrouter apple intelligence llm key api"),
    .init("auto-summary", .summaries, "Summarize when a recording ends", "Writes a summary by itself. One you wrote is never replaced.", "automatic auto summary after recording"),
    .init("summary-language", .summaries, "Language of summaries", "For the summaries made from now on.", "translate english german french spanish"),
    .init("auto-name", .summaries, "Name meetings automatically", "A meeting with its first, dated name gets one from its topic.", "title rename naming"),
    .init("name-format", .summaries, "Name format", "How an automatic name is put together.", "title rename naming date topic template"),
    .init("sync", .library, "Sync with iCloud", "Your meetings and your keys on all your Apple devices. No Chatterleaf account.", "your devices icloud account key keychain vault folder computer mac windows iphone ipad share library"),
    .init("cloud", .privacy, "Send to cloud services", "Off: everything is done on this iPhone.", "internet online upload openai claude soniox privacy"),
    .init("retention", .privacy, "Keep audio", "Only the audio is deleted. Transcripts, summaries and notes stay.", "delete recordings retention storage space days"),
    .init("saved-audio", .privacy, "Audio on this iPhone", "Every recording still here, to share or transcribe again.", "storage disk space files recordings"),
    .init("reminder", .privacy, "Remind me to tell people", "A short note when a recording starts: let everyone know they are being recorded.", "consent notice law permission never show again"),
    .init("telling-people", .privacy, "Telling people you're recording", "Why it matters, and words you can use.", "consent notice law permission reminder"),
    .init("privacy-page", .privacy, "Your privacy", "What the app does with your data, in full.", "policy data"),
    .init("appearance", .general, "Appearance", "Light, dark, or as the iPhone is.", "theme dark mode light colour color night"),
    .init("copy-choices", .general, "What Copy takes along", "For a transcript you copy or share.", "timestamps speakers paragraphs clipboard"),
    .init("version", .about, "Version", "The version of Chatterleaf on this iPhone.", "about release number update"),
    .init("help", .about, "Help and feedback", "Questions and problems, on GitHub.", "support contact bug issue"),
    .init("licences", .about, "Licences", "The software and models Chatterleaf uses.", "license open source credits notices"),
]

private func folded(_ text: String) -> [String] {
    text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil).split { !$0.isLetter && !$0.isNumber }.map(String.init)
}

/// Settings that match what was typed, best first: every typed word begins a word of the setting's
/// name, line, section or other words. Names that match come before the rest.
public func searchSettings(_ query: String) -> [SettingInfo] {
    let typed = folded(query)
    guard !typed.isEmpty else { return [] }
    func begins(_ words: [String]) -> Int { typed.filter { t in words.contains { $0.hasPrefix(t) } }.count }
    return allSettings.enumerated()
        .filter { begins(folded("\($1.label) \($1.hint) \($1.words) \($1.part.title)")) == typed.count }
        .map { (order: $0, score: begins(folded($1.label)), info: $1) }
        .sorted { $0.score != $1.score ? $0.score > $1.score : $0.order < $1.order }
        .map(\.info)
}

/// One piece of the privacy sentence, with the setting behind it
public struct PrivacyPart: Equatable, Sendable {
    public let text: String
    public let setting: String?
}

/// One sentence saying what leaves the device. `soundTo` and `textTo` name the companies really
/// used now, nil for none; `summaries` is false when nothing can write them.
public func privacySentence(soundTo: String?, textTo: String?, summaries: Bool, retention: Retention, cloudAllowed: Bool) -> [PrivacyPart] {
    func p(_ text: String, _ setting: String? = nil) -> PrivacyPart { PrivacyPart(text: text, setting: setting) }
    var parts = soundTo.map { [p("The sound of live recordings "), p("goes to \($0)", "speech-model"), p(" to be turned into text, ")] }
        ?? [p("Speech is turned into text "), p("on this iPhone", "speech-model"), p(", ")]
    if let textTo {
        parts.append(p("summaries, names, Ask and the transcript check use \(textTo), so the transcript and your notes go there", "summary-model"))
    } else {
        parts.append(p(summaries ? "summaries are written on this iPhone" : "no summary model is set up yet", "summary-model"))
    }
    let keeps = switch retention {
    case .off: "audio is deleted once the transcript is saved"
    case .keep: "recordings are kept until you delete them"
    default: "recordings keep their audio for \(retention.label)"
    }
    parts += [p(", "), p(keeps, "retention"), p(", and ")]
    parts += [p(!cloudAllowed ? "nothing is sent to cloud services" : soundTo == nil && textTo == nil ? "cloud services are allowed but none is used" : "cloud services are allowed", "cloud"), p(".")]
    return parts
}
