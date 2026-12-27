import XCTest
@testable import CinderCore

@MainActor
final class ChatSessionTests: XCTestCase {
    private let base = try! RemoteAddress.baseURL(from: "192.168.1.20", server: .lmStudio)
    private let local = ModelFile(url: URL(fileURLWithPath: "/made-up/local.gguf"))

    override func setUp() async throws { clean(); AppSettings.setComputerEnabled(true) }
    override func tearDown() async throws { clean() }
    private func clean() {
        for key in [AppSettings.offlineKey, AppSettings.computerKey] { UserDefaults.standard.removeObject(forKey: key) }
    }

    private func model(_ name: String = "m", key: String = "") -> RemoteModel {
        RemoteModel(baseURL: base, key: RemoteKey(key, for: base), name: name)
    }

    private func session(_ transports: ScriptedTransport..., using model: RemoteModel? = nil) async -> ChatSession {
        let queue = TransportQueue()
        transports.forEach(queue.add)
        let session = ChatSession(transport: queue)
        await session.use(model ?? self.model())
        return session
    }

    private func replying(_ text: String, finished: Bool = true, status: Int = 200) -> ScriptedTransport {
        let transport = ScriptedTransport(status: status)
        if !text.isEmpty { transport.sendText(text) }
        if finished { transport.finish(); transport.end() }
        return transport
    }

    private func texts(_ session: ChatSession) -> [String] { session.messages.map(\.text) }

    // MARK: Disconnecting keeps the conversation

    func testDisconnectingMidReplyKeepsTheConversation() async throws {
        let quiet = replying("Hel", finished: false)
        let session = await session(replying("One"), quiet)
        session.send("first")
        try await eventually { !session.isGenerating }
        session.send("second")
        try await eventually { session.messages.last?.text == "Hel" }

        AppSettings.setComputerEnabled(false) // what the toggle does
        await session.disconnectComputer()
        XCTAssertNil(session.remote)
        XCTAssertNil(session.activeModelName)
        XCTAssertFalse(session.isGenerating)
        XCTAssertEqual(texts(session), ["first", "One", "second", "Hel"])
        XCTAssertNil(session.lastError)
        XCTAssertEqual(quiet.closed, 1)
        XCTAssertFalse(session.send("third"))
    }

    func testTheSameModelContinuesTheChatAndAnotherDoesNot() async throws {
        let again = replying("Two")
        let session = await session(replying("One"), again)
        session.send("first")
        try await eventually { !session.isGenerating }
        await session.disconnectComputer()

        await session.use(model(key: "new-key"))
        XCTAssertEqual(texts(session), ["first", "One"])
        session.send("second")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "One", "second", "Two"])
        XCTAssertEqual(again.requests.first?.value(forHTTPHeaderField: "Authorization"), "Bearer new-key")

        await session.disconnectComputer()
        await session.use(model("another"))
        XCTAssertEqual(texts(session), []) // never handed to a model it wasn't with
    }

    // MARK: Regenerate

    func testRegenerateWhileBlockedKeepsTheReply() async throws {
        let session = await session(replying("One"))
        session.send("first")
        try await eventually { !session.isGenerating }
        AppSettings.setOffline(true)
        session.regenerate()
        XCTAssertFalse(session.isGenerating)
        XCTAssertEqual(texts(session), ["first", "One"])
        XCTAssertEqual(session.lastError, RemoteError.offline.localizedDescription)
        XCTAssertFalse(session.send("second"))
        XCTAssertEqual(texts(session), ["first", "One"])
    }

    func testFailedRegenerateBringsTheReplyBack() async throws {
        let dropped = replying("Tw", finished: false)
        dropped.end()
        for (failure, error) in [(replying("", status: 401), RemoteError.keyRefused), (replying("", status: 307), .redirected),
                                 (replying("", status: 500), .http(500, "")), (dropped, .droppedReply)] {
            let session = await session(replying("One"), failure)
            session.send("first")
            try await eventually { !session.isGenerating }
            let old = session.messages.last
            session.regenerate()
            try await eventually { !session.isGenerating }
            XCTAssertEqual(session.messages.last, old)
            XCTAssertEqual(texts(session), ["first", "One"])
            XCTAssertEqual(session.lastError, error.localizedDescription)
        }
    }

    func testInterruptedRegenerateBringsTheReplyBack() async throws {
        for disconnect in [false, true] {
            AppSettings.setOffline(false)
            let session = await session(replying("One"), replying("Tw", finished: false))
            session.send("first")
            try await eventually { !session.isGenerating }
            session.regenerate()
            try await eventually { session.messages.last?.text == "Tw" }
            if disconnect { await session.disconnectComputer() } else { AppSettings.setOffline(true) }
            try await eventually { !session.isGenerating }
            XCTAssertEqual(texts(session), ["first", "One"])
        }
    }

    func testStoppedRegenerateKeepsTheNewTextOrElseTheOld() async throws {
        for (new, expected) in [("Tw", "Tw"), ("", "One")] {
            let second = replying(new, finished: false)
            let session = await session(replying("One"), second)
            session.send("first")
            try await eventually { !session.isGenerating }
            session.regenerate()
            try await eventually { !second.requests.isEmpty && session.messages.last?.text == new }
            session.stopGenerating()
            try await eventually { !session.isGenerating }
            XCTAssertEqual(texts(session), ["first", expected])
        }
    }

    func testFinishedRegenerateReplacesTheReply() async throws {
        let session = await session(replying("One"), replying("Two"))
        session.send("first")
        try await eventually { !session.isGenerating }
        session.regenerate()
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "Two"])
    }

    // MARK: Races

    func testClearingDuringARegenerateStaysClear() async throws {
        let session = await session(replying("One"), replying("Tw", finished: false))
        session.send("first")
        try await eventually { !session.isGenerating }
        session.regenerate()
        try await eventually { session.messages.last?.text == "Tw" }
        session.clearChat()
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), [])
    }

    /// Use, then Load, while the last reply is still stopping: the last choice wins, alone.
    func testSwitchingQuicklyLeavesOneModel() async throws {
        for _ in 0..<5 {
            let session = await session()
            await session.load(local)
            XCTAssertTrue(session.send("hi"))
            try await eventually { session.messages.last?.text == "local" }
            let use = Task { await session.use(model()) }
            try await Task.sleep(for: .milliseconds(5))
            let load = Task { await session.load(local) }
            await use.value
            await load.value
            XCTAssertNotNil(session.engine)
            XCTAssertNil(session.remote)
            XCTAssertEqual(session.activeModelName, "local")
        }
    }

    func testUseDuringALoadIsRefused() async throws {
        let session = await session()
        let load = Task { await session.load(local) }
        try await eventually { session.loadingModel != nil }
        await session.use(model())
        await load.value
        XCTAssertNil(session.remote)
        XCTAssertNotNil(session.engine)
    }

    func testTurningOffDuringASwitchLeavesTheComputerUnused() async throws {
        let session = await session()
        await session.load(local)
        session.send("hi")
        try await eventually { session.messages.last?.text == "local" }
        let use = Task { await session.use(model()) }
        try await Task.sleep(for: .milliseconds(5))
        AppSettings.setComputerEnabled(false)
        await session.disconnectComputer()
        await use.value
        XCTAssertNil(session.remote)
        XCTAssertNotNil(session.engine)
        XCTAssertEqual(session.messages.first?.text, "hi")
    }

    func testSendRightAfterStopWaitsForTheOldReply() async throws {
        let session = await session(replying("On", finished: false), replying("Two"))
        session.send("first")
        try await eventually { session.messages.last?.text == "On" }
        session.stopGenerating()
        XCTAssertFalse(session.send("second"))
        try await eventually { !session.isGenerating }
        XCTAssertTrue(session.send("second"))
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "On", "second", "Two"])
    }

    func testANewKeyReachesTheActiveModel() async throws {
        let one = replying("One")
        let session = await session(one, using: model(key: "old"))
        let other = try RemoteAddress.baseURL(from: "192.168.1.21", server: .lmStudio)
        session.keyChanged(to: RemoteKey("elsewhere", for: other), at: other)
        session.keyChanged(to: RemoteKey("new", for: base), at: base)
        session.send("first")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(one.requests.first?.value(forHTTPHeaderField: "Authorization"), "Bearer new")
        XCTAssertEqual(texts(session), ["first", "One"])
    }
}
