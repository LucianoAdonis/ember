import Foundation
import XCTest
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
    /// `late: true` answers `data(for:)`, or ends a stream, only after `answerNow()`, and ignores being cancelled.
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
        let result: Result<Void, Error>
        do { result = .success(try await read(status, bytes)) } catch { result = .failure(error) }
        if let late { await Task.detached { for await _ in late { break } }.value }
        try result.get()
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

/// A made-up model file that really is on disk, so that another can take its place.
struct TemporaryModel {
    let file: ModelFile
    init(_ name: String = "made-up") throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cinder-\(UUID())")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        file = ModelFile(url: folder.appendingPathComponent("\(name).gguf"))
        try Data("first".utf8).write(to: file.url)
    }
    /// Puts another file of the same size in its place, by default with a later date.
    func replace(sameDate: Bool = false) throws {
        let files = FileManager.default
        let date = try XCTUnwrap(files.attributesOfItem(atPath: file.url.path)[.modificationDate] as? Date)
        // Made while the old one is still there, so the two never share a file number.
        let other = file.url.appendingPathExtension("new")
        try Data("other".utf8).write(to: other)
        try files.setAttributes([.modificationDate: sameDate ? date : date.addingTimeInterval(1)], ofItemAtPath: other.path)
        try files.removeItem(at: file.url)
        try files.moveItem(at: other, to: file.url)
    }
    /// Writes over the same file, keeping number and date but not the size.
    func grow() throws {
        let date = try XCTUnwrap(FileManager.default.attributesOfItem(atPath: file.url.path)[.modificationDate] as? Date)
        let handle = try FileHandle(forWritingTo: file.url)
        try handle.seekToEnd()
        try handle.write(contentsOf: Data("more".utf8))
        try handle.close()
        try FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: file.url.path)
    }
    /// Changes the date alone.
    func touch() throws {
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1)], ofItemAtPath: file.url.path)
    }
    func remove() { try? FileManager.default.removeItem(at: file.url.deletingLastPathComponent()) }
}
