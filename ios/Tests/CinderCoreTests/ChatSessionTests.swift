import XCTest
@testable import CinderCore

@MainActor
final class ChatSessionTests: XCTestCase {
    private let base = try! RemoteAddress.baseURL(from: "192.168.1.20", server: .lmStudio)
    private let local = ModelFile(url: URL(fileURLWithPath: "/made-up/local.gguf"))
    private let otherLocal = ModelFile(url: URL(fileURLWithPath: "/made-up/other.gguf"))

    override func setUp() async throws { clean(); LocalScript.shared.reset(); AppSettings.setComputerEnabled(true) }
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

    /// A local reply that was told to stop and hasn't yet; what a switch has to wait for.
    private func busyWithALocalReply() async throws -> ChatSession {
        let session = await session(replying("One"))
        await session.load(local)
        XCTAssertTrue(session.send("hi"))
        try await eventually { session.messages.last?.text == "local" }
        LocalScript.shared.holdsStop = true
        return session
    }

    /// Starts a switch and returns once it is waiting for the reply to end.
    private func waiting(_ work: @escaping @MainActor () async -> Void) async throws -> Task<Void, Never> {
        let stops = LocalScript.shared.stops
        let task = Task { await work() }
        try await eventually { LocalScript.shared.stops > stops }
        return task
    }

    private func release(_ tasks: Task<Void, Never>...) async {
        LocalScript.shared.releaseStops()
        for task in tasks { await task.value }
    }

    func testUseThenLoadLeavesTheLocalModelAlone() async throws {
        let session = try await busyWithALocalReply()
        let use = try await waiting { await session.use(self.model()) }
        let load = try await waiting { await session.load(self.local) }
        await release(use, load)
        XCTAssertNotNil(session.engine)
        XCTAssertNil(session.remote)
        XCTAssertEqual(session.activeModelName, "local")
        XCTAssertEqual(session.chatOwner, .device(local.url))
    }

    func testTheLastOfTwoUsesWins() async throws {
        let session = try await busyWithALocalReply()
        let one = try await waiting { await session.use(self.model("one")) }
        let two = try await waiting { await session.use(self.model("two")) }
        await release(one, two)
        XCTAssertNil(session.engine)
        XCTAssertEqual(session.remote?.model.name, "two")
        XCTAssertEqual(session.chatOwner, .computer(base, model: "two"))
    }

    func testAKeyAcceptedDuringASwitchIsTheOneUsed() async throws {
        let one = replying("One")
        let session = await session(one)
        await session.load(local)
        session.send("hi")
        try await eventually { session.messages.last?.text == "local" }
        LocalScript.shared.holdsStop = true
        let use = try await waiting { await session.use(self.model(key: "old")) }
        session.keyChanged(to: RemoteKey("new", for: base), at: base)
        await release(use)
        XCTAssertEqual(session.remote?.model.key?.value, "new")
        session.send("first")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(one.requests.first?.value(forHTTPHeaderField: "Authorization"), "Bearer new")
    }

    func testAKeyOfAnotherAddressDoesNotTouchASwitch() async throws {
        let session = try await busyWithALocalReply()
        let other = try RemoteAddress.baseURL(from: "192.168.1.21", server: .lmStudio)
        let use = try await waiting { await session.use(self.model(key: "old")) }
        session.keyChanged(to: RemoteKey("elsewhere", for: other), at: other)
        await release(use)
        XCTAssertEqual(session.remote?.model.key?.value, "old")
    }

    func testTurningOffDuringASwitchLeavesTheComputerUnused() async throws {
        for backOn in [false, true] {
            LocalScript.shared.reset()
            AppSettings.setComputerEnabled(true)
            let session = try await busyWithALocalReply()
            let use = try await waiting { await session.use(self.model()) }
            AppSettings.setComputerEnabled(false)
            await session.disconnectComputer()
            AppSettings.setComputerEnabled(backOn)
            await release(use)
            XCTAssertNil(session.remote, "back on: \(backOn)")
            XCTAssertNotNil(session.engine)
            XCTAssertEqual(texts(session), ["hi", "local"])
        }
    }

    func testUseDuringALoadIsRefused() async throws {
        let session = try await busyWithALocalReply()
        let load = try await waiting { await session.load(self.local) }
        await session.use(model())
        XCTAssertNil(session.remote)
        await release(load)
        XCTAssertNil(session.remote)
        XCTAssertNotNil(session.engine)
    }

    // MARK: A load that fails

    func testAFailedLoadKeepsTheComputersChat() async throws {
        let again = replying("Two")
        let session = await session(replying("One"), again)
        session.send("first")
        try await eventually { !session.isGenerating }
        LocalScript.shared.failsToLoad = true
        await session.load(local)
        XCTAssertNil(session.activeModelName)
        XCTAssertNotNil(session.lastError)
        XCTAssertEqual(texts(session), ["first", "One"])
        await session.use(model())
        session.send("second")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "One", "second", "Two"])
    }

    func testAFailedLoadKeepsALocalChatForItsOwnModel() async throws {
        LocalScript.shared.finishes = true
        let session = ChatSession(transport: TransportQueue())
        await session.load(local)
        session.send("private")
        try await eventually { !session.isGenerating }
        LocalScript.shared.failsToLoad = true
        await session.load(otherLocal)
        XCTAssertEqual(texts(session), ["private", "local"])
        LocalScript.shared.failsToLoad = false
        await session.load(local)
        XCTAssertEqual(texts(session), ["private", "local"])
        await session.load(otherLocal)
        XCTAssertEqual(texts(session), [])
    }

    // MARK: Replies without text

    func testAFailedSendLeavesNoEmptyReplyAndCanBeTriedAgain() async throws {
        let session = await session(replying("", status: 401), replying("One"))
        session.send("first")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first"])
        XCTAssertEqual(session.lastError, RemoteError.keyRefused.localizedDescription)
        session.regenerate()
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "One"])
    }

    func testABlankRegenerateBringsTheReplyBack() async throws {
        let session = await session(replying("One"), replying(" \\n "))
        session.send("first")
        try await eventually { !session.isGenerating }
        session.regenerate()
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "One"])
        XCTAssertNotNil(session.lastError)
    }

    /// An earlier Stop must not make a later interruption look like the person's choice.
    func testAnOldStopDoesNotCountForTheNextReply() async throws {
        let session = await session(replying("One", finished: false), replying("Tw", finished: false))
        session.send("first")
        try await eventually { session.messages.last?.text == "One" }
        session.stopGenerating()
        try await eventually { !session.isGenerating }
        session.regenerate()
        try await eventually { session.messages.last?.text == "Tw" }
        AppSettings.setOffline(true)
        try await eventually { !session.isGenerating }
        XCTAssertEqual(texts(session), ["first", "One"])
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
