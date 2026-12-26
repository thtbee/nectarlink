// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Synchronization
import Testing
@testable import NectarlinkShared

private final class MemoryStore: SecretStore {
    let secrets = Mutex<[String: Data]>([:])
    func read(_ name: String) throws(SecretStoreError) -> Data? { secrets.withLock { $0[name] } }
    func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool {
        secrets.withLock { secrets in
            guard secrets[name] == nil else { return false }
            secrets[name] = secret
            return true
        }
    }
    func remove(_ name: String) throws(SecretStoreError) { secrets.withLock { $0[name] = nil } }
}

@Suite struct ShareKeysTests {
    @Test func offUntilTurnedOnAndGoneWhenTakenAway() throws {
        let keys = ShareKeys(store: MemoryStore(), settings: UserDefaults(suiteName: "share-keys-\(UUID().uuidString)"))
        #expect(!keys.isOn)
        let made = try keys.keep(for: "pc") { Data([1]) }
        #expect(made == Data([1]))
        // Made, but nobody may use it yet.
        #expect(keys.secret(for: "pc") == nil)
        keys.turn(on: true)
        #expect(keys.secret(for: "pc") == Data([1]) && keys.secret(for: "other") == nil)
        #expect(try keys.keep(for: "pc") { Data([2]) } == Data([1]), "one key for each PC")
        keys.turn(on: false)
        #expect(keys.secret(for: "pc") == nil)
        keys.turn(on: true)
        try keys.remove(for: "pc")
        #expect(keys.secret(for: "pc") == nil)
    }

    @Test func anOlderSnapshotHasNoAddresses() throws {
        let old = Data(#"{"id":"a","name":"PC","os":"windows","link":"offline","can_wake":false,"deck":[]}"#.utf8)
        #expect(try JSONDecoder().decode(Snapshot.PC.self, from: old).addresses == nil)
        let new = Snapshot.PC(id: "a", name: "PC", os: "windows", link: .offline, addresses: ["192.168.1.5:41641"])
        #expect(try JSONDecoder().decode(Snapshot.PC.self, from: JSONEncoder().encode(new)) == new)
    }
}
