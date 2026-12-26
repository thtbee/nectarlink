// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared

/// The PCs whose doorbell is set up. The keys are in the keychain, on this iPhone only; the
/// rest is in a file that isn't in backups.
@MainActor
final class DoorbellRecords {
    struct Record: Codable, Equatable, Sendable {
        /// The PC's ID.
        let pc: String
        /// What iOS calls it over Bluetooth.
        let radio: UUID
        var pcName: String
        /// The counters of the last ring taken and the last hello made. Saved before anything
        /// is done with them, so none counts twice.
        var ring: UInt64 = 0
        var hello: UInt64 = 0
        /// What the user was last told waits there, so an hour later it isn't said again.
        var told: String?
    }

    static let service = "app.nectarlink.doorbell"

    private let file: KeptFile<[Record]>
    private let keys: any SecretStore

    init(file: URL?, keys: any SecretStore = KeychainStore(service: DoorbellRecords.service)) {
        self.file = KeptFile(file, empty: [])
        self.keys = keys
    }

    /// False while nobody knows what's in it: the iPhone wasn't unlocked since it restarted, say.
    /// `all` is empty then, and nothing can be changed.
    var isReadable: Bool { file.value != nil }
    var all: [Record] { file.value ?? [] }

    func of(_ pc: String) -> Record? { all.first { $0.pc == pc } }
    func of(radio: UUID) -> Record? { all.first { $0.radio == radio } }

    /// Nil also while the keychain is locked.
    func key(_ pc: String) -> Data? { try? keys.read(pc) }

    func keep(_ record: Record, key: Data) throws {
        // Before the key of one that may be there already is touched.
        _ = try file.read()
        try keys.remove(record.pc)
        _ = try keys.add(record.pc, key)
        do {
            try file.change { $0 = $0.filter { $0.pc != record.pc } + [record] }
        } catch {
            try? keys.remove(record.pc)
            throw error
        }
    }

    /// False when it couldn't be saved: then nothing may be done with it.
    func change(_ pc: String, _ edit: (inout Record) -> Void) -> Bool {
        let changed = try? file.change { records in
            guard let at = records.firstIndex(where: { $0.pc == pc }) else { return false }
            edit(&records[at])
            return true
        }
        return changed ?? false
    }

    func forget(_ pc: String) {
        // The key first: without it the rest is worth nothing, and `sweep` takes it out later
        // when that isn't possible now.
        try? keys.remove(pc)
        try? file.change { $0.removeAll { $0.pc == pc } }
    }

    /// Takes out those whose key is gone. One that can't be read now isn't gone.
    func sweep() {
        for record in all {
            do {
                if try keys.read(record.pc) == nil { forget(record.pc) }
            } catch {}
        }
    }
}
