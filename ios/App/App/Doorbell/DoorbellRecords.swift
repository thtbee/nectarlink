// SPDX-License-Identifier: GPL-3.0-or-later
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

    private let file: URL?
    private let keys: any SecretStore
    private(set) var all: [Record]

    init(file: URL?, keys: any SecretStore = KeychainStore(service: DoorbellRecords.service)) {
        self.file = file
        self.keys = keys
        all = file.flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder().decode([Record].self, from: $0) } ?? []
    }

    func of(_ pc: String) -> Record? { all.first { $0.pc == pc } }
    func of(radio: UUID) -> Record? { all.first { $0.radio == radio } }

    /// Nil also while the keychain is locked.
    func key(_ pc: String) -> Data? { try? keys.read(pc) }

    func keep(_ record: Record, key: Data) throws {
        try keys.remove(record.pc)
        _ = try keys.add(record.pc, key)
        do {
            try write(all.filter { $0.pc != record.pc } + [record])
        } catch {
            try? keys.remove(record.pc)
            throw error
        }
    }

    /// False when it couldn't be saved: then nothing may be done with it.
    func change(_ pc: String, _ edit: (inout Record) -> Void) -> Bool {
        guard let at = all.firstIndex(where: { $0.pc == pc }) else { return false }
        var changed = all
        edit(&changed[at])
        guard changed != all else { return true }
        return (try? write(changed)) != nil
    }

    func forget(_ pc: String) {
        // The key first: without it the rest is worth nothing.
        try? keys.remove(pc)
        let left = all.filter { $0.pc != pc }
        if (try? write(left)) == nil { all = left }
    }

    private func write(_ records: [Record]) throws {
        if var file {
            try JSONEncoder().encode(records).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try? file.setResourceValues(values)
        }
        all = records
    }
}
