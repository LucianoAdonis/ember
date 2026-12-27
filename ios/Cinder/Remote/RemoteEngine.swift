import Foundation

/// One model on a server in the local network.
struct RemoteModel: Equatable, Sendable {
    var baseURL: URL
    var apiKey: String
    var name: String
    var host: String { baseURL.host() ?? "" }
}

/// Talks to the model server on the person's computer. Nothing is cached on disk,
/// system proxies are skipped and redirects are refused, so a chat goes to the
/// address the person typed and nowhere else.
@MainActor
final class RemoteEngine {
    let model: RemoteModel
    private var task: Task<Void, Never>?

    init(model: RemoteModel) {
        self.model = model
    }

    // MARK: Requests

    nonisolated private static func session(wait: Bool) -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        if wait {
            // Listing models is the first request, the one that brings up iOS's local
            // network question; waiting lets it go through once the person allows it.
            config.waitsForConnectivity = true
            config.timeoutIntervalForRequest = 10
            config.timeoutIntervalForResource = 30
        } else {
            // The server may load the model and read a long chat before its first byte.
            config.timeoutIntervalForRequest = 300
        }
        return URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
    }

    nonisolated private static func request(_ path: String, baseURL: URL, apiKey: String) throws -> URLRequest {
        guard AppSettings.computerEnabled else { throw RemoteError.turnedOff }
        guard !AppSettings.offline else { throw RemoteError.offline }
        var request = URLRequest(url: baseURL.appendingPathComponent(path))
        if !apiKey.isEmpty { request.setValue("Bearer \(apiKey)", forHTTPHeaderField: "Authorization") }
        return request
    }

    /// The models the server offers. Doubles as the connection test.
    nonisolated static func models(baseURL: URL, apiKey: String) async throws -> [String] {
        let request = try request("models", baseURL: baseURL, apiKey: apiKey)
        let session = session(wait: true)
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw RemoteProtocol.failure(status: status, body: data) }
        return try RemoteProtocol.modelIDs(from: data)
    }

    // MARK: Generation

    /// Streams a reply, with the same events the engine on the device sends.
    func generate(messages: [ChatTurn], params: SamplingParams) -> AsyncThrowingStream<GenerationEvent, Error> {
        let model = model
        let (stream, continuation) = AsyncThrowingStream.makeStream(of: GenerationEvent.self)
        let task = Task.detached {
            do {
                try await Self.run(model: model, messages: messages, params: params) { continuation.yield($0) }
                continuation.finish()
            } catch {
                continuation.finish(throwing: error)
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

    nonisolated private static func run(
        model: RemoteModel, messages: [ChatTurn], params: SamplingParams,
        emit: @Sendable (GenerationEvent) -> Void
    ) async throws {
        var request = try request("chat/completions", baseURL: model.baseURL, apiKey: model.apiKey)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try RemoteProtocol.chatBody(
            model: model.name,
            turns: messages.map { RemoteTurn(role: $0.role, content: $0.content) },
            options: .init(temperature: Double(params.temperature), minP: Double(params.minP),
                           repeatPenalty: Double(params.repeatPenalty), maxTokens: params.maxTokens))

        let session = session(wait: false)
        defer { session.invalidateAndCancel() }
        let started = Date()
        var firstToken: Date?
        var reply = ReplyStream()
        do {
            let (bytes, response) = try await session.bytes(for: request)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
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
            if !line.isEmpty, case .text(let text) = try reply.read(line) { emit(.text(text)) }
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

private final class NoRedirects: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
