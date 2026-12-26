// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
        /// The PC would like to show this iPhone's photos or contacts.
        case accessRequest(PCAccess.Thing)
        /// The PC would like to open the folders shared here.
        case foldersRequest
        /// The PC offers to play here what plays there.
        case watch(WatchOffer)
        /// The PC would like a photo or a scan from this iPhone's camera.
        case capture(CaptureRequest)
        /// The PC would like to have this iPhone's camera as its webcam.
        case webcamRequest
        /// The PC would like to hear this iPhone's microphone.
        case micRequest
    }

    let id: String
    let pc: String
    let pcName: String
    let kind: Kind

    /// One line about it.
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
        case .accessRequest(.photos):
            String(localized: "arrival.photos_request", defaultValue: "\(pcName) would like to show this iPhone's photos.")
        case .accessRequest(.contacts):
            String(localized: "arrival.contacts_request", defaultValue: "\(pcName) would like to show this iPhone's contacts.")
        case .watch(let offer):
            String(localized: "arrival.watch", defaultValue: "Watch \(offer.shownTitle) from \(pcName)")
        case .foldersRequest:
            String(localized: "arrival.folders_request", defaultValue: "\(pcName) would like to open this iPhone's folders.")
        case .capture(let request): CaptureWords.question(request, pc: pcName)
        case .webcamRequest:
            String(localized: "arrival.webcam", defaultValue: "\(pcName) wants to use your camera.")
        case .micRequest:
            String(localized: "arrival.mic", defaultValue: "\(pcName) wants to use your microphone.")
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
