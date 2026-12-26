// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// "Send straight from the share sheet": the keys the share sheet sends with, one for each PC.
/// They open nothing but that: a PC takes files, texts and links with one, and tells nothing
/// (docs/protocol/send-helper.md). The app makes them and takes them away.
public struct ShareKeys: Sendable {
    /// In the settings the app and its extensions share. Off until the user turns it on.
    public static let switchKey = "share.sends_itself"

    private let store: any SecretStore
    private nonisolated(unsafe) let settings: UserDefaults?

    public init(
        store: any SecretStore = KeychainStore(service: "app.nectarlink.share-key", group: AppGroup.identifier),
        settings: UserDefaults? = UserDefaults(suiteName: AppGroup.identifier)
    ) {
        self.store = store
        self.settings = settings
    }

    public var isOn: Bool { settings?.bool(forKey: Self.switchKey) == true }

    public func turn(on: Bool) { settings?.set(on, forKey: Self.switchKey) }

    /// The secret half for `pc`. Nothing while it's switched off, whatever is still there.
    public func secret(for pc: String) -> Data? {
        guard isOn else { return nil }
        return try? store.read(pc)
    }

    /// The key for `pc`, made with `make` when there's none.
    public func keep(for pc: String, make: () -> Data) throws(SecretStoreError) -> Data {
        if let known = try store.read(pc) { return known }
        let new = make()
        if try store.add(pc, new) { return new }
        // Another start was faster: that one's key is the key.
        return try store.read(pc) ?? new
    }

    public func remove(for pc: String) throws(SecretStoreError) { try store.remove(pc) }
}
