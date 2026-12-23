// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation

/// The notification a share sheet leaves when the app isn't running: a tap opens the app,
/// which then sends. The app takes it away again once it has what was shared.
public enum ShareNotice {
    public static func identifier(_ item: UUID) -> String { "outbox.\(item.uuidString)" }

    /// Where a tap on one of our notifications leads.
    public static let placeKey = "nl.open"
    public static let outboxPlace = "outbox"
}
