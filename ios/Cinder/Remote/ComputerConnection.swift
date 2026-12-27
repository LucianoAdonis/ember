import Foundation
import Observation

/// Where the last key is kept: the Keychain in the app, memory in the tests.
struct KeyStore {
    var load: () -> RemoteKey?
    var save: (RemoteKey?) -> Void
}

/// What the "On your computer" screen edits, and the attempt to connect with it. Any edit
/// ends the attempt, so a late answer or error never shows up under another address or key.
@MainActor
@Observable
final class ComputerConnection {
    static let addressKey = "computerAddress"
    static let serverKey = "computerServer"

    var address: String {
        didSet {
            guard address != oldValue else { return }
            UserDefaults.standard.set(address, forKey: Self.addressKey)
            addressChanged()
        }
    }
    var server: ComputerServer {
        didSet {
            guard server != oldValue else { return }
            UserDefaults.standard.set(server.rawValue, forKey: Self.serverKey)
            addressChanged()
        }
    }
    var keyText: String {
        get { key.text }
        set {
            guard newValue != key.text else { return }
            let origin = key.origin
            key.text = newValue
            // Emptying the field of this address's key removes the saved one too, or it would
            // come back by itself, and a model in use there stops sending it. A key that was
            // typed and never used takes nothing with it.
            if newValue.isEmpty, let url, origin == RemoteAddress.origin(of: url) {
                if keys.load()?.belongs(to: url) == true { keys.save(nil) }
                onKeyChanged(url, nil)
            }
            keyWasCleared = false
            // The list was read with the old key; the new one needs its own Connect.
            cancel()
            forget()
        }
    }

    private(set) var models: [String] = []
    private(set) var connected: URL?
    /// The key `connected` accepted, not whatever the field holds now.
    private(set) var connectedKey: RemoteKey?
    private(set) var connecting = false
    private(set) var problem: String?
    /// The key field was emptied by a change of address, not by the person.
    private(set) var keyWasCleared = false
    /// The server listed its models with this key, or the person emptied the field (nil).
    @ObservationIgnored var onKeyChanged: (URL, RemoteKey?) -> Void = { _, _ in }
    /// Reads the server's models; the tests put a slower one in its place.
    @ObservationIgnored var listModels: @Sendable (URL, RemoteKey?, any RemoteTransport, Int) async throws -> [String] = {
        try await RemoteEngine.models(baseURL: $0, key: $1, transport: $2, since: $3)
    }

    private var key = KeyField()
    @ObservationIgnored private var attempt: Task<Void, Never>?
    @ObservationIgnored private var attempts = 0
    @ObservationIgnored private let transport: any RemoteTransport
    @ObservationIgnored private let keys: KeyStore

    init(transport: any RemoteTransport, keys: KeyStore) {
        self.transport = transport
        self.keys = keys
        address = UserDefaults.standard.string(forKey: Self.addressKey) ?? ""
        server = UserDefaults.standard.string(forKey: Self.serverKey).flatMap(ComputerServer.init) ?? .lmStudio
    }

    private var url: URL? { try? RemoteAddress.baseURL(from: address, server: server) }

    /// Fills in the saved key if it belongs to the address.
    func appeared() {
        key.addressChanged(to: url, saved: keys.load())
    }

    @discardableResult
    func connect() -> Task<Void, Never>? {
        cancel()
        forget()
        let url: URL
        do {
            url = try RemoteAddress.baseURL(from: address, server: server)
        } catch {
            problem = error.localizedDescription
            return nil
        }
        // Nothing would be sent, so the key isn't tied to this address either.
        if let block = AppSettings.computerBlock {
            problem = block.localizedDescription
            return nil
        }
        let used = key.key(for: url)
        keyWasCleared = false
        let transport = transport, listModels = listModels, blocks = AppSettings.computerBlocks
        let id = attempts
        connecting = true
        let task = Task {
            let result: Result<[String], Error>
            do {
                result = .success(try await listModels(url, used, transport, blocks))
            } catch {
                result = .failure(error)
            }
            guard id == attempts else { return } // edited, left or connected again meanwhile
            connecting = false
            attempt = nil
            switch result {
            case .success(let found):
                models = found
                connected = url
                connectedKey = used
                // Connecting without a key takes none away: some servers list their models to
                // anyone and still ask for a key to chat. Emptying the field does that.
                if let used {
                    keys.save(used)
                    onKeyChanged(url, used)
                }
            case .failure(let error):
                problem = RemoteEngine.message(for: error)
            }
        }
        attempt = task
        return task
    }

    /// Ends the attempt under way, if any, and its request.
    func cancel() {
        attempts += 1
        attempt?.cancel()
        attempt = nil
        connecting = false
    }

    func turnedOff() {
        cancel()
        forget()
    }

    private func addressChanged() {
        cancel()
        forget()
        let hadKey = !key.text.isEmpty
        key.addressChanged(to: url, saved: keys.load())
        keyWasCleared = key.text.isEmpty && (hadKey || keyWasCleared)
    }

    private func forget() {
        connected = nil
        connectedKey = nil
        models = []
        problem = nil
    }
}
