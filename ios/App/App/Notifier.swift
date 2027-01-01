// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Observation
import UserNotifications

/// Local notifications, for what a PC sends while the app is still running off screen.
@MainActor
@Observable
final class Notifier: NSObject {
    enum Permission: Equatable, Sendable { case undecided, allowed, refused }

    /// What a tap on a notification opens.
    enum Target: Equatable, Sendable {
        case link(URL)
        case chat(String)
        case webcam(String)
        case sound(String)
        case received
        /// The camera, for a PC that asked for a photo or a scan.
        case capture
        case home

        fileprivate static let key = "nl.open"

        init(_ info: [AnyHashable: Any]) {
            guard let text = info[Self.key] as? String else {
                self = .home
                return
            }
            if text.hasPrefix("chat:") {
                self = .chat(String(text.dropFirst(5)))
            } else if text.hasPrefix("webcam:") {
                self = .webcam(String(text.dropFirst(7)))
            } else if text.hasPrefix("sound:") {
                self = .sound(String(text.dropFirst(6)))
            } else if text.hasPrefix("link:"), let url = URL(string: String(text.dropFirst(5))) {
                self = .link(url)
            } else if text == "received" {
                self = .received
            } else if text == "capture" {
                self = .capture
            } else {
                self = .home
            }
        }

        var text: String {
            switch self {
            case .link(let url): "link:" + url.absoluteString
            case .chat(let pc): "chat:" + pc
            case .webcam(let pc): "webcam:" + pc
            case .sound(let pc): "sound:" + pc
            case .received: "received"
            case .capture: "capture"
            case .home: "home"
            }
        }
    }

    private(set) var permission: Permission = .undecided
    @ObservationIgnored var opened: (@MainActor (Target) -> Void)?

    /// Before the app finished launching, or a tap that started it is lost.
    func activate() {
        UNUserNotificationCenter.current().delegate = self
        DeskReminders.register()
    }

    func refresh() async {
        permission = Self.permission(await UNUserNotificationCenter.current().notificationSettings().authorizationStatus)
    }

    /// Asks once; later it only tells what was chosen.
    @discardableResult
    func ask() async -> Bool {
        let allowed = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        await refresh()
        return allowed
    }

    func post(id: String, title: String, body: String, opens target: Target) {
        show(id: id, title: title, body: body, opens: target, sound: .default)
    }

    /// Follows what a notification that still shows is about, without a sound.
    func change(id: String, title: String, body: String, opens target: Target) {
        Task { if await Self.isShown(id) { show(id: id, title: title, body: body, opens: target, sound: nil) } }
    }

    private func show(id: String, title: String, body: String, opens target: Target, sound: UNNotificationSound?) {
        guard permission == .allowed else { return }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = sound
        content.userInfo = [Target.key: target.text]
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    nonisolated private static func isShown(_ id: String) async -> Bool {
        await withCheckedContinuation { done in
            UNUserNotificationCenter.current().getDeliveredNotifications { shown in
                done.resume(returning: shown.contains { $0.request.identifier == id })
            }
        }
    }

    func withdraw(id: String) {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [id])
    }

    nonisolated static func permission(_ status: UNAuthorizationStatus) -> Permission {
        switch status {
        case .notDetermined: .undecided
        case .denied: .refused
        default: .allowed
        }
    }
}

extension Notifier: UNUserNotificationCenterDelegate {
    /// What a note's notification is called, before the note's ID.
    nonisolated static let chatPrefix = "chat:"

    nonisolated static func showsInApp(_ id: String) -> Bool { id.hasPrefix(DeskReminders.prefix) || id.hasPrefix(chatPrefix) }

    /// In the app its own banner says it.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        // A task's reminder comes when it's time, wherever in the app one is. A note does unless
        // its chat is open, and then it isn't posted at all.
        Self.showsInApp(notification.request.identifier) ? [.banner, .sound] : []
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let (id, action) = (response.notification.request.identifier, response.actionIdentifier)
        if id.hasPrefix(DeskReminders.prefix) {
            await MainActor.run { DeskReminders.answered(id, action) }
            return
        }
        let target = Target(response.notification.request.content.userInfo)
        await MainActor.run { opened?(target) }
    }
}
