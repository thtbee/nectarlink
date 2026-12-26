// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AlarmKit
import Foundation
import NectarlinkDesign
import SwiftUI
@preconcurrency import UserNotifications

/// Reminders for the to-do list: a notification with its answers, or for one that rings an alarm
/// of iOS, which also sounds while the iPhone is silent, until it's stopped.
@MainActor
final class DeskReminders: DeskReminding {
    nonisolated static let category = "desk.task"
    nonisolated static let prefix = "task:"

    enum Answer: String {
        case done = "desk.done"
        case snooze = "desk.snooze"
    }

    private var pending: Task<Void, Never>?

    /// The words on the notification's buttons.
    static func register() {
        let done = UNNotificationAction(identifier: Answer.done.rawValue, title: String(localized: "desk.done", defaultValue: "Done"))
        let snooze = UNNotificationAction(identifier: Answer.snooze.rawValue, title: String(localized: "desk.snooze", defaultValue: "In 10 minutes"))
        UNUserNotificationCenter.current().setNotificationCategories([
            UNNotificationCategory(identifier: category, actions: [done, snooze], intentIdentifiers: []),
        ])
    }

    /// The answer given on a notification, or a tap on it.
    static func answered(_ notification: String, _ action: String) {
        guard notification.hasPrefix(prefix), let id = UUID(uuidString: String(notification.dropFirst(prefix.count))) else { return }
        switch Answer(rawValue: action) {
        case .done: DeskTaskStore.shared.toggle(id)
        case .snooze: DeskTaskStore.shared.snooze(id)
        case nil: DeskTaskStore.shared.answer(id)
        }
    }

    func schedule(_ tasks: [DeskTask]) {
        let before = pending
        pending = Task {
            await before?.value
            await Self.put(tasks)
        }
    }

    private static func put(_ tasks: [DeskTask]) async {
        let center = UNUserNotificationCenter.current()
        let now = Date.now
        let old = await center.pendingNotificationRequests().map(\.identifier).filter { $0.hasPrefix(prefix) }
        center.removePendingNotificationRequests(withIdentifiers: old)
        center.removeDeliveredNotifications(withIdentifiers: tasks.filter { !$0.isDue(at: now) }.map { prefix + $0.id.uuidString })
        let alarms = AlarmManager.shared
        for alarm in (try? alarms.alarms) ?? [] { try? alarms.cancel(id: alarm.id) }

        for task in tasks {
            guard let at = task.reminds(), at > now else { continue }
            if task.rings, await ring(task, at: at) { continue }
            let content = UNMutableNotificationContent()
            content.title = task.text
            content.body = String(localized: "desk.reminder", defaultValue: "From your to-do list")
            content.sound = .default
            content.categoryIdentifier = category
            content.interruptionLevel = .active
            // Wall time for one that's due, a moment for one put off.
            let trigger: UNNotificationTrigger = if task.snoozedUntil == nil, let due = task.due {
                UNCalendarNotificationTrigger(dateMatching: due.components, repeats: false)
            } else {
                UNTimeIntervalNotificationTrigger(timeInterval: max(at.timeIntervalSince(now), 1), repeats: false)
            }
            try? await center.add(UNNotificationRequest(identifier: prefix + task.id.uuidString, content: content, trigger: trigger))
        }
    }

    private struct Nothing: AlarmMetadata {}

    /// False when iOS doesn't let this app ring: a notification comes instead.
    private static func ring(_ task: DeskTask, at time: Date) async -> Bool {
        let alarms = AlarmManager.shared
        guard alarms.authorizationState == .authorized else { return false }
        let stop = AlarmButton(
            text: LocalizedStringResource("desk.stop", defaultValue: "Stop"), textColor: .white, systemImageName: "stop.fill"
        )
        let alert = AlarmPresentation.Alert(title: "\(task.text)", stopButton: stop)
        let attributes = AlarmAttributes<Nothing>(presentation: AlarmPresentation(alert: alert), tintColor: .orange)
        do {
            _ = try await alarms.schedule(id: task.id, configuration: .alarm(schedule: .fixed(time), attributes: attributes))
            return true
        } catch {
            return false
        }
    }

    /// Asks iOS whether tasks may ring, the first time one should.
    static func askToRing() async -> Bool {
        let alarms = AlarmManager.shared
        if alarms.authorizationState == .notDetermined { _ = try? await alarms.requestAuthorization() }
        return alarms.authorizationState == .authorized
    }
}
