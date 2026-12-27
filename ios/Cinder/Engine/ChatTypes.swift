import Foundation

// What a chat needs from any engine, on this device (LlamaEngine) or on the
// person's computer (RemoteEngine). No llama.cpp here, so `swift test` can build it.

/// One message in the conversation as llama.cpp's chat template sees it.
struct ChatTurn: Sendable, Equatable {
    var role: String // "system", "user" or "assistant"
    var content: String
}

struct SamplingParams: Sendable, Equatable {
    var temperature: Float = 0.8
    var minP: Float = 0.05
    var repeatPenalty: Float = 1.1
    var repeatLastN: Int32 = 64
    var maxTokens: Int = 512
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

enum GenerationEvent: Sendable {
    case text(String)
    case finished(GenerationStats)
}

struct LoadOptions: Sendable, Equatable {
    var contextLength: Int32 = 4096
    /// Quantize the KV cache to q8_0 (needs flash attention). Roughly halves context memory.
    var quantizedKV: Bool = false
    /// Offload every layer to the GPU with Metal. Off runs on the CPU only.
    var useGPU: Bool = true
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

struct BenchmarkResult: Sendable, Codable {
    var promptTokens: Int
    var promptTokensPerSecond: Double
    var generatedTokens: Int
    var generationTokensPerSecond: Double
}
