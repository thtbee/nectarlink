// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import UIKit

/// Asks iOS for a little time after the app left the screen: seconds, never promised.
@MainActor
final class BackgroundTime {
    private var id = UIBackgroundTaskIdentifier.invalid

    /// How long iOS says there is. Only meaningful while the app is in the background.
    var remaining: Duration {
        let seconds = UIApplication.shared.backgroundTimeRemaining
        return .seconds(min(seconds, 30))
    }

    /// Does nothing when time was asked for already.
    func begin() {
        guard id == .invalid else { return }
        id = UIApplication.shared.beginBackgroundTask(withName: "app.nectarlink.close") { [weak self] in
            // iOS stops the app for good if this isn't given back at once.
            self?.end()
        }
    }

    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}
