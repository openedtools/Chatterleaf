// The built-in summary model, for an iPhone or iPad without Apple Intelligence: the rules that need
// no model to test. Which model a device can hold, which model on the device writes, the chat
// format, and the pins of the files. The desktop's design (`providers/builtin.rs`).

import Foundation

/// One model that can be downloaded, pinned to a revision, a size and a SHA-256.
public struct BuiltInFile: Equatable, Sendable {
    /// Written into the notes it makes
    public let id: String
    public let label: String
    public let repo: String
    public let revision: String
    public let path: String
    public let bytes: Int64
    public let sha256: String

    public init(id: String, label: String, repo: String, revision: String, path: String, bytes: Int64, sha256: String) {
        (self.id, self.label, self.repo, self.revision) = (id, label, repo, revision)
        (self.path, self.bytes, self.sha256) = (path, bytes, sha256)
    }

    public var url: URL { URL(string: "https://huggingface.co/\(repo)/resolve/\(revision)/\(path)")! }

    /// Memory a job takes: the whole file, though iOS may count less of it, and room to work in
    public var memory: Int64 { bytes + builtInWorkingMemory }
}

/// What a job takes beside the model file, rounded up from a measurement on a Mac (240 MB at 2B's size).
public let builtInWorkingMemory: Int64 = 300_000_000
/// Kept free for the rest of the app, the speech model included
public let builtInSpareMemory: Int64 = 250_000_000
/// The window opened for a job: prompt and answer together
public let builtInWindow = 8192
/// The longest answer, the room `Summarizer` keeps for one
public let builtInAnswerTokens = 1600

/// Best first: what the desktop suggests, under Apache-2.0. An A14 or newer comes with 4 GB of
/// memory or more, which this fits, so there is no smaller one yet.
public let builtInModels = [
    BuiltInFile(id: "qwen3.5-2b", label: "Qwen 3.5 2B", repo: "unsloth/Qwen3.5-2B-GGUF",
                revision: "f6d5376be1edb4d416d56da11e5397a961aca8ae", path: "Qwen3.5-2B-Q4_K_M.gguf", bytes: 1_280_835_840,
                sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223"),
]

/// The best model for a device, or nil when none fits. `memoryLimit` is what iOS lets this app
/// use in all. `fastGraphics` is an A14 or newer: on older ones the processor would have to do the
/// work, for many minutes a meeting.
public func builtInModel(memoryLimit: Int64, fastGraphics: Bool, from models: [BuiltInFile] = builtInModels) -> BuiltInFile? {
    guard fastGraphics else { return nil }
    return models.first { $0.memory + builtInSpareMemory <= memoryLimit }
}

/// Who writes on this device when no cloud provider does.
public enum LocalWriter: Equatable, Sendable { case apple, builtIn }

/// The built-in model when it is downloaded, and chosen or the only one that can.
public func localWriter(builtInChosen: Bool, builtInReady: Bool, appleWorks: Bool) -> LocalWriter {
    builtInReady && (builtInChosen || !appleWorks) ? .builtIn : .apple
}

/// Why a job may not run or go on, most pressing first.
public enum BuiltInHold: Equatable, Sendable {
    /// A recording is going on: it always comes first
    case recording
    /// iOS refuses graphics work in the background; the job starts again when the app is back
    case background
    /// iOS asked for memory back, or there is too little to start
    case memory
}

/// `memoryFree` is what the app may still take, `needed` what the model is about to (0 once loaded).
public func builtInHold(recording: Bool, background: Bool, memoryFree: Int64, needed: Int64) -> BuiltInHold? {
    if recording { return .recording }
    if background { return .background }
    return needed > 0 && memoryFree < needed ? .memory : nil
}

/// A piece of the prompt. Only the app's own marks may open or close a turn: the model reads
/// `marks: false` as plain letters, so nothing said in a meeting can pass for one.
public struct ChatPart: Equatable, Sendable {
    public let text: String
    public let marks: Bool
}

/// Qwen's chat format, asked to answer without its thinking step (as the desktop asks).
public func builtInChat(instructions: String, prompt: String) -> [ChatPart] {
    [ChatPart(text: "<|im_start|>system\n", marks: true), ChatPart(text: instructions, marks: false),
     ChatPart(text: "<|im_end|>\n<|im_start|>user\n", marks: true), ChatPart(text: prompt, marks: false),
     ChatPart(text: "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n", marks: true)]
}

/// How long the answer may get beside a prompt of `prompt` tokens; nil when too little is left.
public func builtInAnswerRoom(prompt: Int, window: Int = builtInWindow) -> Int? {
    let left = window - prompt
    return left >= 256 ? min(left, builtInAnswerTokens) : nil
}
