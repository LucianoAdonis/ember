import Foundation
import llama

/// One message in the conversation as llama.cpp's chat template sees it.
struct ChatTurn: Sendable, Equatable {
    var role: String // "system", "user" or "assistant"
    var content: String
}

struct LoadOptions: Sendable, Equatable {
    var contextLength: Int32 = 4096
    /// Quantize the KV cache to q8_0 (needs flash attention). Roughly halves context memory.
    var quantizedKV: Bool = false
    /// Offload every layer to the GPU with Metal. Off runs on the CPU only.
    var useGPU: Bool = true
}

struct SamplingParams: Sendable, Equatable {
    var temperature: Float = 0.8
    var minP: Float = 0.05
    var repeatPenalty: Float = 1.1
    var repeatLastN: Int32 = 64
    var maxTokens: Int = 512
}

struct LoadReport: Sendable {
    var modelDescription: String
    var fileBytes: UInt64
    var parameterCount: UInt64
    var loadSeconds: Double
    var contextLength: Int32
    var batchSize: Int32
    var threads: Int32
    var options: LoadOptions
    /// The template text embedded in the GGUF, if any.
    var chatTemplate: String?
    /// True when llama.cpp did not recognize the model's template and chatml is used instead.
    var usesFallbackTemplate: Bool
}

enum StopReason: String, Sendable, Codable {
    case endOfTurn = "end of turn"
    case maxTokens = "token limit"
    case contextFull = "context full"
    case cancelled = "stopped"
}

struct GenerationStats: Sendable, Codable, Equatable {
    var promptTokens: Int
    /// Prompt tokens actually evaluated; the rest were reused from the KV cache.
    var promptTokensEvaluated: Int
    var promptSeconds: Double
    var generatedTokens: Int
    var generationSeconds: Double
    var droppedTurns: Int
    var stopReason: StopReason
    /// The reply came from a server on the person's computer, not from this device.
    var onComputer = false

    var promptTokensPerSecond: Double {
        promptSeconds > 0 ? Double(promptTokensEvaluated) / promptSeconds : 0
    }
    var generationTokensPerSecond: Double {
        generationSeconds > 0 ? Double(generatedTokens) / generationSeconds : 0
    }
}

struct BenchmarkResult: Sendable, Codable {
    var promptTokens: Int
    var promptTokensPerSecond: Double
    var generatedTokens: Int
    var generationTokensPerSecond: Double
}

enum GenerationEvent: Sendable {
    case text(String)
    case finished(GenerationStats)
}

enum EngineError: LocalizedError {
    case modelLoadFailed(String)
    case contextFailed
    case templateFailed
    case tokenizeFailed
    case decodeFailed(Int32)
    case promptTooLong(tokens: Int, context: Int)

    var errorDescription: String? {
        switch self {
        case .modelLoadFailed(let name):
            return "Could not load \(name). The file may be damaged, not a GGUF, or too big for this device's memory."
        case .contextFailed:
            return "The model loaded but the context could not be created. Try a shorter context length."
        case .templateFailed:
            return "Could not format the chat with this model's template."
        case .tokenizeFailed:
            return "Could not tokenize the prompt."
        case .decodeFailed(let code):
            return "llama.cpp failed while evaluating (code \(code)). Memory may have run out; try a shorter context."
        case .promptTooLong(let tokens, let context):
            return "The prompt needs \(tokens) tokens but the context holds \(context). Clear the chat or load with a longer context."
        }
    }
}

/// Owns one llama.cpp model and context. All llama.cpp calls run on a private
/// serial queue so long evaluations never block Swift's cooperative threads.
final class LlamaEngine: @unchecked Sendable {
    let report: LoadReport

    private let model: OpaquePointer
    private let ctx: OpaquePointer
    private let vocab: OpaquePointer
    private let batch: OpaquePointer
    private let templateText: String?
    private let queue = DispatchQueue(label: "cinder.llama", qos: .userInitiated)

    /// Tokens currently in the KV cache for sequence 0, used to reuse the shared prefix between turns.
    private var cachedTokens: [llama_token] = []

    private let cancelLock = NSLock()
    private var cancelRequested = false

    private static let backendInit: Void = {
        llama_backend_init()
    }()

    private init(model: OpaquePointer, ctx: OpaquePointer, report: LoadReport, templateText: String?) {
        self.model = model
        self.ctx = ctx
        self.vocab = llama_model_get_vocab(model)
        self.batch = llama_batch_ext_init(ctx)
        self.report = report
        self.templateText = templateText
    }

    deinit {
        llama_batch_ext_free(batch)
        llama_free(ctx)
        llama_model_free(model)
    }

    // MARK: Loading

    /// Loads a GGUF file. Blocks for seconds; call it off the main thread.
    static func load(path: String, options: LoadOptions) throws -> LlamaEngine {
        _ = backendInit
        let started = Date()

        var modelParams = llama_model_default_params()
        #if targetEnvironment(simulator)
        modelParams.n_gpu_layers = 0
        #else
        modelParams.n_gpu_layers = options.useGPU ? 999 : 0
        #endif

        guard let model = llama_model_load_from_file(path, modelParams) else {
            throw EngineError.modelLoadFailed((path as NSString).lastPathComponent)
        }

        let threads = Int32(max(1, min(8, ProcessInfo.processInfo.activeProcessorCount - 2)))
        var ctxParams = llama_context_default_params()
        ctxParams.n_ctx = UInt32(options.contextLength)
        ctxParams.n_batch = 512
        ctxParams.n_ubatch = 512
        ctxParams.n_threads = threads
        ctxParams.n_threads_batch = threads
        if options.quantizedKV {
            ctxParams.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_ENABLED
            ctxParams.type_k = GGML_TYPE_Q8_0
            ctxParams.type_v = GGML_TYPE_Q8_0
        }

        guard let ctx = llama_init_from_model(model, ctxParams) else {
            llama_model_free(model)
            throw EngineError.contextFailed
        }

        var descBuffer = [CChar](repeating: 0, count: 256)
        let descLength = llama_model_desc(model, &descBuffer, descBuffer.count)
        let description = descLength > 0 ? String(cString: descBuffer) : "unknown"

        let template = llama_model_chat_template(model, nil).map { String(cString: $0) }
        let fileBytes = (try? FileManager.default.attributesOfItem(atPath: path)[.size] as? NSNumber)?.uint64Value
            ?? llama_model_size(model)

        var report = LoadReport(
            modelDescription: description,
            fileBytes: fileBytes,
            parameterCount: llama_model_n_params(model),
            loadSeconds: Date().timeIntervalSince(started),
            contextLength: Int32(llama_n_ctx(ctx)),
            batchSize: Int32(llama_n_batch(ctx)),
            threads: threads,
            options: options,
            chatTemplate: template,
            usesFallbackTemplate: false
        )
        // Probe the template once: llama.cpp only knows a fixed list of templates.
        let probe = [ChatTurn(role: "user", content: "hi")]
        if LlamaEngine.apply(template: template, to: probe, addAssistant: true) == nil {
            report.usesFallbackTemplate = true
        }
        return LlamaEngine(
            model: model,
            ctx: ctx,
            report: report,
            templateText: report.usesFallbackTemplate ? nil : template
        )
    }

    // MARK: Generation

    /// Streams the assistant's reply to `messages`. Cancel the consuming task (or call
    /// `stop()`) to end early; the stream then finishes with stop reason `.cancelled`.
    func generate(messages: [ChatTurn], params: SamplingParams) -> AsyncThrowingStream<GenerationEvent, Error> {
        AsyncThrowingStream { continuation in
            setCancel(false)
            continuation.onTermination = { [weak self] reason in
                if case .cancelled = reason { self?.stop() }
            }
            queue.async { [self] in
                do {
                    let stats = try runGeneration(messages: messages, params: params) { text in
                        continuation.yield(.text(text))
                    }
                    continuation.yield(.finished(stats))
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
        }
    }

    func stop() {
        setCancel(true)
    }

    /// Clears the KV cache, for example when the chat is cleared.
    func reset() async {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            queue.async { [self] in
                llama_memory_clear(llama_get_memory(ctx), true)
                cachedTokens.removeAll()
                done.resume()
            }
        }
    }

    /// Measures raw prompt and generation speed the way llama-bench does (pp then tg),
    /// independent of chat formatting. Clears the KV cache.
    func benchmark(promptTokens: Int = 512, generatedTokens: Int = 128) async throws -> BenchmarkResult {
        try await withCheckedThrowingContinuation { continuation in
            queue.async { [self] in
                do {
                    continuation.resume(returning: try runBenchmark(pp: promptTokens, tg: generatedTokens))
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    // MARK: Internals (run on `queue`)

    private var isCancelled: Bool {
        cancelLock.lock()
        defer { cancelLock.unlock() }
        return cancelRequested
    }

    private func setCancel(_ value: Bool) {
        cancelLock.lock()
        cancelRequested = value
        cancelLock.unlock()
    }

    private func runGeneration(
        messages: [ChatTurn],
        params: SamplingParams,
        emit: (String) -> Void
    ) throws -> GenerationStats {
        let nCtx = Int(llama_n_ctx(ctx))
        let reserve = min(params.maxTokens, nCtx / 2)

        // Format, dropping the oldest turns (never the system prompt or the last message) until it fits.
        var turns = messages
        var dropped = 0
        var tokens: [llama_token]
        while true {
            guard let prompt = LlamaEngine.apply(template: templateText, to: turns, addAssistant: true) else {
                throw EngineError.templateFailed
            }
            tokens = try tokenize(prompt)
            if tokens.count + reserve <= nCtx { break }
            let firstDroppable = turns.first?.role == "system" ? 1 : 0
            if turns.count - firstDroppable <= 1 {
                throw EngineError.promptTooLong(tokens: tokens.count + reserve, context: nCtx)
            }
            turns.remove(at: firstDroppable)
            dropped += 1
        }

        // Reuse the KV cache for the prefix shared with the previous turn.
        var common = 0
        while common < cachedTokens.count, common < tokens.count, cachedTokens[common] == tokens[common] {
            common += 1
        }
        if common == tokens.count { common -= 1 } // always evaluate at least one token to get logits
        let memory = llama_get_memory(ctx)
        if !llama_memory_seq_rm(memory, 0, Int32(common), -1) {
            llama_memory_clear(memory, true)
            common = 0
        }
        cachedTokens = Array(tokens[0..<common])

        let promptStart = DispatchTime.now()
        try decode(tokens[common...], startPos: Int32(common))
        let promptSeconds = seconds(since: promptStart)

        let sampler = makeSampler(params)
        defer { llama_sampler_free(sampler) }

        let genStart = DispatchTime.now()
        var generated = 0
        var pending: [UInt8] = []
        var stop = StopReason.maxTokens
        while generated < params.maxTokens {
            if isCancelled { stop = .cancelled; break }
            if cachedTokens.count >= nCtx { stop = .contextFull; break }

            let token = llama_sampler_sample(sampler, ctx, -1)
            if llama_vocab_is_eog(vocab, token) { stop = .endOfTurn; break }

            pending.append(contentsOf: piece(token))
            let text = UTF8Stream.takeComplete(&pending)
            if !text.isEmpty { emit(text) }

            try decode([token][...], startPos: Int32(cachedTokens.count))
            generated += 1
        }
        if !pending.isEmpty { emit(String(decoding: pending, as: UTF8.self)) }

        return GenerationStats(
            promptTokens: tokens.count,
            promptTokensEvaluated: tokens.count - common,
            promptSeconds: promptSeconds,
            generatedTokens: generated,
            generationSeconds: seconds(since: genStart),
            droppedTurns: dropped,
            stopReason: stop
        )
    }

    /// Evaluates `tokens` at consecutive positions in chunks of n_batch, asking for logits
    /// only for the very last token, and records them in `cachedTokens`.
    private func decode(_ tokens: ArraySlice<llama_token>, startPos: Int32) throws {
        let chunk = Int(llama_n_batch(ctx))
        var index = tokens.startIndex
        var pos = startPos
        while index < tokens.endIndex {
            let end = min(index + chunk, tokens.endIndex)
            llama_batch_ext_clear(batch)
            for i in index..<end {
                let slot = llama_batch_ext_add_token(batch, 0, tokens[i])
                guard slot >= 0 else { throw EngineError.decodeFailed(slot) }
                var p = pos
                llama_batch_ext_set_pos(batch, slot, &p)
                if i == tokens.endIndex - 1 {
                    llama_batch_ext_set_output_logits(batch, slot, true)
                }
                pos += 1
            }
            let result = llama_process(ctx, LLAMA_PROCESS_TYPE_DECODE, batch)
            guard result == 0 else {
                // Keep our record in line with whatever the cache holds now.
                llama_memory_clear(llama_get_memory(ctx), true)
                cachedTokens.removeAll()
                throw EngineError.decodeFailed(result)
            }
            cachedTokens.append(contentsOf: tokens[index..<end])
            index = end
        }
    }

    private func makeSampler(_ params: SamplingParams) -> UnsafeMutablePointer<llama_sampler> {
        let chain = llama_sampler_chain_init(llama_sampler_chain_default_params())!
        llama_sampler_chain_add(chain, llama_sampler_init_penalties(
            llama_vocab_n_tokens(vocab), params.repeatLastN, params.repeatPenalty, 0, 0))
        llama_sampler_chain_add(chain, llama_sampler_init_min_p(params.minP, 1))
        llama_sampler_chain_add(chain, llama_sampler_init_temp(params.temperature))
        llama_sampler_chain_add(chain, llama_sampler_init_dist(UInt32.random(in: 0...UInt32.max - 1)))
        return chain
    }

    private func runBenchmark(pp: Int, tg: Int) throws -> BenchmarkResult {
        let memory = llama_get_memory(ctx)
        let nCtx = Int(llama_n_ctx(ctx))
        let pp = min(pp, nCtx - tg - 1)
        let filler = llama_vocab_bos(vocab) >= 0 ? llama_vocab_bos(vocab) : 0

        llama_memory_clear(memory, true)
        cachedTokens.removeAll()

        let ppStart = DispatchTime.now()
        try decode(Array(repeating: filler, count: pp)[...], startPos: 0)
        llama_synchronize(ctx)
        let ppSeconds = seconds(since: ppStart)

        let tgStart = DispatchTime.now()
        for _ in 0..<tg {
            try decode([filler][...], startPos: Int32(cachedTokens.count))
            llama_synchronize(ctx)
        }
        let tgSeconds = seconds(since: tgStart)

        llama_memory_clear(memory, true)
        cachedTokens.removeAll()

        return BenchmarkResult(
            promptTokens: pp,
            promptTokensPerSecond: ppSeconds > 0 ? Double(pp) / ppSeconds : 0,
            generatedTokens: tg,
            generationTokensPerSecond: tgSeconds > 0 ? Double(tg) / tgSeconds : 0
        )
    }

    private func tokenize(_ text: String) throws -> [llama_token] {
        let bytes = Array(text.utf8CString) // NUL-terminated
        let length = Int32(bytes.count - 1)
        var tokens = [llama_token](repeating: 0, count: Int(length) + 8)
        var count = llama_tokenize(vocab, bytes, length, &tokens, Int32(tokens.count), true, true)
        if count < 0, count != Int32.min {
            tokens = [llama_token](repeating: 0, count: Int(-count))
            count = llama_tokenize(vocab, bytes, length, &tokens, Int32(tokens.count), true, true)
        }
        guard count >= 0 else { throw EngineError.tokenizeFailed }
        tokens.removeSubrange(Int(count)...)
        // Templates that write the BOS text themselves end up with two BOS tokens.
        let bos = llama_vocab_bos(vocab)
        if tokens.count >= 2, bos >= 0, tokens[0] == bos, tokens[1] == bos {
            tokens.removeFirst()
        }
        return tokens
    }

    private func piece(_ token: llama_token) -> [UInt8] {
        var buffer = [CChar](repeating: 0, count: 64)
        var count = llama_token_to_piece(vocab, token, &buffer, Int32(buffer.count), 0, false)
        if count < 0 {
            buffer = [CChar](repeating: 0, count: Int(-count))
            count = llama_token_to_piece(vocab, token, &buffer, Int32(buffer.count), 0, false)
        }
        return buffer.prefix(Int(max(count, 0))).map { UInt8(bitPattern: $0) }
    }

    private func seconds(since start: DispatchTime) -> Double {
        Double(DispatchTime.now().uptimeNanoseconds - start.uptimeNanoseconds) / 1_000_000_000
    }

    /// Formats `turns` with a chat template (the model's own, or chatml when nil).
    /// Returns nil when llama.cpp does not support the template.
    static func apply(template: String?, to turns: [ChatTurn], addAssistant: Bool) -> String? {
        let roles = turns.map { strdup($0.role)! }
        let contents = turns.map { strdup($0.content)! }
        defer {
            roles.forEach { free($0) }
            contents.forEach { free($0) }
        }
        let messages = zip(roles, contents).map { llama_chat_message(role: UnsafePointer($0), content: UnsafePointer($1)) }
        let estimate = max(1024, turns.reduce(0) { $0 + $1.content.utf8.count + $1.role.utf8.count } * 2 + 256)

        func run(_ tmpl: UnsafePointer<CChar>?) -> String? {
            var buffer = [CChar](repeating: 0, count: estimate)
            var length = llama_chat_apply_template(tmpl, messages, messages.count, addAssistant, &buffer, Int32(buffer.count))
            if length > Int32(buffer.count) {
                buffer = [CChar](repeating: 0, count: Int(length) + 1)
                length = llama_chat_apply_template(tmpl, messages, messages.count, addAssistant, &buffer, Int32(buffer.count))
            }
            guard length >= 0 else { return nil }
            return String(decoding: buffer.prefix(Int(length)).map { UInt8(bitPattern: $0) }, as: UTF8.self)
        }

        if let template {
            return template.withCString { run($0) }
        }
        return run(nil)
    }
}

/// Splits a byte stream into complete UTF-8 text, holding back a trailing partial
/// character (an emoji split across two tokens, for example) until the rest arrives.
enum UTF8Stream {
    static func takeComplete(_ bytes: inout [UInt8]) -> String {
        guard !bytes.isEmpty else { return "" }
        var cut = bytes.count
        var i = bytes.count - 1
        var continuation = 0
        while i >= 0, continuation < 4 {
            let byte = bytes[i]
            if byte & 0xC0 == 0x80 { // continuation byte
                continuation += 1
                i -= 1
                continue
            }
            let needed = byte >= 0xF0 ? 4 : byte >= 0xE0 ? 3 : byte >= 0xC0 ? 2 : 1
            if bytes.count - i < needed { cut = i }
            break
        }
        let text = String(decoding: bytes[0..<cut], as: UTF8.self)
        bytes.removeFirst(cut)
        return text
    }
}
