// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CryptoKit
import Foundation
import LocalAuthentication
import NectarlinkCore
import Security

/// A yes from the owner's face or finger. The keys below take it for every use.
struct UnlockApproval: @unchecked Sendable {
    /// Used by one request at a time, on the thread that waited for it.
    let context: LAContext
}

/// The iPhone's half of unlocking a PC (docs/adr/0009-unlock-with-phone.md): keys that
/// never leave the Secure Enclave. A key comes out of here only as a sealed blob that's
/// worth nothing on another iPhone.
protocol UnlockChip: Sendable {
    /// Which faces or fingers the iPhone knows now, as a fingerprint of them. Nil when it
    /// has none or can't use them.
    func biometry() -> Data?
    func newWrappingKey() throws -> Data
    func wrap(_ secret: Data, for account: Data, with key: Data) throws -> Data
    func unwrap(_ wrapped: Data, for account: Data, with key: Data, _ approval: UnlockApproval) throws -> Data
    func newSigningKey() throws -> Data
    /// The uncompressed point: 65 bytes.
    func publicKey(of key: Data) throws -> Data
    /// A DER signature over the SHA-256 of `message`.
    func sign(_ message: Data, with key: Data, _ approval: UnlockApproval) throws -> Data
}

/// The real one. Every use of a key needs Face ID or Touch ID, and iOS destroys the key
/// when a face or finger is added.
struct SecureEnclaveChip: UnlockChip {
    /// How a wrapped key starts. Then the sender's point (65 bytes), the ciphertext, the tag.
    static let format: UInt8 = 1
    static let pointSize = 65
    private static let suite = HPKE.Ciphersuite.P256_SHA256_AES_GCM_256

    func biometry() -> Data? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return nil }
        return context.domainState.biometry.stateHash
    }

    func newWrappingKey() throws -> Data {
        try SecureEnclave.P256.KeyAgreement.PrivateKey(accessControl: Self.access()).dataRepresentation
    }

    func wrap(_ secret: Data, for account: Data, with key: Data) throws -> Data {
        let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(dataRepresentation: key)
        var sender = try HPKE.Sender(recipientKey: key.publicKey, ciphersuite: Self.suite, info: account)
        let sealed = try sender.seal(secret)
        return Data([Self.format]) + sender.encapsulatedKey + sealed
    }

    func unwrap(_ wrapped: Data, for account: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        let wrapped = Data(wrapped)
        guard wrapped.first == Self.format, wrapped.count > 1 + Self.pointSize else { throw UnlockRefusal.KeyGone }
        let key = try SecureEnclave.P256.KeyAgreement.PrivateKey(dataRepresentation: key, authenticationContext: approval.context)
        let point = wrapped.dropFirst().prefix(Self.pointSize)
        var recipient = try HPKE.Recipient(privateKey: key, ciphersuite: Self.suite, info: account, encapsulatedKey: Data(point))
        return try recipient.open(Data(wrapped.dropFirst(1 + Self.pointSize)))
    }

    func newSigningKey() throws -> Data {
        try SecureEnclave.P256.Signing.PrivateKey(accessControl: Self.access()).dataRepresentation
    }

    func publicKey(of key: Data) throws -> Data {
        try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: key).publicKey.x963Representation
    }

    func sign(_ message: Data, with key: Data, _ approval: UnlockApproval) throws -> Data {
        try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: key, authenticationContext: approval.context)
            .signature(for: message).derRepresentation
    }

    private static func access() throws -> SecAccessControl {
        guard SecureEnclave.isAvailable else { throw UnlockRefusal.Unsupported }
        var error: Unmanaged<CFError>?
        let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage, .biometryCurrentSet], &error
        )
        guard let access else {
            error?.release()
            throw UnlockRefusal.Unsupported
        }
        return access
    }
}
