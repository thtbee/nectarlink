// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared

/// What transfers are called and what's said about them, the same in the app, in iOS's own
/// progress view and in notifications.
enum TransferWords {
    static func bytes(_ count: Int64) -> String {
        count.formatted(.byteCount(style: .file))
    }

    /// `Holiday.mov`, or `12 files`.
    static func title(names: [String], files: Int) -> String {
        if names.count == 1, let name = names.first { return name }
        return String(localized: "transfer.files", defaultValue: "\(files) files", comment: "A number of files, 2 or more")
    }

    static func heading(incoming: Bool, pc: String) -> String {
        incoming
            ? String(localized: "transfer.receiving_from", defaultValue: "Receiving from \(pc)")
            : String(localized: "transfer.sending_to", defaultValue: "Sending to \(pc)")
    }

    static func progress(done: Int64, of total: Int64) -> String {
        String(localized: "transfer.done_of", defaultValue: "\(bytes(done)) of \(bytes(total))", comment: "1.2 GB of 2.4 GB")
    }

    static let pausedNotice = String(localized: "transfer.paused_notice", defaultValue: "Paused by iPhone. Open NectarLink to go on.")

    /// Why a transfer failed. `reason` is the core's word for it, `detail` what it noted in its queue.
    static func failure(_ reason: String, detail: String? = nil, incoming: Bool, pc: String) -> String {
        switch reason {
        case "denied":
            return incoming
                ? String(localized: "transfer.failed_off_here", defaultValue: "Files are turned off for \(pc).")
                : String(localized: "transfer.failed_denied", defaultValue: "\(pc) doesn't accept files from this iPhone.")
        case "unreachable":
            return String(localized: "transfer.failed_unreachable", defaultValue: "Couldn't reach \(pc).")
        case "noSpace":
            return incoming
                ? String(localized: "transfer.failed_full_here", defaultValue: "Not enough space on this iPhone.")
                : String(localized: "transfer.failed_full_there", defaultValue: "Not enough space on \(pc).")
        case "interrupted":
            return String(localized: "transfer.failed_interrupted", defaultValue: "It was interrupted. It goes on by itself.")
        case "integrity":
            return String(localized: "transfer.failed_damaged", defaultValue: "It arrived damaged. Send it again.")
        default:
            // The core's queue says these in English, for its log (`store/types.rs`).
            if detail?.hasPrefix("File was modified") == true {
                return String(localized: "transfer.failed_changed", defaultValue: "The file changed before it was sent. Send it again.")
            }
            if detail?.hasPrefix("File was deleted") == true || detail?.hasPrefix("Cannot read") == true {
                return String(localized: "transfer.failed_gone", defaultValue: "The file can't be opened any more.")
            }
            if detail?.hasPrefix("Expired") == true {
                return String(localized: "transfer.failed_expired", defaultValue: "It waited too long for \(pc) and was dropped.")
            }
            return String(localized: "transfer.failed", defaultValue: "It didn't go through. Try again.")
        }
    }

    /// Why files couldn't be made ready.
    static func failure(preparing error: any Error, model message: (any Error) -> String) -> String {
        switch error {
        case PickedItems.Failure.tooMany(let limit):
            return String(localized: "send.too_many", defaultValue: "That's too many files. Send at most \(limit) at once.")
        case PickedItems.Failure.nothing:
            return String(localized: "send.nothing", defaultValue: "Those files can't be opened.")
        case PickedItems.Failure.noSpace, OutboxError.noSpace:
            return String(localized: "send.no_space", defaultValue: "Not enough space on this iPhone to get them ready.")
        case OutboxError.newerVersion:
            return String(localized: "send.newer_version", defaultValue: "Update NectarLink, then share it again.")
        case OutboxError.damaged, OutboxError.noGroup, OutboxError.empty:
            return String(localized: "send.outbox_damaged", defaultValue: "Something you shared couldn't be read. Share it again.")
        case TransferCenter.FetchFailure.notFetched:
            return String(localized: "send.files_missing", defaultValue: "The files couldn't be fetched. If they're in iCloud, check your connection.")
        case PhotoFailure.notFetched:
            return String(localized: "send.photos_missing", defaultValue: "The photos couldn't be fetched. If they're in iCloud, check your connection.")
        case let error where isFull(error):
            return String(localized: "send.no_space", defaultValue: "Not enough space on this iPhone to get them ready.")
        default:
            return message(error)
        }
    }

    enum PhotoFailure: Error { case notFetched }

    static func isFull(_ error: any Error) -> Bool {
        let error = error as NSError
        let under = error.userInfo[NSUnderlyingErrorKey] as? NSError
        return (error.domain == NSCocoaErrorDomain && error.code == CocoaError.Code.fileWriteOutOfSpace.rawValue)
            || [error, under].contains { $0?.domain == NSPOSIXErrorDomain && $0?.code == Int(ENOSPC) }
    }
}
