// SPDX-License-Identifier: GPL-3.0-or-later
import CryptoKit
import NectarlinkCore
import Security
import SwiftUI

/// Starts the core and says so: the least an app can be with it.
@main
struct NectarLinkApp: App {
    @State private var core = CoreState.starting

    var body: some Scene {
        WindowGroup {
            Text(core.text)
                .padding()
                .accessibilityIdentifier("core.state")
                .task { core = await Task.detached { CoreState.start() }.value }
        }
    }
}

enum CoreState: Sendable {
    case starting
    case running(NectarlinkNode)
    case failed(String)

    var text: String {
        switch self {
        case .starting: "Starting"
        case .running(let node): "Running as \(node.deviceId())"
        case .failed(let why): "Couldn't start: \(why)"
        }
    }

    static func start() -> CoreState {
        do {
            let data = URL.applicationSupportDirectory.appending(path: "NectarLink", directoryHint: .isDirectory)
            let received = URL.documentsDirectory.appending(path: "Received", directoryHint: .isDirectory)
            let options = NodeOptions(
                dataDir: data.path(percentEncoded: false),
                device: DeviceInfo(name: "iPhone", kind: .phone, os: "ios", osVersion: "", model: nil, accent: nil),
                appVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "",
                power: .notApplicable,
                awayMode: false,
                downloadsDir: received.path(percentEncoded: false),
                usbPort: nil,
                lanDiscovery: false
            )
            return .running(try NectarlinkNode.start(
                options: options, platform: NoPlatform(), keyProtector: KeychainKey(), listener: NoListener()
            ))
        } catch {
            return .failed(String(describing: error))
        }
    }
}

final class NoPlatform: Platform {}

final class NoListener: EventListener {
    func onEvent(event: Event) {}
}

/// Seals the core's keys with one in the keychain, which stays on this iPhone.
final class KeychainKey: KeyProtector {
    func protect(plaintext: Data) throws -> Data {
        guard let sealed = try AES.GCM.seal(plaintext, using: key()).combined else {
            throw NectarlinkError.Internal(reason: "nothing sealed")
        }
        return sealed
    }

    func unprotect(ciphertext: Data) throws -> Data {
        try AES.GCM.open(AES.GCM.SealedBox(combined: ciphertext), using: key())
    }

    private func key() throws -> SymmetricKey {
        let item: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: "app.nectarlink.core",
            kSecAttrAccount: "data-key-v1",
        ]
        var found: CFTypeRef?
        let read = item.merging([kSecReturnData: true]) { $1 } as CFDictionary
        switch SecItemCopyMatching(read, &found) {
        case errSecSuccess:
            guard let data = found as? Data else { throw NectarlinkError.Internal(reason: "keychain: not data") }
            return SymmetricKey(data: data)
        case errSecItemNotFound:
            let key = SymmetricKey(size: .bits256)
            let status = SecItemAdd(item.merging([
                kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                kSecValueData: key.withUnsafeBytes { Data($0) },
            ]) { $1 } as CFDictionary, nil)
            guard status == errSecSuccess else { throw NectarlinkError.Internal(reason: "keychain: \(status)") }
            return key
        case let status:
            throw NectarlinkError.Internal(reason: "keychain: \(status)")
        }
    }
}
