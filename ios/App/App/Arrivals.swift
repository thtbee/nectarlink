// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkCore
import Observation

/// Something a PC sent that waits for the user's look: a link, a task that ended, a question.
struct Arrival: Identifiable, Equatable, Sendable {
    enum Kind: Equatable, Sendable {
        case link(URL)
        case task(TaskNotify)
        /// The PC is making a problem report and asks for this iPhone's activity log.
        case logRequest
    }

    let id: String
    let pc: String
    let pcName: String
    let kind: Kind

    /// One line about it. `nil` for a task that still runs: nothing to say yet.
    var text: String {
        switch kind {
        case .link(let url):
            String(localized: "arrival.link", defaultValue: "\(pcName) sent a link: \(url.host() ?? url.absoluteString)")
        case .task(let task):
            if let code = task.exitCode, code != 0 {
                String(localized: "arrival.task_failed", defaultValue: "\(task.title) failed on \(pcName).")
            } else {
                String(localized: "arrival.task_done", defaultValue: "\(task.title) is done on \(pcName).")
            }
        case .logRequest:
            String(localized: "arrival.log_request", defaultValue: "\(pcName) is making a problem report. Share this iPhone's NectarLink log with it?")
        }
    }
}

/// What came and wasn't looked at yet, newest first.
@MainActor
@Observable
final class Arrivals {
    private static let kept = 20

    private(set) var items: [Arrival] = []

    /// The one to show.
    var first: Arrival? { items.first }

    /// The same link or task again replaces what's there.
    func add(_ arrival: Arrival) {
        items.removeAll { $0.id == arrival.id }
        items.insert(arrival, at: 0)
        if items.count > Self.kept { items.removeLast(items.count - Self.kept) }
    }

    func dismiss(_ id: String) {
        items.removeAll { $0.id == id }
    }

    func forget(pc: String) {
        items.removeAll { $0.pc == pc }
    }
}
