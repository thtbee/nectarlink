// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation

/// Something the user is sending, from the tap until the core has it. After that it's a
/// `Transfer`, and `transfer` names it.
@MainActor
@Observable
final class SendJob: Identifiable {
    enum Phase: Equatable, Sendable {
        /// Taking photos out of the library, or files out of iCloud: how many are done.
        case gathering(done: Int, fraction: Double)
        /// The core has it.
        case handedOver(String)
        /// NectarLink isn't running yet; it goes as soon as it is.
        case waiting
        case failed(String)
        case cancelled
    }

    let id: UUID
    let pc: String
    /// How many things were picked.
    let picked: Int
    var phase: Phase = .gathering(done: 0, fraction: 0)
    /// Files that couldn't be read and were left out.
    var skipped = 0
    /// What goes, once it's known.
    var batch: OutgoingSources.Batch?
    @ObservationIgnored var work: Task<Void, Never>?

    init(id: UUID = UUID(), pc: String, picked: Int) {
        self.id = id
        self.pc = pc
        self.picked = picked
    }

    var transfer: String? {
        if case .handedOver(let id) = phase { id } else { nil }
    }

    var isOver: Bool {
        switch phase {
        case .failed, .cancelled: true
        case .gathering, .handedOver, .waiting: false
        }
    }

    /// How many of `sizes` are done when `bytes` of all of them went, in their order.
    nonisolated static func filesDone(_ sizes: [Int64], bytes: Int64) -> Int {
        var left = bytes
        for (index, size) in sizes.enumerated() {
            left -= size
            if left < 0 { return index }
        }
        return sizes.count
    }
}
