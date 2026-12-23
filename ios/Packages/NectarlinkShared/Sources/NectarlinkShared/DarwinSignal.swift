// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import notify

/// A poke between the app and its extensions. It carries nothing and only reaches a process
/// that runs right now.
public enum DarwinSignal {
    public static func post(_ name: String) {
        notify_post(name)
    }

    /// Calls `received` on the main queue for each poke, until the result is let go.
    public static func listen(to name: String, _ received: @escaping @MainActor @Sendable () -> Void) -> Listening? {
        var token: Int32 = 0
        let status = notify_register_dispatch(name, &token, .main) { _ in
            MainActor.assumeIsolated { received() }
        }
        guard status == UInt32(NOTIFY_STATUS_OK) else { return nil }
        return Listening(token: token)
    }

    public final class Listening: Sendable {
        private let token: Int32

        init(token: Int32) {
            self.token = token
        }

        deinit {
            notify_cancel(token)
        }
    }
}
