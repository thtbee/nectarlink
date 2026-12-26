// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Synchronization
import Testing
@testable import NectarLink

private final class Pocket: SecretStore {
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
    var names: [String] { secrets.withLock { $0.keys.sorted() } }
}

/// What the PCs were told, in order.
private final class PCs: Sendable {
    struct Gone: Error {}
    let calls = Mutex<[String]>([])
    let old = Mutex<Set<String>>([])
    let away = Mutex<Set<String>>([])
    let made = Mutex(0)
    /// Halves they don't take.
    let refused = Mutex<Set<String>>([])

    var core: ShareKeyKeeper.Core {
        .init(
            takes: { pc in self.old.withLock { !$0.contains(pc) } },
            set: { pc, half in
                if self.away.withLock({ $0.contains(pc) }) { throw Gone() }
                if let half, self.refused.withLock({ $0.contains(half) }) { throw NectarlinkError.Denied }
                self.calls.withLock { $0.append("\(pc) \(half ?? "gone")") }
            },
            addresses: { ["10.0.0.\($0.count):1"] },
            makeSecret: { Data([self.made.withLock { $0 += 1; return UInt8($0) }]) },
            publicHalf: { "half\($0[0])" }
        )
    }
}

@MainActor
@Suite("Share keys in the app")
struct ShareKeyKeeperTests {
    private let pocket = Pocket()
    private let pcs = PCs()
    private let defaults = UserDefaults(suiteName: "keeper-\(UUID().uuidString)") ?? .standard
    private let keys: ShareKeys
    private let keeper: ShareKeyKeeper

    init() {
        keys = ShareKeys(store: pocket, settings: defaults)
        keeper = ShareKeyKeeper(keys: keys, defaults: defaults, core: pcs.core)
    }

    private var calls: [String] { pcs.calls.withLock { $0 } }

    @Test func nothingIsMadeBeforeItsTurnedOn() async {
        keeper.connected("a")
        await keeper.settled()
        #expect(!keeper.isOn && calls.isEmpty && pocket.names.isEmpty && keeper.ready.isEmpty)
    }

    @Test func eachPCGetsItsOwnKeyAndTheSameOneAgain() async {
        keeper.turn(on: true, connected: ["a"], paired: ["a", "bb"])
        await keeper.settled()
        keeper.connected("bb")
        keeper.connected("a")
        await keeper.settled()
        #expect(calls.filter { $0.hasPrefix("a ") } == ["a half1", "a half1"])
        #expect(calls.contains("bb half2"))
        #expect(keeper.ready == ["a": ["10.0.0.1:1"], "bb": ["10.0.0.2:1"]])
        // Known again after a restart, without the PC.
        #expect(ShareKeyKeeper(keys: keys, defaults: defaults, core: pcs.core).ready == keeper.ready)
    }

    @Test func switchedOffItsGoneHereAtOnceAndThereAsSoonAsThePCIsBack() async {
        keeper.turn(on: true, connected: ["a", "bb"], paired: ["a", "bb"])
        await keeper.settled()
        pcs.away.withLock { $0 = ["bb"] }
        keeper.turn(on: false, connected: ["a"], paired: ["a", "bb"])
        #expect(pocket.names.isEmpty && keeper.ready.isEmpty && keys.secret(for: "a") == nil)
        await keeper.settled()
        #expect(calls.last == "a gone")
        keeper.connected("bb")
        await keeper.settled()
        #expect(!calls.contains("bb gone"))
        pcs.away.withLock { $0 = [] }
        keeper.connected("bb")
        keeper.connected("a")
        await keeper.settled()
        #expect(calls.filter { $0.hasSuffix("gone") } == ["a gone", "bb gone"], "told once each")
    }

    @Test func onAndOffRightAfterEndsOff() async {
        keeper.turn(on: true, connected: ["a"], paired: ["a"])
        keeper.turn(on: false, connected: ["a"], paired: ["a"])
        await keeper.settled()
        #expect(keeper.ready.isEmpty && pocket.names.isEmpty)
        #expect(calls.last == nil || calls.last == "a gone")
    }

    @Test func aKeyThePCRefusesIsReplacedOnce() async {
        // Left in the keychain by the app that was deleted.
        pocket.secrets.withLock { $0["a"] = Data([9]) }
        pcs.refused.withLock { $0 = ["half9"] }
        keeper.turn(on: true, connected: ["a"], paired: ["a"])
        await keeper.settled()
        #expect(calls == ["a half1"] && keeper.ready["a"] != nil && keys.secret(for: "a") == Data([1]))

        // One that refuses any key isn't asked for ever.
        pcs.refused.withLock { $0 = ["half2", "half3", "half4"] }
        keeper.connected("bb")
        await keeper.settled()
        #expect(keeper.ready["bb"] == nil && pcs.made.withLock { $0 } == 3)
    }

    @Test func anOlderPCGetsNoneAndAnUnpairedOneLosesIt() async {
        pcs.old.withLock { $0 = ["a"] }
        keeper.turn(on: true, connected: ["a", "bb"], paired: ["a", "bb"])
        await keeper.settled()
        #expect(calls == ["bb half1"] && Array(keeper.ready.keys) == ["bb"])
        keeper.unpaired("bb")
        #expect(keeper.ready.isEmpty && pocket.names.isEmpty)
    }
}
