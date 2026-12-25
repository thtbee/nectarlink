// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Security
import Synchronization
import Testing
@testable import NectarLink

/// A keychain in memory that can be locked.
final class MemorySecrets: SecretStore {
    private struct State {
        var items: [String: Data] = [:]
        var error: SecretStoreError?
    }

    private let state = Mutex(State())

    var error: SecretStoreError? {
        get { state.withLock { $0.error } }
        set { state.withLock { $0.error = newValue } }
    }

    var names: Set<String> { state.withLock { Set($0.items.keys) } }

    func forget() { state.withLock { $0.items = [:] } }

    func read(_ name: String) throws(SecretStoreError) -> Data? {
        let (item, error) = state.withLock { ($0.items[name], $0.error) }
        if let error { throw error }
        return item
    }

    func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool {
        if let error { throw error }
        return state.withLock { state in
            guard state.items[name] == nil else { return false }
            state.items[name] = secret
            return true
        }
    }

    func remove(_ name: String) throws(SecretStoreError) {
        if let error { throw error }
        _ = state.withLock { $0.items.removeValue(forKey: name) }
    }
}

func temporaryFolder() throws -> URL {
    let folder = URL.temporaryDirectory.appending(path: "nl-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
}

@Suite("KeyVault")
struct KeyVaultTests {
    let secrets = MemorySecrets()
    let vault: KeyVault

    init() throws {
        vault = KeyVault(store: secrets, data: try temporaryFolder())
    }

    private func leaveIdentity() throws {
        try Data("NLK1".utf8).write(to: vault.identity)
    }

    @Test func aNewInstallGetsAKeyAndKeepsIt() throws {
        #expect(try vault.open() == .ready)
        let key = try secrets.read(KeyVault.keyName)
        #expect(key?.count == 32)
        #expect(try vault.open() == .ready)
        #expect(try secrets.read(KeyVault.keyName) == key)
    }

    @Test func aLockedKeychainIsNeverTakenForAMissingKey() throws {
        try leaveIdentity()
        secrets.error = .locked
        #expect(try vault.open() == .locked)
        secrets.error = nil
        #expect(secrets.names.isEmpty)
    }

    @Test func aLockedKeychainOnANewInstallMakesNothing() throws {
        secrets.error = .locked
        #expect(try vault.open() == .locked)
        secrets.error = nil
        #expect(secrets.names.isEmpty)
    }

    @Test func filesThatCannotBeReadMeanLocked() throws {
        // Before the first unlock iOS keeps the core's files shut, and what the keychain
        // says then counts for nothing.
        try leaveIdentity()
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: vault.identity.path)
        #expect(try vault.open() == .locked)
    }

    @Test func aRestoredIPhoneHasFilesWithoutAKey() throws {
        try leaveIdentity()
        #expect(try vault.open() == .lost)
        #expect(secrets.names.isEmpty)
        try vault.startOver()
        #expect(try secrets.read(KeyVault.keyName)?.count == 32)
    }

    @Test func anythingElseIsAnErrorToTryAgain() throws {
        try leaveIdentity()
        secrets.error = .failed(errSecIO)
        #expect(throws: SecretStoreError.failed(errSecIO)) { try vault.open() }
    }

    @Test func theInstallSeedStays() throws {
        let seed = try vault.installSeed()
        #expect(seed.count == 64)
        #expect(try vault.installSeed() == seed)
        #expect(try KeyVault(store: secrets, data: vault.data).installSeed() == seed)
    }

    @Test func sealsAndOpens() throws {
        _ = try vault.open()
        let protector = KeychainKeyProtector(store: secrets)
        let secret = Data((0..<32).map { UInt8($0) })
        let sealed = try protector.protect(plaintext: secret)
        #expect(sealed.count == 32 + 12 + 16)
        let again = try protector.protect(plaintext: secret)
        #expect(sealed != again)
        #expect(try protector.unprotect(ciphertext: sealed) == secret)
    }

    @Test func neverMakesAKeyWhileSealing() throws {
        let protector = KeychainKeyProtector(store: secrets)
        #expect(throws: NectarlinkError.self) { try protector.protect(plaintext: Data([1])) }
        #expect(secrets.names.isEmpty)
    }

    @Test func aChangedOrForeignBlobDoesNotOpen() throws {
        _ = try vault.open()
        let protector = KeychainKeyProtector(store: secrets)
        var sealed = try protector.protect(plaintext: Data([1, 2, 3]))
        sealed[sealed.count - 1] ^= 1
        #expect(throws: NectarlinkError.self) { try protector.unprotect(ciphertext: sealed) }
        #expect(throws: NectarlinkError.self) { try protector.unprotect(ciphertext: Data()) }
    }

    /// The simulator's own keychain.
    @Test func theRealKeychainKeepsOneOfEach() throws {
        let keychain = KeychainStore(service: "app.nectarlink.test.\(UUID().uuidString)")
        defer { try? keychain.remove("a") }
        #expect(try keychain.read("a") == nil)
        #expect(try keychain.add("a", Data([1])))
        #expect(try !keychain.add("a", Data([2])))
        #expect(try keychain.read("a") == Data([1]))
        try keychain.remove("a")
        try keychain.remove("a")
        #expect(try keychain.read("a") == nil)
    }
}
