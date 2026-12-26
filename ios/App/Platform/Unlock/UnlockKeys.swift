// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation
import LocalAuthentication
import NectarlinkCore
import NectarlinkShared
import os
import Security

/// Unlocks PCs for their owner: keeps one key per PC and account, and uses it after a yes.
/// Its calls block until the owner answered.
struct UnlockKeys: Sendable {
    /// Inside the core's own 90 and 30 seconds.
    static let enrollLimit = Duration.seconds(85)
    static let unlockLimit = Duration.seconds(28)
    private static let enrollmentProof = Data("nectarlink/linux-unlock/enrollment/v1\0".utf8)

    private static let log = Logger(subsystem: "app.nectarlink", category: "unlock")

    let chip: any UnlockChip
    let records: UnlockRecords
    let prompter: UnlockPrompter

    // MARK: Windows: wraps the key the PC sealed its password with

    func wrap(pc: String, pcName: String, account: String, accountName: String, secret: Data) throws -> Data {
        try refusing {
            guard let biometry = chip.biometry() else { throw UnlockRefusal.Unsupported }
            // Before the owner is asked: a new key can only be kept beside the others.
            _ = try records.find(.windows, pc: pc, account: account)
            let key = try chip.newWrappingKey()
            let approval = try prompter.approve(
                .init(.enroll, pc: pc, pcName: pcName, accountName: accountName), within: Self.enrollLimit
            )
            let context = Self.context(pc, account)
            let wrapped = try chip.wrap(secret, for: context, with: key)
            // Opened once now, so a key that doesn't work is found here and not at a locked PC.
            guard try chip.unwrap(wrapped, for: context, with: key, approval) == secret else { throw UnlockRefusal.Unsupported }
            try records.keep(.init(
                id: UUID(), system: .windows, pc: pc, pcName: pcName, account: account, accountName: accountName,
                key: key, biometry: biometry
            ))
            return wrapped
        }
    }

    func unwrap(pc: String, pcName: String, account: String, accountName: String, wrapped: Data) throws -> Data {
        try refusing {
            let record = try usable(.windows, pc: pc, pcName: pcName, account: account)
            let approval = try prompter.approve(
                .init(.unlock, pc: pc, pcName: pcName, accountName: accountName), within: Self.unlockLimit
            )
            do {
                return try chip.unwrap(wrapped, for: Self.context(pc, account), with: record.key, approval)
            } catch {
                throw gone(record, error)
            }
        }
    }

    // MARK: Linux: signs the PC's challenge

    func enrollLinux(
        pc: String, pcName: String, uid: UInt32, accountName: String, within limit: Duration, isCancelled: @Sendable () -> Bool
    ) throws -> Data {
        try refusing {
            guard let biometry = chip.biometry() else { throw UnlockRefusal.Unsupported }
            let before = try records.find(.linux, pc: pc, account: String(uid))
            // Set up again with the same face: the PC gets the key it had.
            let kept = before.flatMap { $0.biometry == biometry ? $0 : nil }
            let key = try kept?.key ?? chip.newSigningKey()
            let point = try trying(kept) { try chip.publicKey(of: key) }
            let approval = try prompter.approve(
                .init(.enroll, pc: pc, pcName: pcName, accountName: accountName),
                within: min(limit, Self.enrollLimit), isCancelled: isCancelled
            )
            // A separate signature first, so a key that doesn't work never counts as set up.
            _ = try trying(kept) { try chip.sign(Self.enrollmentProof, with: key, approval) }
            guard !isCancelled() else { throw UnlockRefusal.Declined }
            try records.keep(.init(
                id: UUID(), system: .linux, pc: pc, pcName: pcName, account: String(uid), accountName: accountName,
                key: key, biometry: biometry
            ))
            let fingerprint = Self.fingerprint(of: point)
            Task { @MainActor in
                prompter.desk.comparison = UnlockComparison(pcName: pcName, accountName: accountName, fingerprint: fingerprint)
            }
            return point
        }
    }

    func signLinux(pc: String, uid: UInt32, transcript: Data, isCancelled: @Sendable () -> Bool) throws -> Data {
        try refusing {
            let record = try usable(.linux, pc: pc, pcName: nil, account: String(uid))
            let approval = try prompter.approve(
                .init(.unlock, pc: pc, pcName: record.pcName, accountName: record.accountName),
                within: Self.unlockLimit, isCancelled: isCancelled
            )
            let signature: Data
            do {
                signature = try chip.sign(transcript, with: record.key, approval)
            } catch {
                throw gone(record, error)
            }
            guard !isCancelled() else { throw UnlockRefusal.Declined }
            return signature
        }
    }

    func forget(_ system: UnlockRecords.Record.System, pc: String, account: String?) {
        try? records.forget(system, pc: pc, account: account)
    }

    // MARK: -

    /// The key for an account. One made for other faces or fingers is gone: iOS destroyed it.
    /// Never makes a new one in its place: that takes the owner, starting on the PC.
    private func usable(
        _ system: UnlockRecords.Record.System, pc: String, pcName: String?, account: String
    ) throws -> UnlockRecords.Record {
        guard let record = try records.find(system, pc: pc, account: account) else {
            if let pcName { say(gone: pcName, .missing) }
            throw UnlockRefusal.KeyGone
        }
        guard let biometry = chip.biometry() else { throw UnlockRefusal.Unsupported }
        guard record.biometry == biometry else {
            forget(system, pc: pc, account: account)
            say(gone: record.pcName, .changed)
            throw UnlockRefusal.KeyGone
        }
        return record
    }

    /// Uses the key of `kept` to set an account up again. If the key is no good, it's forgotten,
    /// so that the next try makes a new one.
    private func trying<T>(_ kept: UnlockRecords.Record?, _ work: () throws -> T) throws -> T {
        do {
            return try work()
        } catch {
            if let kept, !Self.passes(error) { forget(kept.system, pc: kept.pc, account: kept.account) }
            throw error
        }
    }

    /// Whether `error` is about the moment and not about the key: iOS closed its question, the
    /// iPhone was locked right after it, or the list of keys can't be read yet.
    static func passes(_ error: any Error) -> Bool {
        if error is LAError || error is KeptFileUnreadable { return true }
        // `errSecAuthFailed` isn't here: a key that's gone may answer with it.
        let moments = [errSecInteractionNotAllowed, errSecUserCanceled].map { Int($0) }
        var next: NSError? = error as NSError
        while let error = next {
            // Which one it is when the iPhone is locked right after Face ID, only an iPhone can show.
            log.notice("a key didn't work: \(error.domain, privacy: .public) \(error.code)")
            if error.domain == NSOSStatusErrorDomain, moments.contains(error.code) { return true }
            next = error.userInfo[NSUnderlyingErrorKey] as? NSError
        }
        return false
    }

    /// The owner said yes and the key still didn't work. When that was only the moment, it can be
    /// tried again. Otherwise the key is no good, and is never offered again.
    private func gone(_ record: UnlockRecords.Record, _ error: any Error) -> UnlockRefusal {
        if Self.passes(error) { return UnlockPrompter.refusal(error) }
        forget(record.system, pc: record.pc, account: record.account)
        say(gone: record.pcName, .missing)
        return .KeyGone
    }

    private func say(gone pcName: String, _ loss: UnlockDesk.Loss) {
        Task { @MainActor in prompter.desk.keyGone?(pcName, loss) }
    }

    /// Ties a wrapped key to its PC and account.
    private static func context(_ pc: String, _ account: String) -> Data {
        Data("nectarlink/ios-unlock/v1\0\(pc)\0\(account)".utf8)
    }

    /// The SHA-256 of the key in groups of eight, as the PC writes it.
    static func fingerprint(of point: Data) -> String {
        let hex = Array(Data(SHA256.hash(data: point)).hex)
        return stride(from: 0, to: hex.count, by: 8).map { String(hex[$0..<min($0 + 8, hex.count)]) }.joined(separator: " ")
    }

    /// The core takes only its own reasons.
    private func refusing<T>(_ work: () throws -> T) throws -> T {
        do {
            return try work()
        } catch let refusal as UnlockRefusal {
            throw refusal
        } catch {
            throw Self.passes(error) ? UnlockPrompter.refusal(error) : .Unsupported
        }
    }
}
