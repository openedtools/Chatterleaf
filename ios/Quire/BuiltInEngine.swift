// The built-in summary model's engine: llama.cpp on the graphics processor (the desktop's
// `model-runner/src/engine.rs`). Everything here blocks, so it is only used from the one queue in
// BuiltInModel.swift. Nothing in this file can reach the network.

import Foundation
import llama
import RecordingKit

/// Raised from any thread to stop the engine between two steps.
final class StopFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var raised = false
    var isRaised: Bool { lock.withLock { raised } }
    func raise() { lock.withLock { raised = true } }
}

enum EngineError: Error, Equatable {
    case notLoaded
    case noMemory
    case tooLong
    case stopped
    case failed
}

final class BuiltInEngine {
    /// Prompt tokens read at a time: few, so a stop is felt within a second or so on a phone
    private static let step = 256

    private let model: OpaquePointer
    private let context: OpaquePointer
    private let vocab: OpaquePointer

    private static let started: Void = {
        // Keeps the model's pages out of the memory iOS cannot take back, and stops a thread that
        // would hold on to them for three minutes after a job
        setenv("GGML_METAL_NO_RESIDENCY", "1", 1)
        // llama.cpp's own log can name files, and is not needed
        llama_log_set({ _, _, _ in }, nil)
        llama_backend_init()
    }()

    init(file: URL, window: Int = builtInWindow, graphics: Bool = true) throws(EngineError) {
        _ = Self.started
        var wanted = llama_model_default_params()
        wanted.n_gpu_layers = graphics ? -1 : 0
        // Read from the file as it is needed, never copied: iOS can drop such pages and read them again
        wanted.use_mmap = true
        wanted.use_extra_bufts = false
        guard let model = llama_model_load_from_file(file.path, wanted) else { throw .notLoaded }
        var shape = llama_context_default_params()
        shape.n_ctx = UInt32(window)
        shape.n_batch = UInt32(Self.step)
        shape.n_ubatch = UInt32(Self.step)
        shape.offload_kqv = graphics
        shape.op_offload = graphics
        // Half the processor, so the app stays quick
        let threads = Int32(max(1, ProcessInfo.processInfo.activeProcessorCount / 2))
        shape.n_threads = threads
        shape.n_threads_batch = threads
        guard let context = llama_init_from_model(model, shape) else {
            llama_model_free(model)
            throw .noMemory
        }
        self.model = model
        self.context = context
        vocab = llama_model_get_vocab(model)
    }

    deinit {
        llama_free(context)
        llama_model_free(model)
    }

    /// Prompt and answer lengths and times of the last job, for finding out why one was slow
    struct Timing: Sendable {
        var promptTokens = 0, answerTokens = 0
        var reading = 0.0, writing = 0.0
    }
    private(set) var timing = Timing()

    func answer(_ parts: [ChatPart], stop: StopFlag) throws(EngineError) -> String {
        timing = Timing()
        var tokens: [llama_token] = []
        for part in parts { tokens += try tokenize(part) }
        guard let room = builtInAnswerRoom(prompt: tokens.count, window: Int(llama_n_ctx(context))) else { throw .tooLong }
        timing.promptTokens = tokens.count

        // Nothing of the last job is left in the model's memory
        llama_memory_clear(llama_get_memory(context), true)
        // Felt inside a step too, where the processor does the work
        llama_set_abort_callback(context, { Unmanaged<StopFlag>.fromOpaque($0!).takeUnretainedValue().isRaised }, Unmanaged.passUnretained(stop).toOpaque())
        defer { llama_set_abort_callback(context, nil, nil) }

        var clock = Date()
        for start in stride(from: 0, to: tokens.count, by: Self.step) {
            try read(Array(tokens[start..<min(start + Self.step, tokens.count)]), stop: stop)
        }
        timing.reading = Date().timeIntervalSince(clock)

        clock = Date()
        defer { timing.writing = Date().timeIntervalSince(clock) }
        let pick = sampler()
        defer { llama_sampler_free(pick) }
        var written: [UInt8] = []
        for _ in 0..<room {
            let token = llama_sampler_sample(pick, context, -1)
            if llama_vocab_is_eog(vocab, token) { return String(decoding: written, as: UTF8.self) }
            written += spell(token)
            timing.answerTokens += 1
            try read([token], stop: stop)
        }
        // Cut off at the limit: never handed back as if it were whole (as with a cloud model)
        throw .tooLong
    }

    private func read(_ tokens: [llama_token], stop: StopFlag) throws(EngineError) {
        if stop.isRaised { throw .stopped }
        var tokens = tokens
        let result = tokens.withUnsafeMutableBufferPointer { llama_decode(context, llama_batch_get_one($0.baseAddress, Int32($0.count))) }
        guard result == 0 else {
            if stop.isRaised { throw .stopped }
            // 1: no room left in the window
            throw result == 1 ? .tooLong : .failed
        }
    }

    private func tokenize(_ part: ChatPart) throws(EngineError) -> [llama_token] {
        let text = Array(part.text.utf8CString)
        let length = Int32(text.count - 1)
        guard length > 0 else { return [] }
        var tokens = [llama_token](repeating: 0, count: Int(length) + 8)
        let count = llama_tokenize(vocab, text, length, &tokens, Int32(tokens.count), false, part.marks)
        guard count >= 0 else { throw .failed }
        return Array(tokens[..<Int(count)])
    }

    /// A token's bytes, which can be part of a letter. The model's own marks have none.
    private func spell(_ token: llama_token) -> [UInt8] {
        var piece = [CChar](repeating: 0, count: 64)
        var count = llama_token_to_piece(vocab, token, &piece, Int32(piece.count), 0, false)
        if count < 0 {
            piece = [CChar](repeating: 0, count: Int(-count))
            count = llama_token_to_piece(vocab, token, &piece, Int32(piece.count), 0, false)
        }
        return piece.prefix(Int(max(0, count))).map(UInt8.init(bitPattern:))
    }

    /// How Qwen likes to pick its words: the desktop's values
    private func sampler() -> UnsafeMutablePointer<llama_sampler> {
        let chain = llama_sampler_chain_init(llama_sampler_chain_default_params())!
        llama_sampler_chain_add(chain, llama_sampler_init_penalties(256, 1.05, 0, 0.3))
        llama_sampler_chain_add(chain, llama_sampler_init_top_k(20))
        llama_sampler_chain_add(chain, llama_sampler_init_top_p(0.8, 1))
        llama_sampler_chain_add(chain, llama_sampler_init_temp(0.5))
        llama_sampler_chain_add(chain, llama_sampler_init_dist(UInt32.random(in: 0...UInt32.max)))
        return chain
    }
}
