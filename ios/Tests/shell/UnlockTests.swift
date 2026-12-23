// SPDX-License-Identifier: GPL-3.0-or-later
import CryptoKit
import Foundation
import LocalAuthentication
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// The Secure Enclave's part with ordinary keys: a simulator has no face to ask.
final class FakeChip: UnlockChip {
    let faces = Mutex<Data?>(Data([1]))

    func biometry() -> Data? { faces.withLock { $0 } }
    func newWrappingKey() throws -> Data { P256.KeyAgreement.PrivateKey().rawRepresentation }

    func wrap(_ secret: Data, for account: Data, with key: Data) throws -> Data {
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: key)
        var sender = try HPKE.Sender(recipientKey: key.publicKey, ciphersuite: .P256_SHA256_AES_GCM_256, info: account)
        let sealed = try sender.seal(secret)
        return Data([1]) + sender.encapsulatedKey + sealed
    }

    func unwrap(_ wrapped: Data, for account: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: key)
        var recipient = try HPKE.Recipient(
            privateKey: key, ciphersuite: .P256_SHA256_AES_GCM_256, info: account, encapsulatedKey: Data(wrapped.dropFirst().prefix(65))
        )
        return try recipient.open(Data(wrapped.dropFirst(66)))
    }

    func newSigningKey() throws -> Data { P256.Signing.PrivateKey().rawRepresentation }
    func publicKey(of key: Data) throws -> Data { try P256.Signing.PrivateKey(rawRepresentation: key).publicKey.x963Representation }
    func sign(_ message: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        try P256.Signing.PrivateKey(rawRepresentation: key).signature(for: message).derRepresentation
    }
}

@Suite("Unlock", .serialized)
struct UnlockTests {
    let chip = FakeChip()
    let desk: UnlockDesk
    let file: URL
    let keys: UnlockKeys
    let secret = Data(repeating: 7, count: 32)

    init() async throws {
        let desk = await UnlockDesk()
        self.desk = desk
        file = try temporaryFolder().appending(path: "keys.json")
        var prompter = UnlockPrompter(desk: desk)
        prompter.evaluate = { _ in UnlockApproval(context: LAContext()) }
        keys = UnlockKeys(chip: chip, records: UnlockRecords(file: file), prompter: prompter)
    }

    /// Runs `work` as the core does, on a thread of its own, while the owner answers.
    private func answering<T: Sendable>(_ answer: UnlockDesk.Answer, _ work: @escaping @Sendable () throws -> T) async throws -> T {
        let result = Task.detached { try await withCheckedThrowingContinuation { continuation in
            Thread.detachNewThread { continuation.resume(with: Result { try work() }) }
        } }
        try await eventually { desk.question != nil }
        if let question = await desk.question { await desk.answer(question.id, answer) }
        return try await result.value
    }

    private func enroll() async throws -> Data {
        let keys = keys, secret = secret
        return try await answering(.yes) {
            try keys.wrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", secret: secret)
        }
    }

    @Test func aWindowsPCsKeyGoesInAndComesOut() async throws {
        let wrapped = try await enroll()
        #expect(wrapped.count == 114)
        let keys = keys
        let opened = try await answering(.yes) {
            try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
        }
        #expect(opened == secret)
        // Kept across a restart of the app.
        #expect(UnlockRecords(file: file).find(.windows, pc: "pc", account: "S-1") != nil)
    }

    @Test func aNoKeepsWhatWasThere() async throws {
        _ = try await enroll()
        let before = keys.records.all
        let keys = keys, secret = secret
        await #expect(throws: UnlockRefusal.Declined) {
            try await answering(.no) {
                try keys.wrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", secret: secret)
            }
        }
        #expect(keys.records.all == before)
    }

    @Test func aQuestionThatOnlyClosedIsNoRefusal() async throws {
        let wrapped = try await enroll(), keys = keys
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await answering(.closed) {
                try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
            }
        }
    }

    @Test func anotherFaceMeansTheKeyIsGone() async throws {
        let wrapped = try await enroll()
        chip.faces.withLock { $0 = Data([2]) }
        #expect(throws: UnlockRefusal.KeyGone) {
            try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
        }
        #expect(keys.records.all.isEmpty)
        chip.faces.withLock { $0 = nil }
        #expect(throws: UnlockRefusal.Unsupported) {
            try keys.wrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", secret: secret)
        }
    }

    @Test func aChangedCopyOnThePCDoesNotOpen() async throws {
        var wrapped = try await enroll()
        wrapped[wrapped.count - 1] ^= 1
        let changed = wrapped, keys = keys
        await #expect(throws: UnlockRefusal.KeyGone) {
            try await answering(.yes) {
                try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: changed)
            }
        }
    }

    @Test func aLinuxPCChecksTheSignature() async throws {
        let keys = keys
        let point = try await answering(.yes) {
            try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1000, accountName: "alex", within: .seconds(60), isCancelled: { false })
        }
        #expect(point.count == 65)
        try await eventually { desk.comparison != nil }
        #expect(await desk.comparison?.fingerprint == UnlockKeys.fingerprint(of: point))
        let challenge = Data("challenge".utf8)
        let signature = try await answering(.yes) {
            try keys.signLinux(pc: "pc", uid: 1000, transcript: challenge, isCancelled: { false })
        }
        let key = try P256.Signing.PublicKey(x963Representation: point)
        #expect(key.isValidSignature(try .init(derRepresentation: signature), for: challenge))
        // Set up once more with the same face: the same key.
        let again = try await answering(.yes) {
            try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1000, accountName: "alex", within: .seconds(60), isCancelled: { false })
        }
        #expect(again == point)
    }

    @Test func aRequestThePCTookBackEnds() async throws {
        let keys = keys, cancelled = Box(false)
        await #expect(throws: UnlockRefusal.Declined) {
            let work = Task.detached {
                try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1, accountName: "alex", within: .seconds(60), isCancelled: { cancelled.value })
            }
            try await eventually { desk.question != nil }
            cancelled.value = true
            _ = try await work.value
        }
        try await eventually { desk.question == nil }
    }

    @Test func forgettingIsPerAccountOrWhole() async throws {
        _ = try await enroll()
        keys.forget(.linux, pc: "pc", account: nil)
        keys.forget(.windows, pc: "pc", account: "S-2")
        #expect(keys.records.all.count == 1)
        keys.forget(.windows, pc: "pc", account: nil)
        #expect(UnlockRecords(file: file).all.isEmpty)
    }

    @Test func onlyTheOwnersNoCountsAsOne() {
        let codes: [(LAError.Code, UnlockRefusal)] = [
            (.userCancel, .Declined), (.authenticationFailed, .Declined), (.systemCancel, .Dismissed),
            (.appCancel, .Dismissed), (.biometryNotEnrolled, .Unsupported),
        ]
        for (code, refusal) in codes { #expect(UnlockPrompter.refusal(LAError(code)) == refusal) }
    }

    @Test func aFingerprintIsWrittenInGroups() {
        let text = UnlockKeys.fingerprint(of: Data())
        #expect(text == "e3b0c442 98fc1c14 9afbf4c8 996fb924 27ae41e4 649b934c a495991b 7852b855")
    }
}
