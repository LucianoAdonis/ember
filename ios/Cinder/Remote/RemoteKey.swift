import Foundation

/// An API key and the one address it may be sent to. This keeps a key from following an
/// edited address; it does not prove which machine answers there.
struct RemoteKey: Codable, Equatable, Sendable, Redacted {
    let value: String
    let origin: String

    /// Nil when there is no key to send.
    init?(_ text: String, for url: URL) {
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { return nil }
        self.value = value
        origin = RemoteAddress.origin(of: url)
    }

    func belongs(to url: URL) -> Bool { origin == RemoteAddress.origin(of: url) }
}

/// The key field on the computer screen. A key that was saved or used belongs to its
/// address, edits included, and is cleared when the address changes. One typed into an
/// empty field is new: it belongs to no address until its first use.
struct KeyField: Equatable, Redacted {
    var text = "" {
        didSet { if text.isEmpty { origin = nil } }
    }
    private(set) var origin: String?

    /// `url` is nil while the address is incomplete. The saved key comes back only at its own address.
    mutating func addressChanged(to url: URL?, saved: RemoteKey?) {
        if let origin, origin != url.map(RemoteAddress.origin) {
            text = ""
        }
        if text.isEmpty, let url, let saved, saved.belongs(to: url) {
            text = saved.value
            origin = saved.origin
        }
    }

    /// The key to send to `url`, tied to it from now on.
    mutating func key(for url: URL) -> RemoteKey? {
        addressChanged(to: url, saved: nil)
        let key = RemoteKey(text, for: url)
        origin = key?.origin
        return key
    }
}

/// Keeps a key out of anything printed, logged or dumped by accident.
protocol Redacted: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {}

extension Redacted {
    var description: String { "\(Self.self)(hidden)" }
    var debugDescription: String { description }
    var customMirror: Mirror { Mirror(self, children: []) }
}
