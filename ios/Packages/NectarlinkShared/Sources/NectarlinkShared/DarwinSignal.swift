// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// A knock between the app and its extensions. It carries nothing, reaches only processes
/// that run right now, and any app can send it: it means "look again", never more.
public struct DarwinSignal: Hashable, Sendable {
    /// Something new is in the outbox.
    public static let outbox = DarwinSignal(name: "app.nectarlink.outbox")
    /// The app said what became of something from the outbox.
    public static let outboxState = DarwinSignal(name: "app.nectarlink.outbox.state")

    public let name: String

    public init(name: String) {
        self.name = name
    }

    public func post() {
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true
        )
    }

    /// One element for each knock, from now until the stream is dropped. Several at once can
    /// arrive as one.
    public func stream() -> AsyncStream<Void> {
        AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
            let listener = Listener(signal: self) { continuation.yield() }
            continuation.onTermination = { _ in listener.stop() }
        }
    }

    private final class Listener: Sendable {
        private let signal: DarwinSignal
        private let heard: @Sendable () -> Void

        init(signal: DarwinSignal, heard: @escaping @Sendable () -> Void) {
            self.signal = signal
            self.heard = heard
            // Kept alive by the notification centre until `stop`, which lets go of it again.
            CFNotificationCenterAddObserver(
                CFNotificationCenterGetDarwinNotifyCenter(),
                Unmanaged.passRetained(self).toOpaque(),
                { _, observer, _, _, _ in
                    guard let observer else { return }
                    Unmanaged<Listener>.fromOpaque(observer).takeUnretainedValue().heard()
                },
                signal.name as CFString, nil, .deliverImmediately
            )
        }

        func stop() {
            let me = Unmanaged.passUnretained(self)
            CFNotificationCenterRemoveObserver(
                CFNotificationCenterGetDarwinNotifyCenter(), me.toOpaque(), CFNotificationName(signal.name as CFString), nil
            )
            me.release()
        }
    }
}
