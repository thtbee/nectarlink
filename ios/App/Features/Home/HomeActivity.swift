// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

/// What's on its way or waiting, as Home lists it: the core's transfers and its send queue, each
/// thing once.
enum HomeActivity: Identifiable, Equatable {
    case transfer(Transfer)
    case waiting(FfiQueueItem)

    var id: String {
        switch self {
        case let .transfer(transfer): transfer.id
        case let .waiting(item): item.id
        }
    }

    var pc: String {
        switch self {
        case let .transfer(transfer): transfer.deviceId
        case let .waiting(item): item.deviceId
        }
    }

    /// Running ones first, then what waits, in the order it goes. A queued file is a transfer once
    /// it goes; one that failed is the queue's, which can send it again.
    static func list(transfers: [Transfer], queue: [FfiQueueItem]) -> [HomeActivity] {
        let queued = Set(queue.map(\.id))
        let going = transfers.filter { transfer in
            guard !transfer.isOver else { return false }
            let onlyWaits = transfer.direction == .outgoing && transfer.status == .waiting && transfer.reading == nil
            return !(onlyWaits && queued.contains(transfer.id))
        }
        let shown = Set(going.map(\.id))
        return going.map(HomeActivity.transfer)
            + queue.sorted { $0.seq < $1.seq }.filter { !shown.contains($0.id) }.map(HomeActivity.waiting)
    }
}

extension Transfer {
    /// How much is through, 0 to 1; while the iPhone still reads the files to check them, how much it has read.
    var fraction: Double {
        guard total > 0 else { return 0 }
        return min(1, Double(reading ?? done) / Double(total))
    }

    var shownName: String { TransferWords.title(names: names, files: max(Int(files), names.count)) }
}
