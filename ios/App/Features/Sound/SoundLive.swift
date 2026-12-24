// SPDX-License-Identifier: GPL-3.0-or-later
import ActivityKit
import Foundation
import os

/// Keeps the lock screen's display of the microphone or the recorder as it really is.
@MainActor
final class SoundLive {
    /// The one that's up. Only its ID: iOS's object for it stays where it's used.
    private var activity: String?
    private var shown: SoundActivity.ContentState?
    private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    /// What an app that iOS closed left on the lock screen.
    static func clearOld() {
        for old in Activity<SoundActivity>.activities.map(\.id) { Task { await take(old) } }
    }

    func show(_ kind: SoundActivity.Kind, pcName: String, _ state: SoundActivity.ContentState) {
        guard state != shown else { return }
        shown = state
        if let activity {
            Task { await Self.put(state, on: activity) }
            return
        }
        // Turned off by the user in Settings: the app's own page and iOS's orange dot still say it.
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        do {
            activity = try Activity.request(attributes: SoundActivity(kind: kind, pcName: pcName), content: .init(state: state, staleDate: nil)).id
        } catch {
            Self.log.notice("nothing on the lock screen: \((error as NSError).code, privacy: .public)")
        }
    }

    func end() {
        shown = nil
        guard let activity else { return }
        self.activity = nil
        Task { await Self.take(activity) }
    }

    private nonisolated static func put(_ state: SoundActivity.ContentState, on id: String) async {
        await Activity<SoundActivity>.activities.first { $0.id == id }?.update(.init(state: state, staleDate: nil))
    }

    private nonisolated static func take(_ id: String) async {
        await Activity<SoundActivity>.activities.first { $0.id == id }?.end(nil, dismissalPolicy: .immediate)
    }
}
