import Foundation
import Observation

struct ChatMessage: Identifiable, Equatable {
    enum Role: String { case user, assistant, notice }
    let id = UUID()
    var role: Role
    var text: String
    var stats: GenerationStats?
}

/// One measurement, kept in memory and exported as a Markdown report.
struct Measurement: Identifiable {
    enum Kind {
        case load(LoadReport, before: DeviceSnapshot, after: DeviceSnapshot)
        case loadFailed(model: String, options: LoadOptions, error: String, before: DeviceSnapshot)
        case generation(GenerationStats, peakFootprint: UInt64, snapshot: DeviceSnapshot)
        case benchmark(BenchmarkResult, peakFootprint: UInt64, snapshot: DeviceSnapshot)
    }
    let id = UUID()
    let date = Date()
    var model: String
    var kind: Kind
}

/// The loaded model, the conversation, and live device numbers.
@MainActor
@Observable
final class ChatSession {
    let device = DeviceInfo.current()

    private(set) var engine: LlamaEngine?
    private(set) var loadedModel: ModelFile?
    /// A model on the person's computer. At most one of `engine` and `remote` is set.
    private(set) var remote: RemoteEngine?
    private(set) var loadingModel: ModelFile?
    private(set) var isGenerating = false
    private(set) var isBenchmarking = false
    private(set) var messages: [ChatMessage] = []
    private(set) var measurements: [Measurement] = []
    private(set) var live = DeviceMetrics.snapshot()
    /// Highest footprint seen since the current model started loading.
    private(set) var peakFootprint: UInt64 = 0

    /// The name of the model that answers, wherever it runs.
    var activeModelName: String? { loadedModel?.name ?? remote?.model.name }

    var systemPrompt = "You are a helpful, friendly assistant."
    var loadOptions = LoadOptions()
    var sampling = SamplingParams()
    var lastError: String?

    private var generationTask: Task<Void, Never>?
    private var sampler: Timer?

    init() {
        startSampling()
    }

    // MARK: Model

    func load(_ model: ModelFile) async {
        await unload() // free the previous model before loading the next one
        loadedModel = nil
        messages.removeAll()
        loadingModel = model
        defer { loadingModel = nil }

        let before = DeviceMetrics.snapshot()
        peakFootprint = before.footprintBytes
        let options = loadOptions
        let path = model.url.path
        let result: Result<LlamaEngine, Error> = await Task.detached(priority: .userInitiated) {
            Result { try LlamaEngine.load(path: path, options: options) }
        }.value
        let after = DeviceMetrics.snapshot()
        notePeak(after.footprintBytes)

        switch result {
        case .success(let engine):
            self.engine = engine
            loadedModel = model
            measurements.append(Measurement(model: model.name, kind: .load(engine.report, before: before, after: after)))
            if engine.report.usesFallbackTemplate {
                messages.append(ChatMessage(role: .notice, text: "This model's chat template is not one llama.cpp knows, so chatml is used. Replies may be off."))
            }
        case .failure(let error):
            lastError = error.localizedDescription
            measurements.append(Measurement(model: model.name, kind: .loadFailed(
                model: model.name, options: options, error: error.localizedDescription, before: before)))
        }
    }

    /// Chats with a model on the person's computer instead of one on this device.
    func use(_ model: RemoteModel) async {
        guard loadingModel == nil else { return }
        await unload()
        remote = RemoteEngine(model: model, transport: HTTPTransport())
    }

    func unload() async {
        stopGenerating()
        await generationTask?.value // the engine's queue keeps it alive until the reply ends
        engine = nil
        remote = nil
        loadedModel = nil
        messages.removeAll()
    }

    // MARK: Chat

    func send(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, engine != nil || remote != nil, !isGenerating else { return }
        messages.append(ChatMessage(role: .user, text: trimmed))
        respond()
    }

    /// Replaces the last reply with a new one.
    func regenerate() {
        guard !isGenerating, messages.last?.role == .assistant else { return }
        messages.removeLast()
        respond()
    }

    /// Asks the engine to stop after the current token; the reply keeps its stats.
    func stopGenerating() {
        engine?.stop()
        remote?.stop()
    }

    func clearChat() {
        stopGenerating()
        messages.removeAll()
        if let engine { Task { await engine.reset() } }
    }

    private func respond() {
        guard engine != nil || remote != nil, let modelName = activeModelName else { return }
        var turns: [ChatTurn] = []
        if !systemPrompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            turns.append(ChatTurn(role: "system", content: systemPrompt))
        }
        for message in messages where message.role != .notice {
            let content = message.role == .assistant ? Self.stripReasoning(message.text) : message.text
            turns.append(ChatTurn(role: message.role.rawValue, content: content))
        }

        guard let events = engine?.generate(messages: turns, params: sampling)
            ?? remote?.generate(messages: turns, params: sampling) else { return }

        messages.append(ChatMessage(role: .assistant, text: ""))
        let index = messages.count - 1
        isGenerating = true
        peakFootprint = DeviceMetrics.physicalFootprint()

        generationTask = Task { [weak self] in
            do {
                for try await event in events {
                    guard let self else { return }
                    switch event {
                    case .text(let piece):
                        if index < self.messages.count { self.messages[index].text += piece }
                    case .finished(let stats):
                        if index < self.messages.count { self.messages[index].stats = stats }
                        self.notePeak(DeviceMetrics.physicalFootprint())
                        // The measurements are about this device.
                        guard !stats.onComputer else { continue }
                        self.measurements.append(Measurement(model: modelName, kind: .generation(
                            stats, peakFootprint: self.peakFootprint, snapshot: DeviceMetrics.snapshot())))
                    }
                }
            } catch {
                self?.lastError = RemoteEngine.message(for: error)
            }
            self?.isGenerating = false
        }
    }

    /// Ember's lesson: reasoning blocks must not go back into the history.
    static func stripReasoning(_ text: String) -> String {
        var result = text
        while let open = result.range(of: "<think>") {
            if let close = result.range(of: "</think>", range: open.upperBound..<result.endIndex) {
                result.removeSubrange(open.lowerBound..<close.upperBound)
            } else {
                result.removeSubrange(open.lowerBound..<result.endIndex)
            }
        }
        return result.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: Benchmark

    func runBenchmark() async {
        guard let engine, let model = loadedModel, !isGenerating, !isBenchmarking else { return }
        isBenchmarking = true
        defer { isBenchmarking = false }
        messages.removeAll() // the benchmark clears the KV cache
        peakFootprint = DeviceMetrics.physicalFootprint()
        do {
            let result = try await engine.benchmark()
            notePeak(DeviceMetrics.physicalFootprint())
            measurements.append(Measurement(model: model.name, kind: .benchmark(
                result, peakFootprint: peakFootprint, snapshot: DeviceMetrics.snapshot())))
        } catch {
            lastError = error.localizedDescription
        }
    }

    // MARK: Live metrics

    private func startSampling() {
        sampler = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.live = DeviceMetrics.snapshot()
                self.notePeak(self.live.footprintBytes)
            }
        }
    }

    private func notePeak(_ footprint: UInt64) {
        if footprint > peakFootprint { peakFootprint = footprint }
    }

    // MARK: Report

    /// A Markdown report of this device and every measurement, to paste back into the project.
    func reportMarkdown() -> String {
        var lines: [String] = []
        let d = device
        lines.append("# Cinder Phase 1 measurements")
        lines.append("")
        lines.append("- Device: \(d.modelIdentifier), \(d.systemVersion)")
        lines.append("- RAM: \(d.physicalMemoryBytes.byteString), \(d.processorCount) cores, GPU \(d.gpuName)")
        lines.append("- App budget at launch (footprint + os_proc_available_memory): \(d.launchBudgetBytes.byteString)")
        lines.append("- Metal recommendedMaxWorkingSetSize: \(d.gpuWorkingSetBytes.byteString)")
        lines.append("- Thermal now: \(live.thermalState)")
        lines.append("")
        lines.append("| Time | Model | Event | Details |")
        lines.append("| --- | --- | --- | --- |")
        let time = DateFormatter()
        time.dateFormat = "HH:mm:ss"
        for m in measurements {
            let t = time.string(from: m.date)
            switch m.kind {
            case .load(let r, let before, let after):
                let kv = r.options.quantizedKV ? "q8_0" : "f16"
                let gpu = r.options.useGPU ? "Metal" : "CPU"
                lines.append("| \(t) | \(m.model) | load | \(r.modelDescription), file \(r.fileBytes.byteString), ctx \(r.contextLength), KV \(kv), \(gpu), \(r.threads) threads, \(String(format: "%.1f", r.loadSeconds)) s; footprint \(before.footprintBytes.byteString) → \(after.footprintBytes.byteString), available after \(after.availableBytes.byteString)\(r.usesFallbackTemplate ? ", fallback template" : "") |")
            case .loadFailed(_, let o, let error, let before):
                lines.append("| \(t) | \(m.model) | load failed | ctx \(o.contextLength), KV \(o.quantizedKV ? "q8_0" : "f16"); available before \(before.availableBytes.byteString); \(error) |")
            case .generation(let s, let peak, let snap):
                lines.append("| \(t) | \(m.model) | chat | prompt \(s.promptTokensEvaluated)/\(s.promptTokens) tok at \(String(format: "%.1f", s.promptTokensPerSecond)) tok/s; gen \(s.generatedTokens) tok at \(String(format: "%.1f", s.generationTokensPerSecond)) tok/s (\(s.stopReason.rawValue)); peak \(peak.byteString), available \(snap.availableBytes.byteString), thermal \(snap.thermalState) |")
            case .benchmark(let b, let peak, let snap):
                lines.append("| \(t) | \(m.model) | bench | pp\(b.promptTokens) \(String(format: "%.1f", b.promptTokensPerSecond)) tok/s, tg\(b.generatedTokens) \(String(format: "%.1f", b.generationTokensPerSecond)) tok/s; peak \(peak.byteString), available \(snap.availableBytes.byteString), thermal \(snap.thermalState) |")
            }
        }
        return lines.joined(separator: "\n")
    }
}
