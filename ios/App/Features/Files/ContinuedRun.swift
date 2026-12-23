// SPDX-License-Identifier: GPL-3.0-or-later
import BackgroundTasks
import Foundation
import os

/// The time iOS gives a large transfer after the user left the app. iOS shows it with its
/// progress and a way to stop it, and may take it back at any moment.
@MainActor
protocol ContinuedRun: AnyObject {
    /// Asks for the time. `ended` is called once if iOS takes it back or the user stops it
    /// there: iOS doesn't say which. False when iOS won't give any.
    func start(title: String, subtitle: String, ended: @escaping @MainActor () -> Void) -> Bool
    func show(title: String, subtitle: String, completed: Int64, of total: Int64)
    func finish(success: Bool)
}

/// `BGContinuedProcessingTask`. It has to be asked for while the app is on screen, after a tap.
@MainActor
final class SystemContinuedRun: ContinuedRun {
    /// `BGTaskSchedulerPermittedIdentifiers` lists this with a `*` at the end.
    static let prefix = "app.nectarlink.transfer."

    private let identifier = prefix + UUID().uuidString
    private var task: BGContinuedProcessingTask?
    private var ended: (@MainActor () -> Void)?
    private var isOver = false
    private var latest: (title: String, subtitle: String, completed: Int64, total: Int64)?
    private static let log = Logger(subsystem: "app.nectarlink", category: "background")

    func start(title: String, subtitle: String, ended: @escaping @MainActor () -> Void) -> Bool {
        self.ended = ended
        // Each run has a name of its own and is registered right before it's asked for,
        // which iOS allows for this kind of task only.
        let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { [weak self] task in
            MainActor.assumeIsolated {
                guard let task = task as? BGContinuedProcessingTask, let self else {
                    task.setTaskCompleted(success: false)
                    return
                }
                self.began(task)
            }
        }
        guard registered else { return false }
        let request = BGContinuedProcessingTaskRequest(identifier: identifier, title: title, subtitle: subtitle)
        request.strategy = .queue
        do {
            try BGTaskScheduler.shared.submit(request)
            return true
        } catch {
            let code = (error as NSError).code
            Self.log.notice("no time in the background: code \(code, privacy: .public)")
            isOver = true
            return false
        }
    }

    private func began(_ task: BGContinuedProcessingTask) {
        guard !isOver else {
            // Done before iOS got to it.
            task.setTaskCompleted(success: true)
            return
        }
        self.task = task
        task.expirationHandler = { [weak self] in
            // Called on the main queue, the one it was registered with, or on one of iOS's own.
            Task { @MainActor in self?.expired() }
        }
        if let latest {
            show(title: latest.title, subtitle: latest.subtitle, completed: latest.completed, of: latest.total)
        }
    }

    private func expired() {
        guard !isOver else { return }
        Self.log.notice("iOS ended the time in the background")
        finish(success: false)
        ended?()
    }

    func show(title: String, subtitle: String, completed: Int64, of total: Int64) {
        latest = (title, subtitle, completed, total)
        guard let task, !isOver else { return }
        task.progress.totalUnitCount = total
        task.progress.completedUnitCount = completed
        if task.title != title || task.subtitle != subtitle { task.updateTitle(title, subtitle: subtitle) }
    }

    func finish(success: Bool) {
        guard !isOver else { return }
        isOver = true
        if let task {
            task.setTaskCompleted(success: success)
        } else {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
        }
        task = nil
    }
}
