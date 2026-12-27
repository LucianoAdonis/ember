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
            key.text = newValue
            // Emptying the field removes the saved key too, or it would come back by itself.
            if newValue.isEmpty, let url, keys.load()?.belongs(to: url) == true { keys.save(nil) }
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
    @ObservationIgnored var onConnected: (URL, RemoteKey?) -> Void = { _, _ in }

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
        let used = key.key(for: url)
        let transport = transport
        let id = attempts
        connecting = true
        let task = Task {
            let result: Result<[String], Error>
            do {
                result = .success(try await RemoteEngine.models(baseURL: url, key: used, transport: transport))
            } catch {
                result = .failure(error)
            }
            guard id == attempts else { return } // edited, left or connected again meanwhile
            connecting = false
            attempt = nil
            switch result {
            case .success(let found):
                keys.save(used)
                models = found
                connected = url
                connectedKey = used
                onConnected(url, used)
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
        key.addressChanged(to: url, saved: keys.load())
    }

    private func forget() {
        connected = nil
        connectedKey = nil
        models = []
        problem = nil
    }
}
