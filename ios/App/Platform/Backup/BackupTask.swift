// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import BackgroundTasks
import Foundation
import os

/// Asks iOS for some minutes while the iPhone charges (`BGProcessingTask`). iOS decides when
/// that is, and whether at all.
@MainActor
enum BackupTask {
    /// Listed in `BGTaskSchedulerPermittedIdentifiers`.
    nonisolated static let identifier = "app.nectarlink.backup"
    private nonisolated static let log = Logger(subsystem: "app.nectarlink", category: "backup")
    private static var asking: Task<Void, Never>?

    /// Has to be called before the app finished launching: iOS starts it for this too.
    static func register(_ work: @escaping @MainActor (BGProcessingTask) -> Void) {
        let isRegistered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { task in
            MainActor.assumeIsolated {
                guard let task = task as? BGProcessingTask else {
                    task.setTaskCompleted(success: false)
                    return
                }
                work(task)
            }
        }
        if !isRegistered { log.error("the backup task can't be registered") }
    }

    /// Asks for time, not before `rest` has passed, or takes the wish back when it's nil. The
    /// last call counts.
    static func plan(after rest: Duration?) {
        let earlier = asking
        asking = Task {
            await earlier?.value
            await submit(after: rest)
        }
    }

    nonisolated static func request(after rest: Duration, now: Date = .now) -> BGProcessingTaskRequest {
        let request = BGProcessingTaskRequest(identifier: identifier)
        request.requiresExternalPower = true
        request.requiresNetworkConnectivity = true
        request.earliestBeginDate = now.addingTimeInterval(TimeInterval(rest.components.seconds))
        return request
    }

    /// Off the main thread: iOS may take its time to answer.
    private nonisolated static func submit(after rest: Duration?) async {
        guard let rest else {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
            return
        }
        do {
            let request = request(after: rest)
            if #available(iOS 27, *) {
                try await BGTaskScheduler.shared.submitTaskRequest(request)
            } else {
                try BGTaskScheduler.shared.submit(request)
            }
        } catch {
            log.notice("no time while charging: code \((error as NSError).code, privacy: .public)")
        }
    }
}
