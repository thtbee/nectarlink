// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation
import NectarlinkCore
import NectarlinkShared

/// The key that seals the core's own keys, in the keychain.
///
/// Everything this iPhone is to its PCs hangs on it, so three cases are told apart:
/// - the keychain is locked (restarted, not unlocked since): wait, touch nothing;
/// - the key is gone but the core's files are there (moved to another iPhone): the files
///   can't be opened any more, and pairing starts over;
/// - neither is there: a new install, which gets a new key.
struct KeyVault: Sendable {
    enum State: Equatable, Sendable {
        case ready
        case locked
        case lost
    }

    static let service = "app.nectarlink.core"
    static let keyName = "data-key-v1"
    static let seedName = "install-seed-v1"

    let store: any SecretStore
    /// The core's folder.
    let data: URL

    init(store: any SecretStore = KeychainStore(service: Self.service), data: URL) {
        self.store = store
        self.data = data
    }

    /// The file the core keeps this iPhone's identity in.
    var identity: URL { data.appending(path: "identity.key", directoryHint: .notDirectory) }

    /// Whether the core ever ran here.
    var hasIdentity: Bool { FileManager.default.fileExists(atPath: identity.path) }

    /// Looks for the key, and makes one on a new install only. Throws what the keychain
    /// said when it's neither locked nor clear: then it's tried again later.
    func open() throws(SecretStoreError) -> State {
        do {
            if hasIdentity {
                // iOS keeps this file shut until the first unlock. As long as it is, what
                // the keychain says can't be trusted either.
                guard canReadIdentity else { return .locked }
                return try store.read(Self.keyName) == nil ? .lost : .ready
            }
            if try store.read(Self.keyName) == nil {
                // False when another start was faster: that one's key is the key.
                _ = try store.add(Self.keyName, Self.newSecret())
            }
            return .ready
        } catch {
            if error == .locked { return .locked }
            throw error
        }
    }

    /// Makes the key again after it was lost. The core's old files must be out of the way.
    func startOver() throws(SecretStoreError) {
        _ = try store.add(Self.keyName, Self.newSecret())
    }

    /// Random bytes that stay the same when the app is installed again. The core makes a
    /// different ID from them for each PC, so a PC knows this iPhone when it pairs again.
    func installSeed() throws(SecretStoreError) -> String {
        if let seed = try store.read(Self.seedName) { return seed.hex }
        _ = try store.add(Self.seedName, Self.newSecret())
        guard let seed = try store.read(Self.seedName) else { throw .failed(errSecItemNotFound) }
        return seed.hex
    }

    private var canReadIdentity: Bool {
        guard let file = try? FileHandle(forReadingFrom: identity) else { return false }
        defer { try? file.close() }
        return (try? file.read(upToCount: 1)) != nil
    }

    private static func newSecret() -> Data {
        SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
    }
}

extension Data {
    var hex: String {
        map { byte in
            let digits = String(byte, radix: 16)
            return byte < 16 ? "0" + digits : digits
        }.joined()
    }
}

/// Seals the core's keys with the one in the vault (AES-256-GCM: nonce, ciphertext, tag).
/// It never makes a key: without one, what it was asked to open would be lost for good.
final class KeychainKeyProtector: KeyProtector {
    private static let context = Data("nectarlink/ios-keychain/v1".utf8)

    private let store: any SecretStore

    init(store: any SecretStore) {
        self.store = store
    }

    func protect(plaintext: Data) throws -> Data {
        let sealed = try reporting { try AES.GCM.seal(plaintext, using: try key(), authenticating: Self.context).combined }
        guard let sealed else { throw NectarlinkError.Internal(reason: "keychain: no sealed data") }
        return sealed
    }

    func unprotect(ciphertext: Data) throws -> Data {
        try reporting {
            try AES.GCM.open(AES.GCM.SealedBox(combined: ciphertext), using: try key(), authenticating: Self.context)
        }
    }

    private func key() throws -> SymmetricKey {
        guard let secret = try store.read(KeyVault.keyName) else {
            throw NectarlinkError.Internal(reason: "keychain: no key")
        }
        guard secret.count == 32 else { throw NectarlinkError.Internal(reason: "keychain: not a key") }
        return SymmetricKey(data: secret)
    }

    /// The core understands its own errors only.
    private func reporting<T>(_ work: () throws -> T) throws -> T {
        do {
            return try work()
        } catch let error as NectarlinkError {
            throw error
        } catch {
            throw NectarlinkError.Internal(reason: "keychain: \(error)")
        }
    }
}
