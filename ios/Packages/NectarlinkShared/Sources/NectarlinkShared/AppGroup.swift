// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// The folder the app and its extensions share. The core's database is never in it: iOS
/// kills an app that's suspended while it holds a lock on a file here.
public enum AppGroup {
    public static let identifier = "group.app.nectarlink.shared"

    /// Nil only in a build that was signed without the group.
    public static var container: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: identifier)
    }

    public static var snapshot: URL? {
        container?.appending(path: "snapshot.json", directoryHint: .notDirectory)
    }
}
