import XCTest
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
@testable import CinderCore

/// The rule: a chat never goes to a model it wasn't with. These look at what is really
/// sent, for every way of moving between models, not at what the screen shows.
@MainActor
final class ChatOwnershipTests: XCTestCase {
    private enum Place: CaseIterable, Hashable {
        case deviceA, deviceB, computerA, computerAOtherModel, computerB

        var file: ModelFile? {
            switch self {
            case .deviceA: return ModelFile(url: URL(fileURLWithPath: "/made-up/a.gguf"))
            case .deviceB: return ModelFile(url: URL(fileURLWithPath: "/made-up/b.gguf"))
            default: return nil
            }
        }
        var remote: RemoteModel? {
            let (address, name): (String, String)
            switch self {
            case .computerA: (address, name) = ("192.168.1.20", "m")
            case .computerAOtherModel: (address, name) = ("192.168.1.20", "other")
            case .computerB: (address, name) = ("192.168.1.21", "m")
            default: return nil
            }
            return RemoteModel(baseURL: try! RemoteAddress.baseURL(from: address, server: .lmStudio), key: nil, name: name)
        }
        /// Words that only ever belong in this place's chat, from the person and from the model.
        var mark: String { "only-\(self)-" }
        var answer: String { "answer-of-\(self)-" }
    }

    /// How the person leaves a model before the next one.
    private enum Leaving: CaseIterable {
        case directly, midReply, disconnecting, afterAFailedLoad, unloading, clearing, afterABenchmark
    }

    /// Answers every chat with `answer` and keeps the bodies.
    private final class Recorder: RemoteTransport, @unchecked Sendable {
        private let lock = NSLock()
        private var _bodies: [String] = []
        private var _answer = "", _finishes = true
        var answer: String { get { lock.withLock { _answer } } set { lock.withLock { _answer = newValue } } }
        /// Otherwise a reply goes quiet after its text and waits to be stopped.
        var finishes: Bool { get { lock.withLock { _finishes } } set { lock.withLock { _finishes = newValue } } }
        var bodies: [String] { lock.withLock { _bodies } }

        func data(for request: URLRequest) async throws -> (status: Int, body: Data) { (200, Data()) }
        func stream(_ request: URLRequest, read: (Int, AsyncThrowingStream<UInt8, Error>) async throws -> Void) async throws {
            lock.withLock { _bodies.append(String(decoding: request.httpBody ?? Data(), as: UTF8.self)) }
            let (bytes, feed) = AsyncThrowingStream.makeStream(of: UInt8.self)
            for byte in Data("data: {\"choices\":[{\"delta\":{\"content\":\"\(answer)\"}}]}\n\n".utf8) { feed.yield(byte) }
            if finishes {
                for byte in Data("data: [DONE]\n\n".utf8) { feed.yield(byte) }
                feed.finish()
            }
            try await read(200, bytes)
        }
    }

    override func setUp() async throws {
        LocalScript.shared.reset()
        LocalScript.shared.finishes = true
        AppSettings.setOffline(false)
        AppSettings.setComputerEnabled(true)
    }
    override func tearDown() async throws {
        LocalScript.shared.reset()
        UserDefaults.standard.removeObject(forKey: AppSettings.computerKey)
        UserDefaults.standard.removeObject(forKey: AppSettings.offlineKey)
    }

    private func visit(_ route: [Place], leaving: Leaving) async throws {
        LocalScript.shared.reset()
        LocalScript.shared.finishes = leaving != .midReply
        let recorder = Recorder()
        recorder.finishes = leaving != .midReply
        let session = ChatSession(transport: recorder)
        for (step, place) in route.enumerated() {
            if step > 0 {
                switch leaving {
                case .directly, .midReply: break
                case .disconnecting: await session.disconnectComputer() // nothing to do after a model on the device
                case .unloading: await session.unload()
                case .clearing: session.clearChat()
                case .afterABenchmark: await session.runBenchmark() // only after a model on the device
                case .afterAFailedLoad:
                    LocalScript.shared.failsToLoad = true
                    await session.load(ModelFile(url: URL(fileURLWithPath: "/made-up/broken.gguf")))
                    LocalScript.shared.failsToLoad = false
                }
            }
            if let file = place.file { await session.load(file) }
            if let remote = place.remote { await session.use(remote) }

            let (before, local) = (recorder.bodies.count, LocalScript.shared.sent.count)
            (LocalScript.shared.answer, recorder.answer) = (place.answer, place.answer)
            XCTAssertTrue(session.send(place.mark + "\(step)"))
            try await eventually { session.messages.last?.text == place.answer && session.isGenerating == (leaving == .midReply) }
            // Exactly one request, to the right side.
            XCTAssertEqual(recorder.bodies.count - before, place.remote == nil ? 0 : 1)
            XCTAssertEqual(LocalScript.shared.sent.count - local, place.file == nil ? 0 : 1)
            let sent = place.remote == nil
                ? LocalScript.shared.sent.last?.map(\.content).joined(separator: "\n") ?? ""
                : recorder.bodies.last ?? ""
            XCTAssertTrue(sent.contains(place.mark + "\(step)"))
            for other in Place.allCases where other != place {
                XCTAssertFalse(sent.contains(other.mark), "\(other)'s chat went to \(place): \(route), \(leaving)")
                XCTAssertFalse(sent.contains(other.answer), "\(other)'s reply went to \(place): \(route), \(leaving)")
            }
        }
        await session.unload()
    }

    /// Every route of three models, left in each of these ways: 875 of them.
    func testNoRouteSendsAChatToAnotherModel() async throws {
        for leaving in Leaving.allCases {
            for a in Place.allCases { for b in Place.allCases { for c in Place.allCases {
                try await visit([a, b, c], leaving: leaving)
            } } }
        }
    }

    /// The rule must not be met by forgetting everything: the same model keeps its chat.
    func testTheSameModelGetsItsChatBack() async throws {
        let recorder = Recorder()
        let session = ChatSession(transport: recorder)
        let model = try XCTUnwrap(Place.computerA.remote)
        await session.use(model)
        session.send("only-computerA-0")
        try await eventually { !session.isGenerating }
        await session.disconnectComputer()
        await session.use(model)
        session.send("only-computerA-1")
        try await eventually { !session.isGenerating }
        XCTAssertTrue(try XCTUnwrap(recorder.bodies.last).contains("only-computerA-0"))
    }
}
