// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared

/// The share sheet's own connection to a PC, with the key the app gave it. The core's part is
/// a sender only: no database, no session, and nothing the PC could ask of it.
final class PCLine: DirectLine {
    /// A PC that's there answers at once. One that isn't shouldn't keep anybody waiting.
    private static let patience: UInt32 = 3000

    private let sender: ShareSender

    private init(_ sender: ShareSender) {
        self.sender = sender
    }

    /// Nothing when the user didn't turn it on, or the app hasn't set it up with this PC.
    static func open(to pc: Snapshot.PC, keys: ShareKeys = ShareKeys()) async throws -> (any DirectLine)? {
        guard let addresses = pc.addresses, !addresses.isEmpty, let secret = keys.secret(for: pc.id) else { return nil }
        let key = try ShareKey.fromSecret(secret: secret)
        return PCLine(try await ShareSender.connect(key: key, pcId: pc.id, addresses: addresses, withinMs: patience))
    }

    func send(files: [DirectSend.File], id: String, progress: @escaping @Sendable (Double) -> Void) async throws {
        try await sender.sendFiles(
            id: id, files: files.map { SharedFile(path: $0.place.path(percentEncoded: false), name: $0.name, folder: $0.folder) }, progress: Progress(progress)
        )
    }

    func send(text: String, id: String) async throws { try await sender.sendText(id: id, text: text) }

    func send(link: String, title: String, id: String) async throws {
        try await sender.sendLink(id: id, url: link, title: title.isEmpty ? nil : title)
    }

    func stop() { sender.stop() }
    func close() async { await sender.disconnect() }

    private final class Progress: ShareProgress {
        private let tell: @Sendable (Double) -> Void

        init(_ tell: @escaping @Sendable (Double) -> Void) {
            self.tell = tell
        }

        func sent(bytes: UInt64, total: UInt64) {
            tell(total > 0 ? min(1, Double(bytes) / Double(total)) : 0)
        }
    }
}
