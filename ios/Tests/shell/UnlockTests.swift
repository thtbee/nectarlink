// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation
import LocalAuthentication
import NectarlinkCore
import Security
import Synchronization
import Testing
@testable import NectarLink

/// The Secure Enclave's part with ordinary keys: a simulator has no face to ask.
final class FakeChip: UnlockChip {
    let faces = Mutex<Data?>(Data([1]))

    let keysMade = Box(0)
    /// The key no longer works, or iOS closes its question while it's used.
    let broken = Box(false), closes = Box(false)
    /// What the Secure Enclave answers instead of using a key.
    let answers = Box<NSError?>(nil)
    /// iOS can't even read the key's blob.
    let unreadable = Box(false)

    func biometry() -> Data? { faces.withLock { $0 } }
    func newWrappingKey() throws -> Data {
        keysMade.value += 1
        return P256.KeyAgreement.PrivateKey().rawRepresentation
    }

    func wrap(_ secret: Data, for account: Data, with key: Data) throws -> Data {
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: key)
        var sender = try HPKE.Sender(recipientKey: key.publicKey, ciphersuite: .P256_SHA256_AES_GCM_256, info: account)
        let sealed = try sender.seal(secret)
        return Data([1]) + sender.encapsulatedKey + sealed
    }

    func unwrap(_ wrapped: Data, for account: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        if let error = answers.value { throw error }
        let key = try P256.KeyAgreement.PrivateKey(rawRepresentation: key)
        var recipient = try HPKE.Recipient(
            privateKey: key, ciphersuite: .P256_SHA256_AES_GCM_256, info: account, encapsulatedKey: Data(wrapped.dropFirst().prefix(65))
        )
        return try recipient.open(Data(wrapped.dropFirst(66)))
    }

    func newSigningKey() throws -> Data {
        keysMade.value += 1
        return P256.Signing.PrivateKey().rawRepresentation
    }
    func publicKey(of key: Data) throws -> Data {
        if unreadable.value { throw CocoaError(.coderInvalidValue) }
        return try P256.Signing.PrivateKey(rawRepresentation: key).publicKey.x963Representation
    }
    func sign(_ message: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        if closes.value { throw LAError(.systemCancel) }
        if let error = answers.value { throw error }
        if broken.value { throw CocoaError(.coderInvalidValue) }
        return try P256.Signing.PrivateKey(rawRepresentation: key).signature(for: message).derRepresentation
    }
}

@Suite("Unlock", .serialized)
struct UnlockTests {
    let chip = FakeChip()
    let desk: UnlockDesk
    let file: URL
    let keys: UnlockKeys
    let secret = Data(repeating: 7, count: 32)
    /// Each time Face ID was asked, and what it answers when that isn't a yes.
    let faceAsked = Box(0)
    let faceFails = Box<LAError.Code?>(nil)
    /// What the user was told about lost keys.
    let told = Box<[UnlockDesk.Loss]>([])

    init() async throws {
        let desk = await UnlockDesk()
        self.desk = desk
        file = try temporaryFolder().appending(path: "keys.json")
        var prompter = UnlockPrompter(desk: desk)
        let faceAsked = faceAsked, faceFails = faceFails, told = told
        prompter.evaluate = { _ in
            faceAsked.value += 1
            if let code = faceFails.value { throw LAError(code) }
            return UnlockApproval(context: LAContext())
        }
        keys = UnlockKeys(chip: chip, records: UnlockRecords(file: file), prompter: prompter)
        await MainActor.run { desk.keyGone = { _, loss in told.value.append(loss) } }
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
        #expect(try UnlockRecords(file: file).find(.windows, pc: "pc", account: "S-1") != nil)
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

    private func enrollLinux() async throws -> Data {
        let keys = keys
        return try await answering(.yes) {
            try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1000, accountName: "alex", within: .seconds(60), isCancelled: { false })
        }
    }

    /// Runs `work` as the core does, with nobody answering a question.
    private func alone<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            Thread.detachNewThread { continuation.resume(with: Result { try work() }) }
        }
    }

    /// The lead's rule: gone is gone. No new key, no question, no Face ID, and the user hears it.
    @Test func afterFaceIDChangedBothSystemsHearThatTheKeyIsGone() async throws {
        let wrapped = try await enroll()
        _ = try await enrollLinux()
        #expect(chip.keysMade.value == 2)
        faceAsked.value = 0
        chip.faces.withLock { $0 = Data([2]) }
        let keys = keys
        await #expect(throws: UnlockRefusal.KeyGone) {
            try await alone { try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped) }
        }
        await #expect(throws: UnlockRefusal.KeyGone) {
            try await alone { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        #expect(chip.keysMade.value == 2)
        #expect(faceAsked.value == 0)
        #expect(keys.records.all.isEmpty)
        try await eventually { told.value == [.changed, .changed] }
        // Asked once more it's still gone: nothing was made on the quiet.
        await #expect(throws: UnlockRefusal.KeyGone) {
            try await alone { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        #expect(chip.keysMade.value == 2)
    }

    /// Tapped here, the PC's request goes straight to Face ID, once. Cancelling it is a no.
    @Test func anUnlockStartedHereAsksFaceIDOnceAndCancellingRefuses() async throws {
        _ = try await enrollLinux()
        let keys = keys, challenge = Data("challenge".utf8)
        faceAsked.value = 0
        faceFails.value = .userCancel
        await desk.expect("pc")
        await #expect(throws: UnlockRefusal.Declined) {
            try await alone { try keys.signLinux(pc: "pc", uid: 1000, transcript: challenge, isCancelled: { false }) }
        }
        #expect(faceAsked.value == 1)
        #expect(await desk.question == nil)
        #expect(told.value.isEmpty)

        // The tap is used up: the PC's next request has to ask first.
        faceFails.value = nil
        let signature = try await answering(.yes) {
            try keys.signLinux(pc: "pc", uid: 1000, transcript: challenge, isCancelled: { false })
        }
        #expect(!signature.isEmpty)
        #expect(faceAsked.value == 2)
    }

    @Test func aTapThePCRefusedStandsForNothing() async throws {
        _ = try await enrollLinux()
        await desk.expect("pc")
        await desk.expectNothing("pc")
        faceAsked.value = 0
        let keys = keys
        await #expect(throws: UnlockRefusal.Declined) {
            try await answering(.no) { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        #expect(faceAsked.value == 0)
    }

    /// A key that fails although the owner said yes is thrown away, so setting up again makes a good one.
    @Test func aBrokenKeyIsNeverUsedAgain() async throws {
        let first = try await enrollLinux()
        chip.broken.value = true
        let keys = keys
        await #expect(throws: UnlockRefusal.KeyGone) {
            try await answering(.yes) { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        chip.broken.value = false
        try await eventually { told.value == [.missing] }
        #expect(try await enrollLinux() != first)
    }

    /// iOS closing its own question while the key is used says nothing about the key.
    @Test func aClosedQuestionNeverCostsTheKey() async throws {
        _ = try await enrollLinux()
        chip.closes.value = true
        let keys = keys
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await answering(.yes) { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        #expect(keys.records.all.count == 1)
    }

    private func status(_ code: OSStatus, under: NSError? = nil) -> NSError {
        NSError(domain: NSOSStatusErrorDomain, code: Int(code), userInfo: under.map { [NSUnderlyingErrorKey: $0] } ?? [:])
    }

    /// The iPhone was locked between Face ID and the key: the key is as good as before.
    @Test func aMomentThatPassesNeverCostsAKey() async throws {
        let wrapped = try await enroll()
        let point = try await enrollLinux()
        let keys = keys, secret = secret
        let outer = NSError(domain: "CryptoTokenKit", code: -3, userInfo: [NSUnderlyingErrorKey: status(errSecInteractionNotAllowed)])
        for error in [status(errSecInteractionNotAllowed), status(errSecUserCanceled), outer] {
            chip.answers.value = error
            await #expect(throws: UnlockRefusal.Dismissed) {
                try await answering(.yes) {
                    try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
                }
            }
            await #expect(throws: UnlockRefusal.Dismissed) {
                try await answering(.yes) { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
            }
            // The same while setting up again: "try again", and what was there stays.
            await #expect(throws: UnlockRefusal.Dismissed) { _ = try await enrollLinux() }
            await #expect(throws: UnlockRefusal.Dismissed) { _ = try await enroll() }
        }
        #expect(keys.records.all.count == 2 && told.value.isEmpty)
        chip.answers.value = nil
        let opened = try await answering(.yes) {
            try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
        }
        #expect(opened == secret)
        #expect(try await enrollLinux() == point)
    }

    /// It may be how a key that's gone answers: the owner has to hear of it, not try for ever.
    @Test func aFailedCheckAndOtherCodesStillMeanTheKeyIsGone() async throws {
        let keys = keys
        for error in [status(errSecAuthFailed), NSError(domain: "elsewhere", code: Int(errSecInteractionNotAllowed))] {
            _ = try await enrollLinux()
            told.value = []
            chip.answers.value = error
            await #expect(throws: UnlockRefusal.KeyGone) {
                try await answering(.yes) { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
            }
            #expect(keys.records.all.isEmpty)
            try await eventually { told.value == [.missing] }
            chip.answers.value = nil
        }
    }

    /// Setting up again used to offer the same broken key each time.
    @Test func settingUpAgainGetsPastABrokenKey() async throws {
        let keys = keys
        let first = try await enrollLinux()
        chip.broken.value = true
        await #expect(throws: UnlockRefusal.Unsupported) { _ = try await enrollLinux() }
        #expect(keys.records.all.isEmpty)
        chip.broken.value = false
        let second = try await enrollLinux()
        #expect(second != first)

        // One that can't even be read fails before anybody is asked.
        chip.unreadable.value = true
        faceAsked.value = 0
        await #expect(throws: UnlockRefusal.Unsupported) {
            try await alone {
                try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1000, accountName: "alex", within: .seconds(5), isCancelled: { false })
            }
        }
        #expect(faceAsked.value == 0 && keys.records.all.isEmpty)
        chip.unreadable.value = false
        #expect(try await enrollLinux() != second)
    }

    /// A no while setting up again says nothing about the key either.
    @Test func aNoWhileSettingUpAgainKeepsTheKey() async throws {
        let keys = keys
        _ = try await enrollLinux()
        let before = keys.records.all
        await #expect(throws: UnlockRefusal.Declined) {
            try await answering(.no) {
                try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1000, accountName: "alex", within: .seconds(60), isCancelled: { false })
            }
        }
        #expect(keys.records.all == before)
    }

    /// Only Face ID or Touch ID: the iPhone's code never opens a PC.
    @Test func withoutBiometricsNothingIsMade() async throws {
        chip.faces.withLock { $0 = nil }
        let keys = keys, secret = secret
        await #expect(throws: UnlockRefusal.Unsupported) {
            try await alone { try keys.wrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", secret: secret) }
        }
        await #expect(throws: UnlockRefusal.Unsupported) {
            try await alone { try keys.enrollLinux(pc: "pc", pcName: "Laptop", uid: 1, accountName: "alex", within: .seconds(5), isCancelled: { false }) }
        }
        #expect(chip.keysMade.value == 0)
        #expect(faceAsked.value == 0)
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

    /// Before the first unlock after a restart, or with a damaged file. A folder in the file's place
    /// is one that's there and can't be read.
    private func shut(_ keys: URL) throws -> URL {
        let away = keys.deletingLastPathComponent().appending(path: "away.json")
        try FileManager.default.moveItem(at: keys, to: away)
        try FileManager.default.createDirectory(at: keys, withIntermediateDirectories: false)
        return away
    }

    private func fresh() -> UnlockKeys { UnlockKeys(chip: chip, records: UnlockRecords(file: file), prompter: keys.prompter) }

    @Test func keysThatCantBeReadYetArentMissingAndNeverWrittenOver() async throws {
        let wrapped = try await enroll(), secret = secret
        let away = try shut(file)
        faceAsked.value = 0
        let keys = fresh()
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await alone { try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped) }
        }
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await alone { try keys.signLinux(pc: "pc", uid: 1000, transcript: Data([1]), isCancelled: { false }) }
        }
        // Setting up another PC would have written a list with only that one.
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await alone { try keys.wrap(pc: "new", pcName: "New PC", account: "S-9", accountName: "Alex", secret: secret) }
        }
        await #expect(throws: UnlockRefusal.Dismissed) {
            try await alone {
                try keys.enrollLinux(pc: "new", pcName: "New PC", uid: 1, accountName: "alex", within: .seconds(5), isCancelled: { false })
            }
        }
        keys.forget(.windows, pc: "other", account: nil)
        #expect(faceAsked.value == 0 && told.value.isEmpty && keys.records.all.isEmpty)

        // Unlocked: the same process finds what was there.
        try FileManager.default.removeItem(at: file)
        try FileManager.default.moveItem(at: away, to: file)
        let opened = try await answering(.yes) {
            try keys.unwrap(pc: "pc", pcName: "Studio PC", account: "S-1", accountName: "Alex", wrapped: wrapped)
        }
        #expect(opened == secret)
        _ = try await answering(.yes) {
            try keys.wrap(pc: "new", pcName: "New PC", account: "S-9", accountName: "Alex", secret: secret)
        }
        #expect(Set(UnlockRecords(file: file).all.map(\.pc)) == ["pc", "new"])
    }

    @Test func aFingerprintIsWrittenInGroups() {
        let text = UnlockKeys.fingerprint(of: Data())
        #expect(text == "e3b0c442 98fc1c14 9afbf4c8 996fb924 27ae41e4 649b934c a495991b 7852b855")
    }
}
