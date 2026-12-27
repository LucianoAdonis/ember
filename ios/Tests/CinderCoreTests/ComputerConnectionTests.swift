import XCTest
@testable import CinderCore

@MainActor
final class ComputerConnectionTests: XCTestCase {
    private final class Keys { var saved: RemoteKey?; var saves = 0 }
    private var keys = Keys()

    override func setUp() async throws {
        clean()
        AppSettings.setComputerEnabled(true)
        keys = Keys()
    }
    override func tearDown() async throws { clean() }

    private func clean() {
        for key in [AppSettings.offlineKey, AppSettings.computerKey, ComputerConnection.addressKey, ComputerConnection.serverKey] {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    private func connection(_ transport: any RemoteTransport, address: String = "192.168.1.20", key: String = "") -> ComputerConnection {
        let keys = keys
        let connection = ComputerConnection(transport: transport, keys: KeyStore(load: { keys.saved }, save: { keys.saved = $0; keys.saves += 1 }))
        connection.address = address
        if !key.isEmpty { connection.keyText = key }
        return connection
    }

    private func auth(_ transport: ScriptedTransport) -> String? { transport.requests.first?.value(forHTTPHeaderField: "Authorization") }

    func testConnectListsModelsAndSavesTheKeyWithItsAddress() async throws {
        let transport = ScriptedTransport(body: modelList("a", "b"))
        let connection = connection(transport, key: "key-one")
        connection.connect()
        try await eventually { connection.connected != nil }
        XCTAssertEqual(connection.models, ["a", "b"])
        XCTAssertEqual(auth(transport), "Bearer key-one")
        XCTAssertEqual(keys.saved?.origin, "http://192.168.1.20:1234")
        XCTAssertFalse(connection.connecting)
    }

    func testRejectedAddressSendsNothing() {
        let transport = ScriptedTransport(body: modelList("a"))
        for address in ["https://evil%E3%80%82example", "evil.example", "192.168.1.20:99999999999999999999"] {
            let connection = connection(transport, address: address, key: "key-one")
            connection.connect()
            XCTAssertNotNil(connection.problem, address)
            XCTAssertFalse(connection.connecting)
        }
        XCTAssertTrue(transport.requests.isEmpty)
        XCTAssertEqual(keys.saves, 0)
    }

    func testEditingTheAddressEndsTheAttemptAndFreesConnect() async throws {
        let slow = ScriptedTransport(body: nil), next = ScriptedTransport(body: modelList("b"))
        let connection = connection(TransportQueue(slow, next), key: "key-one")
        connection.connect()
        try await eventually { !slow.requests.isEmpty }
        connection.address = "192.168.1.21"
        XCTAssertFalse(connection.connecting)
        XCTAssertEqual(connection.keyText, "")
        connection.connect()
        try await eventually { connection.connected != nil && slow.closed == 1 }
        XCTAssertEqual(connection.connected?.host(), "192.168.1.21")
        XCTAssertEqual(connection.models, ["b"])
        XCTAssertNil(auth(next))
        XCTAssertNil(connection.problem)
    }

    /// The old server answers after the edit, although its request was cancelled.
    func testLateAnswersAndErrorsOfAnOldAddressAreIgnored() async throws {
        for status in [200, 401] {
            let late = ScriptedTransport(status: status, body: modelList("old"), late: true)
            let connection = connection(late, key: "key-one")
            let attempt = connection.connect()
            try await eventually { !late.requests.isEmpty }
            connection.address = "192.168.1.21"
            late.answerNow()
            await attempt?.value
            XCTAssertNil(connection.connected)
            XCTAssertNil(connection.problem)
            XCTAssertEqual(connection.models, [])
        }
        XCTAssertEqual(keys.saves, 0)
    }

    func testChangingTheServerTypeCountsAsAnotherAddress() async throws {
        let transport = ScriptedTransport(body: modelList("a"))
        let connection = connection(transport, key: "key-one")
        connection.connect()
        try await eventually { connection.connected != nil }
        connection.server = .ollama
        XCTAssertNil(connection.connected)
        XCTAssertEqual(connection.keyText, "")
        connection.server = .lmStudio
        XCTAssertEqual(connection.keyText, "key-one") // saved for that address
    }

    func testEditingTheKeyAsksForAnotherConnect() async throws {
        let one = ScriptedTransport(body: modelList("a")), two = ScriptedTransport(body: modelList("a"))
        let connection = connection(TransportQueue(one, two), key: "wrong")
        var accepted: [String?] = []
        connection.onKeyChanged = { accepted.append($1?.value) }
        connection.connect()
        try await eventually { connection.connected != nil }
        connection.keyText = "right"
        XCTAssertNil(connection.connected)
        XCTAssertEqual(connection.models, [])
        connection.connect()
        try await eventually { connection.connected != nil }
        XCTAssertEqual(auth(two), "Bearer right")
        XCTAssertEqual(connection.connectedKey?.value, "right")
        XCTAssertEqual(keys.saved?.value, "right")
        XCTAssertEqual(accepted, ["wrong", "right"])
    }

    func testEditingTheKeyDuringAnAttemptDropsItsAnswer() async throws {
        let late = ScriptedTransport(body: modelList("a"), late: true)
        let connection = connection(late, key: "wrong")
        let attempt = connection.connect()
        try await eventually { !late.requests.isEmpty }
        connection.keyText = "right"
        late.answerNow()
        await attempt?.value
        XCTAssertNil(connection.connected)
        XCTAssertNil(keys.saved)
    }

    func testLeavingOrTurningOffEndsTheAttemptQuietly() async throws {
        for turnOff in [false, true] {
            AppSettings.setComputerEnabled(true)
            let slow = ScriptedTransport(body: nil)
            let connection = connection(slow)
            let attempt = connection.connect()
            try await eventually { !slow.requests.isEmpty }
            if turnOff { AppSettings.setComputerEnabled(false); connection.turnedOff() } else { connection.cancel() }
            await attempt?.value
            XCTAssertEqual(slow.closed, 1)
            XCTAssertFalse(connection.connecting)
            XCTAssertNil(connection.problem)
        }
    }

    func testRedirectAndOfflineAreExplained() async throws {
        let redirect = connection(ScriptedTransport(status: 302, body: Data()), key: "key-one")
        redirect.connect()
        try await eventually { redirect.problem != nil }
        XCTAssertEqual(redirect.problem, RemoteError.redirected.localizedDescription)
        XCTAssertEqual(keys.saves, 0)

        AppSettings.setOffline(true)
        let transport = ScriptedTransport(body: modelList("a"))
        let offline = connection(transport)
        offline.connect()
        try await eventually { offline.problem != nil }
        XCTAssertEqual(offline.problem, RemoteError.offline.localizedDescription)
        XCTAssertTrue(transport.requests.isEmpty)
    }

    func testAClearedKeyStaysAway() async throws {
        let base = try RemoteAddress.baseURL(from: "192.168.1.20", server: .lmStudio)
        keys.saved = RemoteKey("key-one", for: base)
        let transport = ScriptedTransport(body: modelList("a"))
        let keys = keys
        let first = connection(transport)
        XCTAssertEqual(first.keyText, "key-one")
        first.keyText = ""
        first.appeared() // back from another tab
        XCTAssertEqual(first.keyText, "")
        XCTAssertNil(keys.saved)
        await first.connect()?.value
        XCTAssertNil(auth(transport))
        let second = ComputerConnection(transport: transport, keys: KeyStore(load: { keys.saved }, save: { keys.saved = $0 }))
        second.appeared() // the screen opened anew
        XCTAssertEqual(second.keyText, "")
    }

    func testClearingAKeyLeavesAnotherAddressesKeyAlone() throws {
        let other = try RemoteAddress.baseURL(from: "192.168.1.99", server: .lmStudio)
        keys.saved = RemoteKey("key-other", for: other)
        let connection = connection(ScriptedTransport(), key: "typed")
        connection.keyText = ""
        XCTAssertEqual(keys.saved?.value, "key-other")
    }

    func testANewKeyTypedBeforeTheNewAddressIsKept() async throws {
        let one = ScriptedTransport(body: modelList("a")), two = ScriptedTransport(body: modelList("b"))
        let connection = connection(TransportQueue(one, two), key: "key-one")
        await connection.connect()?.value
        connection.keyText = ""
        connection.keyText = "key-two"
        connection.address = "192.168.1.21"
        XCTAssertEqual(connection.keyText, "key-two")
        await connection.connect()?.value
        XCTAssertEqual(auth(two), "Bearer key-two")
    }

    /// Correcting a character doesn't free a key from its address.
    func testAnEditedKeyStillBelongsToItsAddress() async throws {
        let connection = connection(ScriptedTransport(body: modelList("a")), key: "key-one")
        await connection.connect()?.value
        connection.keyText = "key-onee"
        connection.address = "192.168.1.21"
        XCTAssertEqual(connection.keyText, "")
    }

    /// A server that answered just before the edit: its success arrives after it.
    func testASuccessThatArrivesAfterAnEditIsIgnored() async throws {
        let connection = connection(ScriptedTransport(), key: "key-one")
        var accepted = 0
        connection.onKeyChanged = { _, _ in accepted += 1 }
        let (answer, signal) = AsyncStream.makeStream(of: Void.self)
        let (asked, ask) = AsyncStream.makeStream(of: Void.self)
        connection.listModels = { _, _, _, _ in
            ask.yield()
            await Task.detached { for await _ in answer { break } }.value // whatever is cancelled
            return ["old"]
        }
        let attempt = connection.connect()
        for await _ in asked { break }
        connection.address = "192.168.1.21"
        signal.yield()
        await attempt?.value
        XCTAssertNil(connection.connected)
        XCTAssertEqual(connection.models, [])
        XCTAssertNil(keys.saved)
        XCTAssertEqual(keys.saves, 0)
        XCTAssertEqual(accepted, 0)
    }

    /// The whole way: once the field is emptied, the model in use sends no key.
    func testClearingTheKeyReachesTheModelInUse() async throws {
        let chat = ScriptedTransport()
        chat.sendText("hi"); chat.finish(); chat.end()
        let queue = TransportQueue(ScriptedTransport(body: modelList("m")), chat)
        let session = ChatSession(transport: queue)
        let connection = connection(queue, key: "key-one")
        connection.onKeyChanged = { session.keyChanged(to: $1, at: $0) }
        await connection.connect()?.value
        await session.use(RemoteModel(baseURL: try XCTUnwrap(connection.connected), key: connection.connectedKey, name: "m"))
        XCTAssertEqual(session.remote?.model.key?.value, "key-one")
        connection.keyText = ""
        session.send("first")
        try await eventually { !session.isGenerating }
        XCTAssertEqual(chat.requests.count, 1)
        XCTAssertNil(auth(chat))
        XCTAssertNil(keys.saved)
    }

    /// Changing the address clears the field by itself; that says nothing about the old address's key.
    func testLeavingAnAddressDoesNotTakeItsKeyFromTheModelInUse() async throws {
        let connection = connection(ScriptedTransport(body: modelList("a")), key: "key-one")
        await connection.connect()?.value
        connection.onKeyChanged = { _, _ in XCTFail("no key changed") }
        connection.address = "192.168.1.21"
        XCTAssertEqual(connection.keyText, "")
        XCTAssertEqual(keys.saved?.value, "key-one")
    }

    func testARefusedConnectDoesNotTieTheKey() async throws {
        let transport = ScriptedTransport(body: modelList("a"))
        let connection = connection(transport, key: "key-one")
        AppSettings.setOffline(true)
        XCTAssertNil(connection.connect())
        XCTAssertEqual(connection.problem, RemoteError.offline.localizedDescription)
        AppSettings.setOffline(false)
        connection.address = "192.168.1.20:8080"
        XCTAssertEqual(connection.keyText, "key-one")
        XCTAssertFalse(connection.keyWasCleared)
        XCTAssertTrue(transport.requests.isEmpty)
    }

    func testAKeyClearedByAnAddressChangeIsExplained() async throws {
        let connection = connection(ScriptedTransport(body: modelList("a")), key: "key-one")
        await connection.connect()?.value
        XCTAssertFalse(connection.keyWasCleared)
        connection.address = "192.168.1.2"
        XCTAssertTrue(connection.keyWasCleared)
        connection.address = "192.168.1.21" // still typing
        XCTAssertTrue(connection.keyWasCleared)
        connection.address = "192.168.1.20" // back, and so is the saved key
        XCTAssertFalse(connection.keyWasCleared)
        XCTAssertEqual(connection.keyText, "key-one")
        connection.address = "192.168.1.21"
        connection.connect()
        XCTAssertFalse(connection.keyWasCleared)
        connection.address = "192.168.1.20"
        connection.address = "192.168.1.21"
        XCTAssertTrue(connection.keyWasCleared)
        connection.keyText = "key-two"
        XCTAssertFalse(connection.keyWasCleared)
    }

    func testConnectingWithoutAKeyKeepsAnotherAddressesKey() async throws {
        let connection = connection(TransportQueue(ScriptedTransport(body: modelList("a")), ScriptedTransport(body: modelList("b"))), key: "key-one")
        await connection.connect()?.value
        connection.address = "192.168.1.21"
        await connection.connect()?.value
        XCTAssertEqual(connection.models, ["b"])
        connection.address = "192.168.1.20"
        XCTAssertEqual(connection.keyText, "key-one")
    }

    /// A key typed on the way and never used takes nothing with it when it is deleted.
    func testEmptyingAnUnusedKeyLeavesTheSavedOneAlone() async throws {
        let connection = connection(ScriptedTransport(body: modelList("a")), key: "key-one")
        await connection.connect()?.value
        connection.onKeyChanged = { _, _ in XCTFail("no key changed") }
        connection.address = "192.168.1.21"
        connection.keyText = "key-two"
        connection.address = "192.168.1.20"
        XCTAssertEqual(connection.keyText, "key-two")
        connection.keyText = ""
        XCTAssertEqual(keys.saved?.value, "key-one")
        connection.appeared()
        XCTAssertEqual(connection.keyText, "key-one")
    }

    /// A server may list its models without a key and still want one to chat.
    func testConnectingWithoutAKeyTakesNoneFromTheModelInUse() async throws {
        let connection = connection(ScriptedTransport(body: modelList("a")))
        connection.onKeyChanged = { _, _ in XCTFail("no key changed") }
        await connection.connect()?.value
        XCTAssertNotNil(connection.connected)
    }

    /// Blocked and allowed again before the attempt has begun: the task can't start sooner.
    func testAnOfflineBlinkRightAfterConnectSendsNothing() async throws {
        let transport = ScriptedTransport(body: modelList("a"))
        let connection = connection(transport)
        let attempt = connection.connect()
        AppSettings.setOffline(true)
        AppSettings.setOffline(false)
        await attempt?.value
        XCTAssertTrue(transport.requests.isEmpty)
        XCTAssertNil(connection.connected)
    }
}
