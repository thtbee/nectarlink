// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import UIKit

/// Whether this iPhone was unlocked since it restarted. Until then iOS keeps the app's files, its
/// settings and its keys shut, and may start the app all the same: for Bluetooth, for a backup.
/// Settings then look as if nobody ever chose anything.
struct FirstUnlock: Sendable {
    /// A file with nothing to say but that it can be read.
    let mark: URL

    static let standard = FirstUnlock(mark: .applicationSupportDirectory.appending(path: "unlocked", directoryHint: .notDirectory))

    /// - Parameter isUnlocked: What iOS says of this moment: false also when the iPhone was only
    ///   locked again since.
    func hasHappened(isUnlocked: Bool) -> Bool {
        guard isUnlocked else { return (try? Data(contentsOf: mark)) != nil }
        if !FileManager.default.fileExists(atPath: mark.path) {
            try? FileManager.default.createDirectory(at: mark.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? Data([1]).write(to: mark, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
        return true
    }

    @MainActor
    var hasHappened: Bool { hasHappened(isUnlocked: UIApplication.shared.isProtectedDataAvailable) }
}
