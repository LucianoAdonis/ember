import XCTest
@testable import CinderCore

final class RemoteKeyTests: XCTestCase {
    private let secret = "made-up-key"

    private func url(_ text: String, _ server: ComputerServer = .lmStudio) -> URL {
        try! RemoteAddress.baseURL(from: text, server: server)
    }

    func testUsedKeyIsClearedWhenTheAddressChanges() {
        let changes = [
            url("192.168.1.21"),              // another computer
            url("192.168.1.20:9999"),         // another port
            url("192.168.1.20", .ollama),     // another server's default port
            url("https://192.168.1.20:1234"), // another scheme
            url("my-mac.local"),              // a name, even if it is the same machine
        ]
        for other in changes {
            var field = KeyField()
            field.text = secret
            XCTAssertNotNil(field.key(for: url("192.168.1.20")))
            field.addressChanged(to: other, saved: nil)
            XCTAssertEqual(field.text, "", "\(other)")
            XCTAssertNil(field.key(for: other), "\(other)")
        }
    }

    func testUsedKeyIsClearedWhileTheAddressIsIncomplete() {
        var field = KeyField()
        field.text = secret
        _ = field.key(for: url("192.168.1.20"))
        field.addressChanged(to: nil, saved: nil)
        XCTAssertEqual(field.text, "")
    }

    /// Even when the screen misses the change, asking for a key for another address gives none.
    func testUsedKeyIsNeverHandedToAnotherAddress() {
        var field = KeyField()
        field.text = secret
        _ = field.key(for: url("192.168.1.20"))
        XCTAssertNil(field.key(for: url("192.168.1.21")))
    }

    func testSavedKeyComesBackOnlyAtItsOwnAddress() {
        let saved = RemoteKey(secret, for: url("192.168.1.20"))
        var field = KeyField()
        field.addressChanged(to: url("192.168.1.21"), saved: saved)
        XCTAssertEqual(field.text, "")
        field.addressChanged(to: url("192.168.1.20"), saved: saved)
        XCTAssertEqual(field.text, secret)
        field.addressChanged(to: url("10.0.0.5"), saved: saved)
        XCTAssertEqual(field.text, "")
    }

    func testKeyTypedBeforeTheAddressIsKept() {
        var field = KeyField()
        field.text = secret
        field.addressChanged(to: nil, saved: nil)
        field.addressChanged(to: url("192.168.1.20"), saved: nil)
        XCTAssertEqual(field.key(for: url("192.168.1.20"))?.value, secret)
    }

    func testSamePlaceWrittenAnotherWayKeepsTheKey() {
        var field = KeyField()
        field.text = " \(secret)\n"
        let key = field.key(for: url("My-Mac.local"))
        XCTAssertEqual(key?.value, secret)
        XCTAssertEqual(field.key(for: url("http://my-mac.local:1234/v1/")), key)
    }

    func testBlankKeyIsNoKey() {
        var field = KeyField()
        field.text = "  "
        XCTAssertNil(field.key(for: url("192.168.1.20")))
    }

    func testSavedFormKeepsTheAddress() throws {
        let key = try XCTUnwrap(RemoteKey(secret, for: url("192.168.1.20")))
        let copy = try JSONDecoder().decode(RemoteKey.self, from: JSONEncoder().encode(key))
        XCTAssertEqual(copy, key)
        XCTAssertFalse(copy.belongs(to: url("192.168.1.21")))
        // A key without an address can't be read back.
        XCTAssertThrowsError(try JSONDecoder().decode(RemoteKey.self, from: Data(secret.utf8)))
    }

    func testKeysStayOutOfPrintedText() throws {
        let key = try XCTUnwrap(RemoteKey(secret, for: url("192.168.1.20")))
        var field = KeyField()
        field.text = secret
        let model = RemoteModel(baseURL: url("192.168.1.20"), key: key, name: "m")
        for value in [key, field, model, Optional(key) as Any] as [Any] {
            var dumped = ""
            dump(value, to: &dumped)
            for text in ["\(value)", String(reflecting: value), dumped] { XCTAssertFalse(text.contains(secret), text) }
        }
    }
}
