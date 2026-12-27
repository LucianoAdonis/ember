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

/// What the models on the device do next. Tests set it instead of sleeping.
final class LocalScript: @unchecked Sendable {
    static let shared = LocalScript()
    private let lock = NSLock()
    private var _failsToLoad = false, _finishes = false, _holdsStop = false
    private var _stops = 0, _benchmarks = 0
    private var _loads: [String] = []
    private var _answer = "local", _fallback = false
    private var _onLoad: (() -> Void)?
    private var _sent: [[ChatTurn]] = []
    private var held: [() -> Void] = []

    var failsToLoad: Bool { get { lock.withLock { _failsToLoad } } set { lock.withLock { _failsToLoad = newValue } } }
    /// Replies end by themselves; otherwise they wait to be stopped.
    var finishes: Bool { get { lock.withLock { _finishes } } set { lock.withLock { _finishes = newValue } } }
    /// A stopped reply ends only at `releaseStops()`, as while a long prompt is being read.
    var holdsStop: Bool { get { lock.withLock { _holdsStop } } set { lock.withLock { _holdsStop = newValue } } }
    /// The text of every reply.
    var answer: String { get { lock.withLock { _answer } } set { lock.withLock { _answer = newValue } } }
    /// Models load with a chat template llama.cpp doesn't know.
    var usesFallbackTemplate: Bool { get { lock.withLock { _fallback } } set { lock.withLock { _fallback = newValue } } }
    /// The path of every file that loaded.
    var loads: [String] { lock.withLock { _loads } }
    /// Runs just before a file is opened.
    var onLoad: (() -> Void)? { get { lock.withLock { _onLoad } } set { lock.withLock { _onLoad = newValue } } }
    var benchmarks: Int { lock.withLock { _benchmarks } }
    var stops: Int { lock.withLock { _stops } }
    /// The turns of every request to a model on the device.
    var sent: [[ChatTurn]] { lock.withLock { _sent } }

    func reset() {
        lock.withLock {
            (_failsToLoad, _finishes, _holdsStop, _stops, _sent, held) = (false, false, false, 0, [], [])
            (_loads, _benchmarks, _answer, _fallback, _onLoad) = ([], 0, "local", false, nil)
        }
    }
    func loaded(_ path: String) { lock.withLock { _loads.append(path) } }
    func benchmarked() { lock.withLock { _benchmarks += 1 } }
    func record(_ turns: [ChatTurn]) { lock.withLock { _sent.append(turns) } }
    func stopped(_ end: @escaping () -> Void) {
        let now = lock.withLock { () -> Bool in
            _stops += 1
            if _holdsStop { held.append(end) }
            return !_holdsStop
        }
        if now { end() }
    }
    func releaseStops() {
        let ends = lock.withLock { () -> [() -> Void] in
            defer { held = [] }
            _holdsStop = false
            return held
        }
        ends.forEach { $0() }
    }
}

/// A model on the device that answers as `LocalScript` says.
final class LlamaEngine: @unchecked Sendable {
    let report: LoadReport
    private let lock = NSLock()
    private var reply: AsyncThrowingStream<GenerationEvent, Error>.Continuation?

    private init(options: LoadOptions) {
        report = LoadReport(modelDescription: "", fileBytes: 0, parameterCount: 0, loadSeconds: 0, contextLength: 0,
                            batchSize: 0, threads: 0, options: options, chatTemplate: nil, usesFallbackTemplate: LocalScript.shared.usesFallbackTemplate)
    }

    struct LoadFailed: Error {}

    static func load(path: String, options: LoadOptions) throws -> LlamaEngine {
        if LocalScript.shared.failsToLoad { throw LoadFailed() }
        LocalScript.shared.onLoad?()
        LocalScript.shared.loaded(path)
        return LlamaEngine(options: options)
    }

    func generate(messages: [ChatTurn], params: SamplingParams) -> AsyncThrowingStream<GenerationEvent, Error> {
        LocalScript.shared.record(messages)
        let (stream, continuation) = AsyncThrowingStream.makeStream(of: GenerationEvent.self)
        lock.withLock { reply = continuation }
        continuation.yield(.text(LocalScript.shared.answer))
        if LocalScript.shared.finishes { Self.end(continuation, .endOfTurn) }
        return stream
    }

    func stop() {
        guard let reply = lock.withLock({ self.reply }) else { return }
        LocalScript.shared.stopped { Self.end(reply, .cancelled) }
    }

    private static func end(_ reply: AsyncThrowingStream<GenerationEvent, Error>.Continuation, _ reason: StopReason) {
        reply.yield(.finished(GenerationStats(
            promptTokens: 0, promptTokensEvaluated: 0, promptSeconds: 0, generatedTokens: 1,
            generationSeconds: 0, droppedTurns: 0, stopReason: reason)))
        reply.finish()
    }

    func reset() async {}
    func benchmark() async throws -> BenchmarkResult {
        LocalScript.shared.benchmarked()
        return BenchmarkResult(promptTokens: 0, promptTokensPerSecond: 0, generatedTokens: 0, generationTokensPerSecond: 0)
    }
}
