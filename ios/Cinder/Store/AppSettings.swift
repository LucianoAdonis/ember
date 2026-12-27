import Foundation

/// Settings that decide what the app may reach on the network. Cinder talks to
/// huggingface.co (and its download CDN) and to raw.githubusercontent.com for the
/// catalog, plus a server on the person's local network once they turn that on
/// (Remote/); Offline mode blocks all of it.
enum AppSettings {
    static let offlineKey = "offlineMode"
    static let computerKey = "computerEnabled"
    static let adultKey = "adultConfirmed"

    static var offline: Bool { UserDefaults.standard.bool(forKey: offlineKey) }
    static var computerEnabled: Bool { UserDefaults.standard.bool(forKey: computerKey) }
    /// Why a request to the person's computer may not go out now; nil when it may.
    static var computerBlock: RemoteError? {
        if !computerEnabled { return .turnedOff }
        return offline ? .offline : nil
    }

    /// Sent the moment talking to the computer stops being allowed. Requests in flight end
    /// on it even if the setting is changed back at once.
    static let computerBlocked = Notification.Name("CinderComputerBlocked")

    // Every switch in the app goes through these two, so none is missed.
    static func setOffline(_ on: Bool) {
        UserDefaults.standard.set(on, forKey: offlineKey)
        if on { NotificationCenter.default.post(name: computerBlocked, object: nil) }
    }

    static func setComputerEnabled(_ on: Bool) {
        UserDefaults.standard.set(on, forKey: computerKey)
        if !on { NotificationCenter.default.post(name: computerBlocked, object: nil) }
    }

    static var adultConfirmed: Bool { UserDefaults.standard.bool(forKey: adultKey) }
}
