// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import Foundation
import os

/// Keeps the lock screen's display of the microphone or the recorder as it really is.
@MainActor
final class SoundLive {
    /// Only its ID: the activity itself may not go from thread to thread.
    private var id: String?
    private var shown: SoundActivity.ContentState?
    /// One change after the other, so a late one never comes after the end.
    private var latest: Task<Void, Never>?
    private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    /// What an app that iOS closed left on the lock screen.
    static func clearOld() {
        for id in Activity<SoundActivity>.activities.map(\.id) { Task { await end(id) } }
    }

    func show(_ kind: SoundActivity.Kind, pcName: String, _ state: SoundActivity.ContentState) {
        guard state != shown else { return }
        shown = state
        if let id { return inOrder { await Self.update(id, state) } }
        // Turned off by the user in Settings: the app's own page and iOS's orange dot still say it.
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        do {
            id = try Activity.request(attributes: SoundActivity(kind: kind, pcName: pcName), content: .init(state: state, staleDate: nil)).id
        } catch {
            Self.log.notice("nothing on the lock screen: \((error as NSError).code, privacy: .public)")
        }
    }

    func end() {
        shown = nil
        guard let id else { return }
        self.id = nil
        inOrder { await Self.end(id) }
    }

    private func inOrder(_ change: @escaping @Sendable () async -> Void) {
        let before = latest
        latest = Task {
            await before?.value
            await change()
        }
    }

    private nonisolated static func update(_ id: String, _ state: SoundActivity.ContentState) async {
        await activity(id)?.update(.init(state: state, staleDate: nil))
    }

    private nonisolated static func end(_ id: String) async {
        await activity(id)?.end(nil, dismissalPolicy: .immediate)
    }

    private nonisolated static func activity(_ id: String) -> Activity<SoundActivity>? {
        Activity<SoundActivity>.activities.first { $0.id == id }
    }
}
