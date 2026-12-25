// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation
import os

/// "Send straight from the share sheet": makes the share sheet's key for each PC, renews it
/// whenever the PC connects, and takes it away when it's switched off or the PC is unpaired.
///
/// A PC forgets a key that wasn't renewed for 30 days, and the share sheet uses none while
/// the switch is off, so nothing is open longer than the user wants, whoever is offline.
@MainActor
@Observable
final class ShareKeyKeeper {
    /// The core's calls about it.
    struct Core: Sendable {
        /// Whether the PC knows such keys. An older one doesn't, and the share sheet works as before.
        var takes: @Sendable (_ pc: String) async throws -> Bool
        /// Gives the PC the public half, or takes the key away with none.
        var set: @Sendable (_ pc: String, _ publicHalf: String?) async throws -> Void
        /// Where the PC is on this network now.
        var addresses: @Sendable (_ pc: String) async -> [String]
        var makeSecret: @Sendable () -> Data
        var publicHalf: @Sendable (Data) throws -> String
    }

    private(set) var isOn: Bool
    /// The PCs the share sheet can send to, and where they are.
    private(set) var ready: [String: [String]] = [:]
    /// Something the extensions read changed.
    @ObservationIgnored var changed: @MainActor () -> Void = {}

    @ObservationIgnored private let keys: ShareKeys
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let core: Core
    /// Calls for one PC go in order: a key switched off right after it was switched on stays off.
    @ObservationIgnored private var last: [String: Task<Void, Never>] = [:]
    private static let owedKey = "share.keys_to_take_back"
    private static let readyKey = "share.keys_ready"
    private static let log = Logger(subsystem: "app.nectarlink", category: "sharekey")

    init(keys: ShareKeys = ShareKeys(), defaults: UserDefaults, core: Core) {
        self.keys = keys
        self.defaults = defaults
        self.core = core
        isOn = keys.isOn
        ready = isOn ? defaults.dictionary(forKey: Self.readyKey) as? [String: [String]] ?? [:] : [:]
    }

    /// The user's switch. `connected` are the PCs that are there now, `paired` all of them.
    func turn(on: Bool, connected: [String], paired: [String]) {
        guard on != isOn else { return }
        isOn = on
        // Before anything else: from here on the share sheet uses none.
        keys.turn(on: on)
        if on {
            owed = []
            connected.forEach(self.connected)
        } else {
            let known = Set(paired).union(ready.keys)
            ready = [:]
            keep()
            owed.formUnion(known)
            for pc in known { delete(pc) }
            connected.forEach(self.connected)
        }
        changed()
    }

    /// A PC connected: its key is renewed, or taken back if that's still owed.
    func connected(_ pc: String) {
        let before = last[pc]
        last[pc] = Task { [weak self] in
            await before?.value
            await self?.settle(pc)
        }
    }

    /// The PC forgets its half by itself, in the same step as the pairing.
    func unpaired(_ pc: String) {
        delete(pc)
        owed.remove(pc)
        ready[pc] = nil
        keep()
        changed()
    }

    private func settle(_ pc: String) async {
        do {
            guard isOn else {
                guard owed.contains(pc) else { return }
                try await core.set(pc, nil)
                if !isOn { owed.remove(pc) }
                return
            }
            guard try await core.takes(pc) else {
                forget(pc)
                return
            }
            // Switched off while the PC answered: the call for that comes next and takes it back there.
            guard isOn else { return }
            do {
                try await give(pc)
            } catch NectarlinkError.Denied {
                // The keychain outlives a deleted app: this key may still be the one of an iPhone
                // the PC knows under another name. A new one is nobody's.
                delete(pc)
                guard isOn else { return }
                try await give(pc)
            }
            let addresses = await core.addresses(pc)
            guard isOn, ready[pc] != addresses else { return }
            ready[pc] = addresses
            keep()
            changed()
        } catch {
            // It's tried again the next time the PC connects. Until then the app sends.
            Self.log.notice("the share sheet's key wasn't settled: \(String(describing: type(of: error)), privacy: .public)")
        }
    }

    private func give(_ pc: String) async throws {
        let secret = try keys.keep(for: pc, make: core.makeSecret)
        try await core.set(pc, core.publicHalf(secret))
    }

    /// The PC went back to a version that doesn't know such keys.
    private func forget(_ pc: String) {
        guard ready[pc] != nil else { return }
        ready[pc] = nil
        delete(pc)
        keep()
        changed()
    }

    private func delete(_ pc: String) {
        do { try keys.remove(for: pc) } catch { Self.log.error("a key of the share sheet couldn't be deleted") }
    }

    private func keep() { defaults.set(ready, forKey: Self.readyKey) }

    /// PCs that weren't there when their key was taken away.
    private var owed: Set<String> {
        get { Set(defaults.stringArray(forKey: Self.owedKey) ?? []) }
        set { defaults.set(newValue.sorted(), forKey: Self.owedKey) }
    }

    #if DEBUG
    /// One that keeps nothing, for previews and UI tests.
    static func preview() -> ShareKeyKeeper {
        let settings = UserDefaults(suiteName: "app.nectarlink.share-preview") ?? .standard
        settings.removeObject(forKey: ShareKeys.switchKey)
        return ShareKeyKeeper(keys: ShareKeys(settings: settings), defaults: settings, core: .init(
            takes: { _ in false }, set: { _, _ in }, addresses: { _ in [] }, makeSecret: { Data() }, publicHalf: { _ in "" }
        ))
    }
    #endif

    /// For tests: waits until what was asked for is done.
    func settled() async {
        for task in last.values { await task.value }
    }
}
