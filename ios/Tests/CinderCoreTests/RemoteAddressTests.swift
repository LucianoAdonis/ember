import XCTest
@testable import CinderCore

final class RemoteAddressTests: XCTestCase {
    func testLocalAddressesAreAccepted() throws {
        for (typed, server, expected) in [
            ("192.168.1.20", ComputerServer.lmStudio, "http://192.168.1.20:1234/v1"),
            (" 10.0.0.5:9/ ", .other, "http://10.0.0.5:9/v1"),
            ("172.16.0.1", .llamaCpp, "http://172.16.0.1:8080/v1"),
            ("My-Mac.local", .ollama, "http://my-mac.local:11434/v1"),
            ("http://my-mac.local:1234/v1/", .ollama, "http://my-mac.local:1234/v1"),
            ("https://nas/llm", .other, "https://nas/llm/v1"),
            ("192.168.1.20:", .lmStudio, "http://192.168.1.20:1234/v1"),
        ] {
            XCTAssertEqual(try RemoteAddress.baseURL(from: typed, server: server).absoluteString, expected, typed)
        }
    }

    func testOtherAddressesAreRejected() {
        for typed in [
            "", "evil.example", "8.8.8.8", "172.32.0.1", "192.169.1.1", "127.0.0.1", "ftp://nas",
            // Looks local, isn't.
            "192.168.1.20.evil.example", "192.168.1.20@evil.example", "http://nas:x@evil.example",
            "evil.example/.local", "evil.example#.local", "evil.example?.local", "evil.example%2F.local",
            "evil.example%23.local", "evil.example\\.local", ".local", "my-mac.local.",
            // Numbers that other parsers read as an address.
            "134744072", "0x08080808", "010.0.0.1", "192.168.1",
            // Characters that become dots, plain and escaped.
            "https://evil%E3%80%82example", "https://evil。example", "evil．example", "https://evil｡example",
            "https://evil%2Eexample", "https://evil%EF%BC%8Eexample", "https://8%E3%80%828%E3%80%828%E3%80%828",
            // Ports.
            "192.168.1.20:0", "192.168.1.20:99999", "192.168.1.20:99999999999999999999", "192.168.1.20:-5", "192.168.1.20:12ab",
            // Not supported.
            "[fe80::1]:1234", "fe80::1",
        ] {
            XCTAssertThrowsError(try RemoteAddress.baseURL(from: typed, server: .lmStudio), typed) {
                XCTAssertTrue($0 is RemoteError, typed)
            }
        }
    }
}
