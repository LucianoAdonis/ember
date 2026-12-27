import XCTest
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import CinderCore

/// Behaves like URLSession where it matters: a request on a closed session is fatal there,
/// and is written down here.
private final class FakeSession: @unchecked Sendable {
    private let lock = NSLock()
    private var _log: [String] = []
    private var closed = false

    var log: [String] { lock.withLock { _log } }
    func open() { lock.withLock { _log.append(closed ? "OPENED AFTER CLOSE" : "open") } }
    func cancel() { lock.withLock { _log.append(closed ? "cancel after close" : "cancel") } }
    func close() { lock.withLock { _log.append("close"); closed = true } }
}

/// Streams through `StreamLifetime`, the way HTTPTransport does.
private struct FakeSessionTransport: RemoteTransport {
    let session: FakeSession

    func data(for request: URLRequest) async throws -> (status: Int, body: Data) { (200, Data()) }
    func stream(_ request: URLRequest, read: (Int, AsyncThrowingStream<UInt8, Error>) async throws -> Void) async throws {
        try await StreamLifetime.run {
            session.open()
            let (bytes, feed) = AsyncThrowingStream.makeStream(of: UInt8.self)
            return (bytes, { session.cancel(); feed.finish(throwing: CancellationError()) })
        } read: { bytes in
            try await read(200, bytes)
        } close: {
            session.close()
        }
    }
}

final class StreamLifetimeTests: XCTestCase {
    private func cancelThisTask() { withUnsafeCurrentTask { $0?.cancel() } }

    /// Runs one stream in its own task, cancelling at the given moments.
    private func log(cancelBefore: Bool = false, duringOpen: Bool = false, duringRead: Bool = false) async -> [String] {
        let session = FakeSession()
        await Task {
            if cancelBefore { cancelThisTask() }
            try? await StreamLifetime.run {
                session.open()
                if duringOpen { cancelThisTask() }
                return ((), { session.cancel() })
            } read: { _ in
                if duringRead { cancelThisTask() }
                try Task.checkCancellation()
            } close: {
                session.close()
            }
        }.value
        return session.log
    }

    /// The crash: cancelled before the request exists, nothing may be opened on a closed session.
    func testCancelledBeforeOpeningOpensNothing() async {
        let log = await log(cancelBefore: true)
        XCTAssertEqual(log, ["close"])
    }

    func testCancelledWhileOpeningCancelsTheRequestThenCloses() async {
        let log = await log(duringOpen: true)
        XCTAssertEqual(log, ["open", "cancel", "close"])
    }

    func testCancelledWhileReadingCancelsTheRequestThenCloses() async {
        let log = await log(duringRead: true)
        XCTAssertEqual(log, ["open", "cancel", "close"])
    }

    func testNotCancelledJustCloses() async {
        let log = await log()
        XCTAssertEqual(log, ["open", "close"])
    }

    #if canImport(FoundationNetworking)
    /// The real HTTPTransport over a stand-in for `bytes(for:)` that sends nothing. If it ever
    /// closes the session on cancel again, the test process ends here ("Session invalidated").
    func testTheRealTransportNeverOpensOnAClosedSession() async throws {
        let request = URLRequest(url: try XCTUnwrap(URL(string: "http://192.168.1.20:1234/v1/chat/completions")))
        for cancelled in [true, false] {
            let read = await Task {
                if cancelled { cancelThisTask() }
                var status: Int?
                try? await HTTPTransport().stream(request) { code, bytes in
                    status = code
                    for try await _ in bytes {}
                }
                return status
            }.value
            XCTAssertEqual(read, cancelled ? nil : 200)
        }
    }
    #endif

    /// What the real transport sets up. That URLSession honours it is for a device to show.
    func testTheRealTransportRefusesRedirectsAndSkipsProxies() {
        let config = HTTPTransport.configuration()
        XCTAssertEqual(config.connectionProxyDictionary?.isEmpty, true)
        XCTAssertNil(config.urlCache?.cachedResponse(for: URLRequest(url: URL(string: "http://192.168.1.20")!)))
        let session = HTTPTransport.session(config)
        defer { session.invalidateAndCancel() }
        XCTAssertTrue(session.delegate is NoRedirects)
    }

    /// The same through the chat: Stop in the same breath as Send, before the request starts.
    @MainActor
    func testStopRightAfterSendNeverUsesAClosedSession() async throws {
        AppSettings.setOffline(false)
        AppSettings.setComputerEnabled(true)
        defer { UserDefaults.standard.removeObject(forKey: AppSettings.computerKey); UserDefaults.standard.removeObject(forKey: AppSettings.offlineKey) }
        let base = try RemoteAddress.baseURL(from: "192.168.1.20", server: .lmStudio)
        for _ in 0..<100 {
            let fake = FakeSession()
            let chat = ChatSession(transport: FakeSessionTransport(session: fake))
            await chat.use(RemoteModel(baseURL: base, key: nil, name: "m"))
            chat.send("hi")
            chat.stopGenerating()
            try await eventually { !chat.isGenerating }
            XCTAssertFalse(fake.log.contains("OPENED AFTER CLOSE"), "\(fake.log)")
            XCTAssertEqual(chat.messages.map(\.text), ["hi"])
            XCTAssertNil(chat.lastError)
        }
    }
}
