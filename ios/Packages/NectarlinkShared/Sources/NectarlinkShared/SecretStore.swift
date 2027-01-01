// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Security

/// Small secrets that never leave this iPhone.
public protocol SecretStore: Sendable {
    /// Nil when there's none by that name. "Can't be read now" is an error, never nil: a
    /// caller that took it for "missing" would make a new secret and lose the old one.
    func read(_ name: String) throws(SecretStoreError) -> Data?
    /// False when there was one already, which stays as it is.
    func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool
    func remove(_ name: String) throws(SecretStoreError)
}

public enum SecretStoreError: Error, Equatable, Sendable {
    /// The iPhone was restarted and hasn't been unlocked since.
    case locked
    case failed(OSStatus)
}

/// The keychain, readable once the iPhone was unlocked after a restart. Nothing in it goes
/// to iCloud, to a backup or to another iPhone.
public struct KeychainStore: SecretStore {
    public let service: String
    /// Who may read it besides the app: the App Group, for what an extension needs. Nothing
    /// else gets one, so an extension never sees the app's own keys.
    public let group: String?

    public init(service: String, group: String? = nil) {
        self.service = service
        self.group = group
    }

    public func read(_ name: String) throws(SecretStoreError) -> Data? {
        var query = item(name)
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        switch status {
        case errSecSuccess:
            guard let secret = found as? Data else { throw .failed(errSecDecode) }
            return secret
        case errSecItemNotFound: return nil
        default: throw Self.error(status)
        }
    }

    public func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool {
        var query = item(name)
        query[kSecValueData] = secret
        query[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        switch SecItemAdd(query as CFDictionary, nil) {
        case errSecSuccess: return true
        case errSecDuplicateItem: return false
        case let status: throw Self.error(status)
        }
    }

    public func remove(_ name: String) throws(SecretStoreError) {
        let status = SecItemDelete(item(name) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw Self.error(status) }
    }

    private func item(_ name: String) -> [CFString: Any] {
        var item: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: name,
            kSecAttrSynchronizable: false,
        ]
        if let group { item[kSecAttrAccessGroup] = group }
        return item
    }

    static func error(_ status: OSStatus) -> SecretStoreError {
        switch status {
        case errSecInteractionNotAllowed, errSecNotAvailable: .locked
        default: .failed(status)
        }
    }
}
