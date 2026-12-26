// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// The notification a share sheet leaves when the app isn't running: a tap opens the app,
/// which then sends. The app takes it away again once it has what was shared.
public enum ShareNotice {
    public static func identifier(_ item: UUID) -> String { "outbox.\(item.uuidString)" }

    /// Where a tap on one of our notifications leads.
    public static let placeKey = "nl.open"
    public static let outboxPlace = "outbox"

    #if DEBUG
    /// The most memory the share sheet used, in bytes, for a UI test to check: until the user
    /// tapped Send, and until everything was copied.
    public static let memoryFile = "share-memory.txt"
    #endif
}
