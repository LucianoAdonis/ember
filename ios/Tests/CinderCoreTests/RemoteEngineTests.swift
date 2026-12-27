import XCTest
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import CinderCore

@MainActor
final class RemoteEngineTests: XCTestCase {
    private let first = try! RemoteAddress.baseURL(from: "192.168.1.20", server: .lmStudio)
    private let second = try! RemoteAddress.baseURL(from: "192.168.1.21", server: .lmStudio)
    private let turns = [ChatTurn(role: "user", content: "hi")]

    override func setUp() async throws {
        set(AppSettings.computerKey, true)
        set(AppSettings.offlineKey, false)
    }

    override func tearDown() async throws {
        UserDefaults.standard.removeObject(forKey: AppSettings.computerKey)
        UserDefaults.standard.removeObject(forKey: AppSettings.offlineKey)
    }

    private func set(_ key: String, _ value: Bool) { UserDefaults.standard.set(value, forKey: key) }

    private func engine(_ transport: ScriptedTransport, url: URL? = nil, key: RemoteKey? = nil) -> RemoteEngine {
        RemoteEngine(model: RemoteModel(baseURL: url ?? first, key: key, name: "m"), transport: transport)
    }

    /// Fails instead of hanging when something that should end doesn't.
    private func within<T: Sendable>(_ seconds: Double = 5, _ work: @escaping @Sendable () async throws -> T) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            defer { group.cancelAll() }
            group.addTask(operation: work)
            group.addTask { try await Task.sleep(for: .seconds(seconds)); throw TimedOut() }
            return try await group.next()!
        }
    }
    private struct Reply: Sendable { var text = ""; var stats: GenerationStats?; var error: String?; var refusal: RemoteError? }

    /// Reads a reply to its end; `onText` runs after each piece.
    private func collect(_ events: AsyncThrowingStream<GenerationEvent, Error>,
                         onText: @escaping @Sendable (String) async -> Void = { _ in }) async throws -> Reply {
        try await within {
            var reply = Reply()
            do {
                for try await event in events {
                    switch event {
                    case .text(let text): reply.text += text; await onText(reply.text)
                    case .finished(let stats): reply.stats = stats
                    }
                }
            } catch {
                reply.error = "\(error)"
                reply.refusal = error as? RemoteError
            }
            return reply
        }
    }

    private func waitForRequest(_ transport: ScriptedTransport) async throws {
        try await within { while transport.requests.isEmpty { try await Task.sleep(for: .milliseconds(5)) } }
    }

    // MARK: Key and address

    func testKeyGoesToItsOwnAddressAndNotToTheNextOne() async throws {
        var field = KeyField()
        field.text = "made-up-key"
        let one = ScriptedTransport(body: Data(#"{"data":[{"id":"m"}]}"#.utf8))
        _ = try await RemoteEngine.models(baseURL: first, key: field.key(for: first), transport: one)
        XCTAssertEqual(one.requests.first?.value(forHTTPHeaderField: "Authorization"), "Bearer made-up-key")

        // The person edits the address and connects again.
        field.addressChanged(to: second, saved: nil)
        let two = ScriptedTransport(body: Data(#"{"data":[{"id":"m"}]}"#.utf8))
        _ = try await RemoteEngine.models(baseURL: second, key: field.key(for: second), transport: two)
        XCTAssertEqual(two.requests.first?.url?.host(), "192.168.1.21")
        XCTAssertNil(two.requests.first?.value(forHTTPHeaderField: "Authorization"))
    }

    func testMismatchedKeySendsNothing() async throws {
        let key = RemoteKey("made-up-key", for: first)
        let transport = ScriptedTransport(body: Data())
        do {
            _ = try await RemoteEngine.models(baseURL: second, key: key, transport: transport)
            XCTFail("accepted a key of another address")
        } catch { XCTAssertEqual(error as? RemoteError, .keyForAnotherServer) }

        let reply = try await collect(engine(transport, url: second, key: key).generate(messages: turns, params: .init()))
        XCTAssertEqual(reply.refusal, .keyForAnotherServer)
        XCTAssertTrue(transport.requests.isEmpty)
    }

    // MARK: Offline mode

    func testOfflineModeEndsAReplyThatWentQuiet() async throws {
        let transport = ScriptedTransport()
        transport.sendText("Hello")
        let reply = try await collect(engine(transport).generate(messages: turns, params: .init())) { _ in
            // No byte follows, so only the setting can end it.
            UserDefaults.standard.set(true, forKey: AppSettings.offlineKey)
        }
        XCTAssertEqual(reply.text, "Hello")
        XCTAssertEqual(reply.stats?.stopReason, .cancelled)
        XCTAssertNil(reply.error)
        XCTAssertEqual(transport.closed, 1)
        // What arrives later goes nowhere and nothing is sent again.
        transport.sendText(" again")
        XCTAssertEqual(transport.requests.count, 1)
    }

    func testOfflineModeEndsARequestBeforeItsFirstByte() async throws {
        let transport = ScriptedTransport(answers: false)
        let events = engine(transport).generate(messages: turns, params: .init())
        try await waitForRequest(transport)
        set(AppSettings.offlineKey, true)
        let reply = try await collect(events)
        XCTAssertEqual(reply.text, "")
        XCTAssertEqual(reply.stats?.stopReason, .cancelled)
        XCTAssertNil(reply.error)
        XCTAssertEqual(transport.closed, 1)
    }

    func testTurningTheComputerOffEndsAReply() async throws {
        let transport = ScriptedTransport()
        transport.sendText("Hello")
        let reply = try await collect(engine(transport).generate(messages: turns, params: .init())) { _ in
            UserDefaults.standard.set(false, forKey: AppSettings.computerKey)
        }
        XCTAssertEqual(reply.stats?.stopReason, .cancelled)
        XCTAssertEqual(transport.closed, 1)
    }

    func testOfflineModeEndsAModelListing() async throws {
        let transport = ScriptedTransport(body: nil)
        let url = first
        let listing = Task { try await RemoteEngine.models(baseURL: url, key: nil, transport: transport) }
        try await waitForRequest(transport)
        set(AppSettings.offlineKey, true)
        do {
            _ = try await within { try await listing.value }
            XCTFail("kept waiting")
        } catch { XCTAssertEqual(error as? RemoteError, .interrupted) }
        XCTAssertEqual(transport.closed, 1)
    }

    func testNothingIsSentWhileBlocked() async throws {
        for (key, value, expected) in [(AppSettings.offlineKey, true, RemoteError.offline), (AppSettings.computerKey, false, .turnedOff)] {
            set(AppSettings.offlineKey, false)
            set(AppSettings.computerKey, true)
            set(key, value)
            let transport = ScriptedTransport(body: Data())
            let reply = try await collect(engine(transport).generate(messages: turns, params: .init()))
            XCTAssertEqual(reply.refusal, expected)
            do {
                _ = try await RemoteEngine.models(baseURL: first, key: nil, transport: transport)
                XCTFail("listed models while blocked")
            } catch { XCTAssertEqual(error as? RemoteError, expected) }
            XCTAssertTrue(transport.requests.isEmpty)
        }
    }

    /// Off again before anything could look at the setting: the notification alone must end it.
    func testAQuickToggleStillEndsAReply() async throws {
        for round in 0..<40 {
            let transport = ScriptedTransport()
            transport.sendText("Hello")
            let reply = try await collect(engine(transport).generate(messages: turns, params: .init())) { _ in
                if round % 2 == 0 {
                    AppSettings.setOffline(true)
                    AppSettings.setOffline(false)
                } else {
                    AppSettings.setComputerEnabled(false)
                    AppSettings.setComputerEnabled(true)
                }
            }
            XCTAssertEqual(reply.text, "Hello")
            XCTAssertEqual(reply.stats?.stopReason, .cancelled)
            XCTAssertNil(reply.error)
            XCTAssertEqual(transport.closed, 1)
        }
    }

    /// Blocked and allowed again after the person asked, but before the request began.
    func testABlockAlreadyLiftedStillCounts() async throws {
        let asked = AppSettings.computerBlocks
        AppSettings.setOffline(true)
        AppSettings.setOffline(false)
        let transport = ScriptedTransport(body: modelList("m"))
        do {
            _ = try await RemoteEngine.models(baseURL: first, key: nil, transport: transport, since: asked)
            XCTFail("went out")
        } catch { XCTAssertEqual(error as? RemoteError, .interrupted) }
        XCTAssertTrue(transport.requests.isEmpty)
        _ = try await RemoteEngine.models(baseURL: first, key: nil, transport: transport)
        XCTAssertEqual(transport.requests.count, 1)
    }

    func testOfflineModeActsAtOnce() async throws {
        let transport = ScriptedTransport(answers: false)
        let events = engine(transport).generate(messages: turns, params: .init())
        try await waitForRequest(transport)
        let start = Date()
        AppSettings.setOffline(true)
        _ = try await collect(events)
        XCTAssertLessThan(Date().timeIntervalSince(start), 0.5)
    }

    /// The setting may flip exactly as the reply ends: whichever wins, the text stays and no error shows.
    func testOfflineModeAsAReplyEnds() async throws {
        for _ in 0..<50 {
            AppSettings.setOffline(false)
            let transport = ScriptedTransport()
            transport.sendText("Hello")
            let reply = try await collect(engine(transport).generate(messages: turns, params: .init())) { _ in
                transport.finish()
                AppSettings.setOffline(true)
            }
            XCTAssertEqual(reply.text, "Hello")
            XCTAssertNotNil(reply.stats)
            XCTAssertNil(reply.error)
        }
    }

    // MARK: Refusals

    func testRedirectsAreReportedAndNotFollowed() async throws {
        let key = RemoteKey("made-up-key", for: first)
        for status in [301, 302, 303, 307, 308] {
            let transport = ScriptedTransport(status: status, body: Data())
            do {
                _ = try await RemoteEngine.models(baseURL: first, key: key, transport: transport)
                XCTFail("\(status) taken for an answer")
            } catch { XCTAssertEqual(error as? RemoteError, .redirected) }
            XCTAssertEqual(transport.requests.count, 1)

            transport.end()
            let reply = try await collect(engine(transport, key: key).generate(messages: turns, params: .init()))
            XCTAssertEqual(reply.refusal, .redirected)
            XCTAssertEqual(transport.requests.count, 2)
            XCTAssertEqual(Set(transport.requests.map { $0.url?.host() }), ["192.168.1.20"])
        }
    }

    /// The delegate the app gives URLSession, called directly: the task is never started.
    func testRedirectDelegateGivesNoNewRequest() throws {
        let target = URL(string: "https://example.com/")!
        let task = URLSession.shared.dataTask(with: first)
        let answer = try XCTUnwrap(HTTPURLResponse(url: first, statusCode: 307, httpVersion: nil, headerFields: ["Location": "https://example.com/"]))
        let followed = Followed()
        NoRedirects().urlSession(.shared, task: task, willPerformHTTPRedirection: answer, newRequest: URLRequest(url: target)) {
            followed.answers.append($0)
        }
        XCTAssertEqual(followed.answers, [nil])
        task.cancel()
    }
    private final class Followed: @unchecked Sendable { var answers: [URLRequest?] = [] }

    func testRefusedKeyAndMissingModel() async throws {
        for (status, body, expected) in [(401, "", RemoteError.keyRefused), (403, "", .keyRefused),
                                         (404, #"{"error":"model not found"}"#, .http(404, "model not found"))] {
            let transport = ScriptedTransport(status: status)
            transport.send(body)
            transport.end()
            let reply = try await collect(engine(transport).generate(messages: turns, params: .init()))
            XCTAssertEqual(reply.refusal, expected)
        }
    }

    func testChatCarriesTheKey() async throws {
        let transport = ScriptedTransport()
        transport.finish()
        _ = try await collect(engine(transport, key: RemoteKey("made-up-key", for: first)).generate(messages: turns, params: .init()))
        XCTAssertEqual(transport.requests.first?.value(forHTTPHeaderField: "Authorization"), "Bearer made-up-key")
    }

    // MARK: Stop, and replies that must not be cut

    func testStopEndsAReplyThatWentQuiet() async throws {
        let transport = ScriptedTransport()
        transport.sendText("Hello")
        let engine = engine(transport)
        let reply = try await collect(engine.generate(messages: turns, params: .init())) { _ in await engine.stop() }
        XCTAssertEqual(reply.text, "Hello")
        XCTAssertEqual(reply.stats?.stopReason, .cancelled)
        XCTAssertNil(reply.error)
        XCTAssertEqual(transport.closed, 1)
    }

    func testOtherSettingsDoNotCutAReply() async throws {
        let transport = ScriptedTransport()
        transport.sendText("Hello")
        let reply = try await collect(engine(transport).generate(messages: turns, params: .init())) { text in
            guard text == "Hello" else { return }
            UserDefaults.standard.set("x", forKey: "cinderTestsUnrelated")
            UserDefaults.standard.removeObject(forKey: "cinderTestsUnrelated")
            transport.sendText(" there")
            transport.send("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
        }
        XCTAssertEqual(reply.text, "Hello there")
        XCTAssertEqual(reply.stats?.stopReason, .endOfTurn)
        XCTAssertNil(reply.error)
    }

    func testDroppedReplyIsAnError() async throws {
        let transport = ScriptedTransport()
        transport.sendText("Hel")
        transport.end()
        let reply = try await collect(engine(transport).generate(messages: turns, params: .init()))
        XCTAssertEqual(reply.text, "Hel")
        XCTAssertEqual(reply.refusal, .droppedReply)
    }

    func testRepliesWorkAgainAfterOfflineMode() async throws {
        set(AppSettings.offlineKey, true)
        set(AppSettings.offlineKey, false)
        let transport = ScriptedTransport()
        transport.sendText("Back")
        transport.send("data: [DONE]\n\n")
        let reply = try await collect(engine(transport).generate(messages: turns, params: .init()))
        XCTAssertEqual(reply.text, "Back")
        XCTAssertEqual(reply.stats?.stopReason, .endOfTurn)
    }
}
