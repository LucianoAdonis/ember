import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import CinderCore

/// Stands in for the network: records each request and answers with what the test sends.
/// It opens no socket.
final class ScriptedTransport: RemoteTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var _requests: [URLRequest] = []
    private var _closed = 0
    private let bytes: AsyncThrowingStream<UInt8, Error>
    private let feed: AsyncThrowingStream<UInt8, Error>.Continuation
    private let status: Int
    private let body: Data?
    private let answers: Bool
    private let late: AsyncStream<Void>?
    private let lateSignal: AsyncStream<Void>.Continuation?

    /// `body` answers `data(for:)`; nil leaves it waiting. `answers: false` never sends a status for a stream.
    /// `late: true` answers `data(for:)` only after `answerNow()`, and ignores being cancelled.
    init(status: Int = 200, body: Data? = nil, answers: Bool = true, late: Bool = false) {
        self.status = status
        self.body = body
        self.answers = answers
        if late {
            let (stream, signal) = AsyncStream.makeStream(of: Void.self)
            (self.late, lateSignal) = (stream, signal)
        } else {
            (self.late, lateSignal) = (nil, nil)
        }
        (bytes, feed) = AsyncThrowingStream.makeStream(of: UInt8.self)
    }

    var requests: [URLRequest] { lock.withLock { _requests } }
    var closed: Int { lock.withLock { _closed } }

    func send(_ text: String) { for byte in Data(text.utf8) { feed.yield(byte) } }
    func sendText(_ text: String) { send("data: {\"choices\":[{\"delta\":{\"content\":\"\(text)\"}}]}\n\n") }
    func finish() { send("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n") }
    func end() { feed.finish() }
    func answerNow() { lateSignal?.yield() }

    func data(for request: URLRequest) async throws -> (status: Int, body: Data) {
        lock.withLock { _requests.append(request) }
        defer { lock.withLock { _closed += 1 } }
        if let late { await Task.detached { for await _ in late { break } }.value }
        if body == nil { try await Task.sleep(for: .seconds(10)) }
        return (status, body ?? Data())
    }

    func stream(_ request: URLRequest, read: (Int, AsyncThrowingStream<UInt8, Error>) async throws -> Void) async throws {
        lock.withLock { _requests.append(request) }
        defer { lock.withLock { _closed += 1 } }
        if !answers { try await Task.sleep(for: .seconds(10)) }
        try await read(status, bytes)
    }
}

/// Hands each request to the next scripted transport, for tests that send more than once.
final class TransportQueue: RemoteTransport, @unchecked Sendable {
    private let lock = NSLock()
    private var waiting: [ScriptedTransport]
    init(_ transports: ScriptedTransport...) { waiting = transports }
    func add(_ transport: ScriptedTransport) { lock.withLock { waiting.append(transport) } }

    private func next() throws -> ScriptedTransport {
        try lock.withLock {
            guard !waiting.isEmpty else { throw UnexpectedRequest() }
            return waiting.removeFirst()
        }
    }
    struct UnexpectedRequest: Error {}

    func data(for request: URLRequest) async throws -> (status: Int, body: Data) { try await next().data(for: request) }
    func stream(_ request: URLRequest, read: (Int, AsyncThrowingStream<UInt8, Error>) async throws -> Void) async throws {
        try await next().stream(request, read: read)
    }
}

struct TimedOut: Error {}

/// Fails instead of hanging when something that should happen doesn't.
@MainActor
func eventually(_ seconds: Double = 3, _ condition: @MainActor () -> Bool) async throws {
    let deadline = Date().addingTimeInterval(seconds)
    while !condition() {
        guard Date() < deadline else { throw TimedOut() }
        try await Task.sleep(for: .milliseconds(2))
    }
}

func modelList(_ names: String...) -> Data {
    try! JSONSerialization.data(withJSONObject: ["data": names.map { ["id": $0] }])
}
