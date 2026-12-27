import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// One model on a server in the local network.
struct RemoteModel: Equatable, Sendable {
    var baseURL: URL
    var key: RemoteKey?
    var name: String
    var host: String { baseURL.host() ?? "" }
}

/// Talks to the model server on the person's computer.
@MainActor
final class RemoteEngine {
    private(set) var model: RemoteModel
    private let transport: any RemoteTransport
    private var task: Task<Void, Never>?

    init(model: RemoteModel, transport: any RemoteTransport) {
        self.model = model
        self.transport = transport
    }

    /// Replies from the next one on are asked for with `key`.
    func use(_ key: RemoteKey?) {
        model.key = key
    }

    // MARK: Requests

    nonisolated private static func request(_ path: String, baseURL: URL, key: RemoteKey?) throws -> URLRequest {
        var request = URLRequest(url: baseURL.appendingPathComponent(path))
        if let key {
            guard key.belongs(to: baseURL) else { throw RemoteError.keyForAnotherServer }
            request.setValue("Bearer \(key.value)", forHTTPHeaderField: "Authorization")
        }
        return request
    }

    /// The models the server offers. Doubles as the connection test.
    nonisolated static func models(baseURL: URL, key: RemoteKey?, transport: any RemoteTransport,
                                   since blocks: Int = AppSettings.computerBlocks) async throws -> [String] {
        let request = try request("models", baseURL: baseURL, key: key)
        return try await RemoteGate.run(since: blocks) {
            let (status, body) = try await transport.data(for: request)
            guard status == 200 else { throw RemoteProtocol.failure(status: status, body: body) }
            return try RemoteProtocol.modelIDs(from: body)
        }
    }

    // MARK: Generation

    /// Streams a reply, with the same events the engine on the device sends.
    func generate(messages: [ChatTurn], params: SamplingParams) -> AsyncThrowingStream<GenerationEvent, Error> {
        let model = model
        let transport = transport
        let blocks = AppSettings.computerBlocks
        let (stream, continuation) = AsyncThrowingStream.makeStream(of: GenerationEvent.self)
        let task = Task.detached {
            do {
                try await RemoteGate.run(since: blocks) {
                    try await Self.run(model: model, messages: messages, params: params, transport: transport) { continuation.yield($0) }
                }
                continuation.finish()
            } catch {
                // Stopped by the person or by Offline mode: what arrived stays, marked as stopped.
                let stopped = Task.isCancelled || error as? RemoteError == .interrupted
                continuation.finish(throwing: stopped ? nil : error)
            }
        }
        self.task = task
        continuation.onTermination = { _ in task.cancel() }
        return stream
    }

    /// Ends the reply early; closing the connection makes the server stop too.
    func stop() {
        task?.cancel()
    }

    nonisolated private static func run<Transport: RemoteTransport>(
        model: RemoteModel, messages: [ChatTurn], params: SamplingParams, transport: Transport,
        emit: @Sendable (GenerationEvent) -> Void
    ) async throws {
        var request = try request("chat/completions", baseURL: model.baseURL, key: model.key)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try RemoteProtocol.chatBody(
            model: model.name,
            turns: messages.map { RemoteTurn(role: $0.role, content: $0.content) },
            options: .init(temperature: Double(params.temperature), minP: Double(params.minP),
                           repeatPenalty: Double(params.repeatPenalty), maxTokens: params.maxTokens))

        let started = Date()
        var firstToken: Date?
        var reply = ReplyStream()
        do {
            try await transport.stream(request) { status, bytes in
                guard status == 200 else {
                    var body = Data()
                    for try await byte in bytes {
                        body.append(byte)
                        if body.count >= 16_384 { break }
                    }
                    throw RemoteProtocol.failure(status: status, body: body)
                }
                // Split on "\n" by hand: `bytes.lines` also splits on U+2028, which JSON may hold.
                var line = Data()
                reading: for try await byte in bytes {
                    guard byte == UInt8(ascii: "\n") else { line.append(byte); continue }
                    if Task.isCancelled { break }
                    let event = try reply.read(line)
                    line.removeAll(keepingCapacity: true)
                    switch event {
                    case .none: break
                    case .text(let text):
                        firstToken = firstToken ?? Date()
                        emit(.text(text))
                    case .reasoning: firstToken = firstToken ?? Date()
                    case .done: break reading
                    }
                }
                if !Task.isCancelled, !line.isEmpty, case .text(let text) = try reply.read(line) { emit(.text(text)) }
            }
        } catch {
            // Stop is not a failure: keep what arrived.
            guard Task.isCancelled else { throw error }
        }

        if !Task.isCancelled {
            guard reply.ended else { throw RemoteError.droppedReply }
            if !reply.hasText, reply.pieces > 0, reply.finishReason == "length" { throw RemoteError.onlyReasoning }
        }
        let ended = Date()
        let first = firstToken ?? ended
        emit(.finished(GenerationStats(
            promptTokens: reply.promptTokens ?? 0,
            promptTokensEvaluated: reply.promptTokens ?? 0,
            promptSeconds: first.timeIntervalSince(started),
            generatedTokens: reply.completionTokens ?? reply.pieces,
            generationSeconds: ended.timeIntervalSince(first),
            droppedTurns: 0,
            stopReason: Task.isCancelled ? .cancelled : reply.finishReason == "length" ? .maxTokens : .endOfTurn,
            onComputer: true)))
    }

    /// Plain words for the network errors a local server gives.
    nonisolated static func message(for error: Error) -> String {
        guard let error = error as? URLError else { return error.localizedDescription }
        switch error.code {
        case .cannotConnectToHost:
            return "Nothing answered at that address. Check that the model server is running on your computer, that it accepts connections from the network, and that the port is right."
        case .cannotFindHost, .dnsLookupFailed:
            return "Could not find that computer. Check its name, or use its IP address."
        case .notConnectedToInternet, .timedOut:
            return "Could not reach your computer. Check that both devices are on the same Wi-Fi, that the computer is awake, and that Cinder is allowed in Settings > Privacy & Security > Local Network."
        case .networkConnectionLost:
            return "The connection to your computer was lost. Keep Cinder open while a reply arrives, then regenerate."
        default:
            return error.localizedDescription
        }
    }
}
