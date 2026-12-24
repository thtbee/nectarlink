// SPDX-License-Identifier: GPL-3.0-or-later
import ActivityKit
import Foundation
import os

/// Keeps the lock screen's display of the microphone or the recorder as it really is.
@MainActor
final class SoundLive {
    private var activity: Activity<SoundActivity>?
    private var shown: SoundActivity.ContentState?
    private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    /// What an app that iOS closed left on the lock screen.
    static func clearOld() {
        for old in Activity<SoundActivity>.activities { Task { await old.end(nil, dismissalPolicy: .immediate) } }
    }

    func show(_ kind: SoundActivity.Kind, pcName: String, _ state: SoundActivity.ContentState) {
        guard state != shown else { return }
        shown = state
        if let activity {
            Task { await activity.update(.init(state: state, staleDate: nil)) }
            return
        }
        // Turned off by the user in Settings: the app's own page and iOS's orange dot still say it.
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        do {
            activity = try Activity.request(attributes: SoundActivity(kind: kind, pcName: pcName), content: .init(state: state, staleDate: nil))
        } catch {
            Self.log.notice("nothing on the lock screen: \((error as NSError).code, privacy: .public)")
        }
    }

    func end() {
        shown = nil
        guard let activity else { return }
        self.activity = nil
        Task { await activity.end(nil, dismissalPolicy: .immediate) }
    }
}
