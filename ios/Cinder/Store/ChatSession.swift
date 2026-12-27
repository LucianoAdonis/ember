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

/// The model a conversation belongs to.
enum ChatOwner: Equatable {
    case device(URL, FileIdentity)
    case computer(URL, model: String)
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
    /// The model `messages` belongs to, also while no model is in use.
    private(set) var chatOwner: ChatOwner?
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

    private let transport: any RemoteTransport
    private var generationTask: Task<Void, Never>?
    /// Counts model switches. A switch waits for the last reply to end; if a newer one
    /// started meanwhile, the older gives up, so two engines are never set at once.
    private var switches = 0
    /// The computer model a switch is waiting to install.
    private var pendingRemote: RemoteModel?
    /// Switches under way. Nothing is sent meanwhile: the model to come may not be the one in use.
    private(set) var switchesWaiting = 0
    var isSwitching: Bool { switchesWaiting > 0 }
    /// The person pressed Stop, as opposed to a disconnect, Offline mode or a failure.
    private var stoppedByPerson = false
    private var sampler: Timer?

    init(transport: any RemoteTransport) {
        self.transport = transport
        startSampling()
    }

    // MARK: Model

    func load(_ model: ModelFile) async {
        guard loadingModel == nil else { return }
        loadingModel = model
        defer { loadingModel = nil }
        switches += 1
        switchesWaiting += 1
        defer { switchesWaiting -= 1 }
        pendingRemote = nil
        await endReply()
        dropModel() // free the previous model before loading the next one; its chat waits for the outcome

        let before = DeviceMetrics.snapshot()
        peakFootprint = before.footprintBytes
        let options = loadOptions
        let path = model.url.path
        let file = FileIdentity(of: model.url)
        let result: Result<LlamaEngine, Error> = await Task.detached(priority: .userInitiated) {
            Result { try LlamaEngine.load(path: path, options: options) }
        }.value
        let after = DeviceMetrics.snapshot()
        notePeak(after.footprintBytes)

        switch result {
        case .success(let engine):
            // Replaced meanwhile, there is no telling which file was loaded.
            let same = FileIdentity(of: model.url) == file
            takeChat(as: .device(model.url, same ? file : .unknown))
            self.engine = engine
            loadedModel = model
            measurements.append(Measurement(model: model.name, kind: .load(engine.report, before: before, after: after)))
            if engine.report.usesFallbackTemplate {
                // Before the chat, and once: a kept chat may already have it.
                messages.removeAll { $0.role == .notice }
                messages.insert(ChatMessage(role: .notice, text: "This model's chat template is not one llama.cpp knows, so chatml is used. Replies may be off."), at: 0)
            }
        case .failure(let error):
            lastError = error.localizedDescription
            measurements.append(Measurement(model: model.name, kind: .loadFailed(
                model: model.name, options: options, error: error.localizedDescription, before: before)))
        }
    }

    /// Chats with a model on the person's computer instead of one on this device.
    /// Coming back to the same model continues its chat.
    func use(_ model: RemoteModel) async {
        guard loadingModel == nil else { return }
        switches += 1
        let id = switches
        switchesWaiting += 1
        defer { switchesWaiting -= 1 }
        pendingRemote = model
        await endReply()
        guard id == switches else { return }
        // Read again after the wait: a new key may have been accepted meanwhile.
        let model = pendingRemote ?? model
        pendingRemote = nil
        guard AppSettings.computerEnabled else { return }
        dropModel()
        takeChat(as: .computer(model.baseURL, model: model.name))
        remote = RemoteEngine(model: model, transport: transport)
    }

    /// Lets go of the computer's model, or of a switch to one, and keeps the conversation.
    func disconnectComputer() async {
        guard loadingModel == nil else { return } // that switch already leaves the computer
        guard remote != nil || pendingRemote != nil else { return }
        switches += 1
        let id = switches
        switchesWaiting += 1
        defer { switchesWaiting -= 1 }
        pendingRemote = nil
        guard remote != nil else { return } // a model on this device stays
        await endReply()
        guard id == switches else { return }
        remote = nil
    }

    /// The key for `baseURL` changed: one was accepted there, or it was cleared (nil). The
    /// active model at that scheme, host and port uses it from the next request on, and so
    /// does the one about to be.
    func keyChanged(to key: RemoteKey?, at baseURL: URL) {
        let origin = RemoteAddress.origin(of: baseURL)
        if let pending = pendingRemote, RemoteAddress.origin(of: pending.baseURL) == origin { pendingRemote?.key = key }
        guard let remote, RemoteAddress.origin(of: remote.model.baseURL) == origin else { return }
        remote.use(key)
    }

    func unload() async {
        guard loadingModel == nil else { return }
        switches += 1
        let id = switches
        switchesWaiting += 1
        defer { switchesWaiting -= 1 }
        pendingRemote = nil
        await endReply()
        guard id == switches else { return }
        dropModel()
        messages.removeAll()
    }

    /// Stops the reply in progress and waits until its engine is free.
    private func endReply() async {
        while isGenerating {
            stopEngines()
            await generationTask?.value
        }
    }

    private func dropModel() {
        engine = nil
        remote = nil
        loadedModel = nil
    }

    /// Every model that is about to answer goes through here. A chat continues only with
    /// the model it belongs to; for any other it starts empty, so none receives a chat it
    /// wasn't part of.
    private func takeChat(as owner: ChatOwner) {
        if chatOwner != owner { messages.removeAll() }
        chatOwner = owner
    }

    private func stopEngines() {
        engine?.stop()
        remote?.stop()
    }

    // MARK: Chat

    /// False when nothing was sent, so the text field can keep the message.
    @discardableResult
    func send(_ text: String) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, activeModelName != nil, !isGenerating, !isSwitching, !isBlocked() else { return false }
        messages.append(ChatMessage(role: .user, text: trimmed))
        respond()
        return true
    }

    /// Replaces the last reply with a new one, or asks again for one that never came. The
    /// old one comes back unless the new one has an answer and is finished, or was stopped by
    /// the person.
    func regenerate() {
        guard activeModelName != nil, !isGenerating, !isSwitching, let last = messages.last, last.role != .notice,
              !isBlocked() else { return }
        if last.role == .assistant { messages.removeLast() }
        respond(replacing: last.role == .assistant ? last : nil)
    }

    /// Tells the person when settings keep the computer's model from being reached.
    private func isBlocked() -> Bool {
        guard remote != nil, let block = AppSettings.computerBlock else { return false }
        lastError = block.localizedDescription
        return true
    }

    /// Asks the engine to stop after the current token; the reply keeps its stats.
    func stopGenerating() {
        stoppedByPerson = true
        stopEngines()
    }

    func clearChat() {
        stopEngines()
        messages.removeAll()
        if let engine { Task { await engine.reset() } }
    }

    private func respond(replacing old: ChatMessage? = nil) {
        guard let modelName = activeModelName else { return }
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

        let reply = ChatMessage(role: .assistant, text: "")
        messages.append(reply)
        stoppedByPerson = false
        isGenerating = true
        peakFootprint = DeviceMetrics.physicalFootprint()

        generationTask = Task { [weak self] in
            var finished = false
            do {
                for try await event in events {
                    guard let self else { return }
                    switch event {
                    case .text(let piece):
                        // By id: the chat may have been cleared meanwhile.
                        if let index = self.index(of: reply) { self.messages[index].text += piece }
                    case .finished(let stats):
                        finished = stats.stopReason != .cancelled
                        if let index = self.index(of: reply) { self.messages[index].stats = stats }
                        self.notePeak(DeviceMetrics.physicalFootprint())
                        // The measurements are about this device.
                        guard !stats.onComputer else { continue }
                        self.measurements.append(Measurement(model: modelName, kind: .generation(
                            stats, peakFootprint: self.peakFootprint, snapshot: DeviceMetrics.snapshot())))
                    }
                }
            } catch {
                finished = false
                self?.lastError = RemoteEngine.message(for: error)
            }
            guard let self else { return }
            if let index = self.index(of: reply) {
                let text = self.messages[index].text
                let isBlank = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                // Reasoning alone doesn't replace an answer.
                let hasAnswer = !Self.stripReasoning(text).isEmpty
                if let old, !hasAnswer || !(finished || self.stoppedByPerson) {
                    self.messages[index] = old
                } else if isBlank {
                    self.messages.remove(at: index)
                }
                if finished, isBlank {
                    self.lastError = "The model sent an empty reply."
                } else if finished, old != nil, !hasAnswer {
                    self.lastError = "The model sent only its reasoning and no answer, so the last reply stays."
                }
            }
            self.isGenerating = false
        }
    }

    private func index(of message: ChatMessage) -> Int? {
        messages.lastIndex { $0.id == message.id }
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
        // Some chat templates open the block themselves, so the reply only closes it.
        if let close = result.range(of: "</think>", options: .backwards) {
            result.removeSubrange(result.startIndex..<close.upperBound)
        }
        return result.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: Benchmark

    func runBenchmark() async {
        guard let engine, let model = loadedModel, !isGenerating, !isSwitching, !isBenchmarking else { return }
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
