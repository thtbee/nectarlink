// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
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
    static func post(_ kind: Kind, id: String) {
        UNUserNotificationCenter.current().add(
            UNNotificationRequest(identifier: "transfer.\(id)", content: content(kind), trigger: nil)
        )
    }

    /// They say to open the app, and it's open.
    static func clearPaused() {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["transfer.paused"])
    }
}
