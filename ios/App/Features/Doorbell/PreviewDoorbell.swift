// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import Foundation
import NectarlinkCore
import NectarlinkShared
import Synchronization

/// The doorbell of a made-up PC: the real one, with a pretend Bluetooth and nothing kept.
@MainActor
enum PreviewDoorbell {
    enum Shows: Sendable {
        case off
        /// Setting it up takes and takes.
        case waits
        /// The PC's Bluetooth is off.
        case noBluetooth
        case on
    }

    static func make(_ shows: Shows, pc: String, name: String) -> Doorbell {
        let doorbell = Doorbell(records: DoorbellRecords(file: nil, keys: Secrets()), radio: Radio(finds: shows != .waits))
        doorbell.surroundings = .init(
            askForKey: { _ in
                if shows == .noBluetooth { throw NectarlinkError.Denied }
                return Data(repeating: 7, count: 32)
            },
            end: { _ in }, visit: { _ in throw NectarlinkError.Declined }, notify: { _, _, _ in }, isOnScreen: { true }
        )
        if shows == .on { Task { try? await doorbell.setUp(pc, name: name) } }
        return doorbell
    }

    private final class Radio: DoorbellRadio {
        var heard: (@MainActor (DoorbellSignal) -> Void)?
        private let finds: Bool

        init(finds: Bool) { self.finds = finds }

        func start() {}

        func choose(pcName: String) async throws(DoorbellTrouble) -> UUID {
            while !finds, (try? await Task.sleep(for: .seconds(60))) != nil {}
            return UUID()
        }

        func connect(_ pc: UUID) { heard?(.ready(pc)) }

        func say(_ hello: Data, to pc: UUID) async -> Bool {
            // The fourth ring of a PC whose key is 32 sevens.
            heard?(.ring(pc, Data([4, 0, 0, 0, 0, 0, 0, 0, 0x13, 0x34, 0x4d, 0x1c, 0x35, 0xd7, 0xcf, 0xfa])))
            return true
        }

        func forget(_ pc: UUID) {}
    }

    private final class Secrets: SecretStore {
        private let items = Mutex<[String: Data]>([:])

        func read(_ name: String) throws(SecretStoreError) -> Data? { items.withLock { $0[name] } }

        func add(_ name: String, _ secret: Data) throws(SecretStoreError) -> Bool {
            items.withLock { items in
                guard items[name] == nil else { return false }
                items[name] = secret
                return true
            }
        }

        func remove(_ name: String) throws(SecretStoreError) { items.withLock { $0[name] = nil } }
    }
}
#endif
