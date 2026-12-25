// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared

/// Which PC accounts this iPhone unlocks, with the sealed key of each. The file is no use
/// without this iPhone's Secure Enclave, and isn't in backups.
final class UnlockRecords: Sendable {
    struct Record: Codable, Equatable, Identifiable, Sendable {
        enum System: String, Codable, Sendable { case windows, linux }

        let id: UUID
        var system: System
        /// The PC's ID.
        var pc: String
        var pcName: String
        /// The account there: Windows' ID for it, or the number of a Linux user.
        var account: String
        var accountName: String
        var key: Data
        /// The faces or fingers the key was made for.
        var biometry: Data?
    }

    private let kept: KeptFile<[Record]>

    init(file: URL) {
        kept = KeptFile(file, empty: [])
    }

    /// Nothing while they can't be read.
    var all: [Record] { kept.value ?? [] }

    /// Throws while they can't be read: that says nothing about whether there's a key.
    func find(_ system: Record.System, pc: String, account: String) throws(KeptFileUnreadable) -> Record? {
        try kept.read().first { $0.system == system && $0.pc == pc && $0.account == account }
    }

    /// Puts `record` in place of an earlier one for the same account. Throws, and keeps the
    /// earlier one, when it can't be written.
    func keep(_ record: Record) throws {
        try kept.change { records in
            records.removeAll { $0.system == record.system && $0.pc == record.pc && $0.account == record.account }
            records.append(record)
        }
    }

    /// Forgets the keys for a PC: those of `account`, or all of them.
    func forget(_ system: Record.System, pc: String, account: String?) throws {
        try kept.change { records in
            records.removeAll { $0.system == system && $0.pc == pc && (account == nil || $0.account == account) }
        }
    }
}
