// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import Synchronization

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

    private let file: URL
    private let records: Mutex<[Record]>

    init(file: URL) {
        self.file = file
        let kept = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode([Record].self, from: $0) }
        records = Mutex(kept ?? [])
    }

    var all: [Record] { records.withLock { $0 } }

    func find(_ system: Record.System, pc: String, account: String) -> Record? {
        records.withLock { $0.first { $0.system == system && $0.pc == pc && $0.account == account } }
    }

    /// Puts `record` in place of an earlier one for the same account. Throws, and keeps the
    /// earlier one, when it can't be written.
    func keep(_ record: Record) throws {
        try change { records in
            records.removeAll { $0.system == record.system && $0.pc == record.pc && $0.account == record.account }
            records.append(record)
        }
    }

    /// Forgets the keys for a PC: those of `account`, or all of them.
    func forget(_ system: Record.System, pc: String, account: String?) throws {
        try change { records in
            records.removeAll { $0.system == system && $0.pc == pc && (account == nil || $0.account == account) }
        }
    }

    private func change(_ edit: (inout [Record]) -> Void) throws {
        try records.withLock { records in
            var changed = records
            edit(&changed)
            guard changed != records else { return }
            try JSONEncoder().encode(changed)
                .write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            records = changed
        }
    }
}
