import Foundation
import Security

/// The last server's API key, kept in this device's Keychain together with its address.
enum ComputerKey {
    private static let query: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "com.neorgon.cinder.computer",
        kSecAttrAccount: "api-key",
    ]

    static func load() -> RemoteKey? {
        var item: CFTypeRef?
        let search = query.merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 }
        guard SecItemCopyMatching(search as CFDictionary, &item) == errSecSuccess, let data = item as? Data else { return nil }
        return try? JSONDecoder().decode(RemoteKey.self, from: data)
    }

    /// Replaces the saved key; nil removes it.
    static func save(_ key: RemoteKey?) {
        SecItemDelete(query as CFDictionary)
        guard let key, let data = try? JSONEncoder().encode(key) else { return }
        let item = query.merging([
            kSecValueData: data,
            kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]) { $1 }
        SecItemAdd(item as CFDictionary, nil)
    }
}
