import Foundation

// Stand-ins for the parts of Cinder that need iOS or llama.cpp, so ChatSession itself can
// be tested. Only Package.swift builds this file; the app never sees it.

struct ModelFile: Identifiable, Hashable, Sendable {
    var url: URL
    var bytes: UInt64 = 0
    var id: URL { url }
    var name: String { url.deletingPathExtension().lastPathComponent }
}

struct DeviceSnapshot: Sendable {
    var availableBytes: UInt64 = 0
    var footprintBytes: UInt64 = 0
    var thermalState = "nominal"
}

struct DeviceInfo: Sendable {
    var modelIdentifier = "test", systemVersion = "", gpuName = ""
    var processorCount = 1
    var physicalMemoryBytes: UInt64 = 0, gpuWorkingSetBytes: UInt64 = 0, launchBudgetBytes: UInt64 = 0
    static func current() -> DeviceInfo { DeviceInfo() }
}

enum DeviceMetrics {
    static func snapshot() -> DeviceSnapshot { DeviceSnapshot() }
    static func physicalFootprint() -> UInt64 { 0 }
}

extension UInt64 { var byteString: String { "\(self) B" } }

/// A model on the device that writes "local", then waits and is slow to stop.
final class LlamaEngine: @unchecked Sendable {
    let report: LoadReport
    private let lock = NSLock()
    private var reply: AsyncThrowingStream<GenerationEvent, Error>.Continuation?

    private init(options: LoadOptions) {
        report = LoadReport(modelDescription: "", fileBytes: 0, parameterCount: 0, loadSeconds: 0, contextLength: 0,
                            batchSize: 0, threads: 0, options: options, chatTemplate: nil, usesFallbackTemplate: false)
    }

    static func load(path: String, options: LoadOptions) throws -> LlamaEngine {
        Thread.sleep(forTimeInterval: 0.02)
        return LlamaEngine(options: options)
    }

    func generate(messages: [ChatTurn], params: SamplingParams) -> AsyncThrowingStream<GenerationEvent, Error> {
        let (stream, continuation) = AsyncThrowingStream.makeStream(of: GenerationEvent.self)
        lock.withLock { reply = continuation }
        continuation.yield(.text("local"))
        return stream
    }

    func stop() {
        let reply = lock.withLock { self.reply }
        Task {
            try? await Task.sleep(for: .milliseconds(50))
            reply?.yield(.finished(GenerationStats(
                promptTokens: 0, promptTokensEvaluated: 0, promptSeconds: 0, generatedTokens: 1,
                generationSeconds: 0, droppedTurns: 0, stopReason: .cancelled)))
            reply?.finish()
        }
    }

    func reset() async {}
    func benchmark() async throws -> BenchmarkResult {
        BenchmarkResult(promptTokens: 0, promptTokensPerSecond: 0, generatedTokens: 0, generationTokensPerSecond: 0)
    }
}
