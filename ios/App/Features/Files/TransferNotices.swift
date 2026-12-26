// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import UserNotifications

/// Notifications about files, for when the app isn't on screen. Without the permission iOS
/// drops them, and the app says the same once it's opened.
enum TransferNotices {
    enum Kind: Equatable, Sendable {
        case paused(what: String)
        case received(what: String, pc: String, files: Int)
        case sent(what: String, pc: String)
        case failed(what: String, why: String)

        /// Where a tap leads: `userInfo["nl.open"]`.
        var place: String {
            if case .received = self { "received" } else { "transfers" }
        }

        var title: String {
            switch self {
            case .paused(let what), .failed(let what, _), .received(let what, _, _), .sent(let what, _): what
            }
        }

        var body: String {
            switch self {
            case .paused: TransferWords.pausedNotice
            case .received(_, let pc, _): String(localized: "notice.received", defaultValue: "From \(pc)")
            case .sent(_, let pc): String(localized: "notice.sent", defaultValue: "Sent to \(pc)")
            case .failed(_, let why): why
            }
        }
    }

    static func content(_ kind: Kind) -> UNMutableNotificationContent {
        let content = UNMutableNotificationContent()
        content.title = kind.title
        content.body = kind.body
        content.userInfo = ["nl.open": kind.place]
        content.threadIdentifier = "transfers"
        return content
    }

    /// One notification per `id`: a later one about the same thing takes its place.
    ///
    /// Never on the main thread, like all of these: the first call waits until iOS's own service
    /// is up, which can take long right after the iPhone started.
    static func post(_ kind: Kind, id: String) {
        Task.detached {
            UNUserNotificationCenter.current().add(
                UNNotificationRequest(identifier: "transfer.\(id)", content: content(kind), trigger: nil)
            )
        }
    }

    /// Takes away "Tap to send": the app has what was shared.
    static func clearShare(_ item: UUID) {
        Task.detached {
            let center = UNUserNotificationCenter.current(), id = ShareNotice.identifier(item)
            center.removeDeliveredNotifications(withIdentifiers: [id])
            center.removePendingNotificationRequests(withIdentifiers: [id])
        }
    }

    /// They say to open the app, and it's open.
    static func clearPaused() {
        Task.detached { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["transfer.paused"]) }
    }
}
