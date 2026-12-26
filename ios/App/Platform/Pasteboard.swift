// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Synchronization
import UIKit
import UniformTypeIdentifiers

/// Puts what a PC sent on the iPhone's clipboard. It never reads it: that's for the paste
/// button, which needs no question from iOS.
final class Pasteboard: Sendable {
    /// How long a password stays, also when the app is stopped meanwhile.
    static let privateLifetime: TimeInterval = 60

    /// The clipboard's count right after a password went on it. The same count later means
    /// nothing was copied since, without looking at what's there.
    private let privateCount = Mutex<Int?>(nil)

    func write(_ text: String, html: String? = nil, rtf: String? = nil) -> Bool {
        var item: [String: Any] = [UTType.utf8PlainText.identifier: text]
        if let html { item[UTType.html.identifier] = html }
        if let rtf { item[UTType.rtf.identifier] = Data(rtf.utf8) }
        return put(item)
    }

    /// Not passed on to the user's other Apple devices, and gone after a minute.
    func writePrivate(_ text: String) -> Bool {
        let put = put(
            [UTType.utf8PlainText.identifier: text],
            options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(Self.privateLifetime)]
        )
        if put { privateCount.withLock { $0 = UIPasteboard.general.changeCount } }
        return put
    }

    func clearPrivate() {
        privateCount.withLock { count in
            guard let mine = count else { return }
            count = nil
            if UIPasteboard.general.changeCount == mine { UIPasteboard.general.items = [] }
        }
    }

    func writeImage(_ data: Data, mime: String) -> Bool {
        let type: UTType = mime == "image/jpeg" ? .jpeg : .png
        return put([type.identifier: data])
    }

    private func put(_ item: [String: Any], options: [UIPasteboard.OptionsKey: Any] = [:]) -> Bool {
        let board = UIPasteboard.general
        let before = board.changeCount
        board.setItems([item], options: options)
        return board.changeCount != before
    }
}
