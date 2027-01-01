// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// Where the app keeps its things.
struct Folders: Sendable {
    /// The core's database and keys. Not in backups: they'd be no use on another iPhone.
    let data: URL
    /// Files from PCs, which the user sees in the Files app.
    let received: URL
    /// The activity log and crash notes.
    let diagnostics: URL

    static let standard = Folders(
        data: .applicationSupportDirectory.appending(path: "NectarLink", directoryHint: .isDirectory),
        received: .documentsDirectory.appending(path: "Received", directoryHint: .isDirectory),
        diagnostics: .applicationSupportDirectory.appending(path: "Diagnostics", directoryHint: .isDirectory)
    )

    /// Makes them, readable once the iPhone was unlocked after a restart.
    func prepare() throws {
        for folder in [data, received, diagnostics] {
            try FileManager.default.createDirectory(
                at: folder,
                withIntermediateDirectories: true,
                attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
            )
        }
        for var folder in [data, diagnostics] {
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try folder.setResourceValues(values)
        }
    }
}
