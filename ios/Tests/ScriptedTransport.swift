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

    /// `body` answers `data(for:)`; nil leaves it waiting. `answers: false` never sends a status for a stream.
    init(status: Int = 200, body: Data? = nil, answers: Bool = true) {
        self.status = status
        self.body = body
        self.answers = answers
        (bytes, feed) = AsyncThrowingStream.makeStream(of: UInt8.self)
    }

    var requests: [URLRequest] { lock.withLock { _requests } }
    var closed: Int { lock.withLock { _closed } }

    func send(_ text: String) { for byte in Data(text.utf8) { feed.yield(byte) } }
    func sendText(_ text: String) { send("data: {\"choices\":[{\"delta\":{\"content\":\"\(text)\"}}]}\n\n") }
    func end() { feed.finish() }

    func data(for request: URLRequest) async throws -> (status: Int, body: Data) {
        lock.withLock { _requests.append(request) }
        defer { lock.withLock { _closed += 1 } }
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
