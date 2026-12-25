// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// How long a talk has been going, over pauses.
struct SlideTimer: Equatable, Sendable {
    private var before: TimeInterval = 0
    private(set) var startedAt: Date?

    var isRunning: Bool { startedAt != nil }
    var isUsed: Bool { isRunning || before > 0 }

    func elapsed(at now: Date) -> TimeInterval {
        before + max(0, startedAt.map { now.timeIntervalSince($0) } ?? 0)
    }

    mutating func start(at now: Date) {
        if startedAt == nil { startedAt = now }
    }

    mutating func pause(at now: Date) {
        before = elapsed(at: now)
        startedAt = nil
    }

    mutating func reset() {
        before = 0
        startedAt = nil
    }

    /// "4:07", or "1:02:09" from an hour on.
    static func text(_ elapsed: TimeInterval) -> String {
        let seconds = Int(max(0, elapsed))
        let format = Duration.TimeFormatStyle(pattern: seconds >= 3600 ? .hourMinuteSecond : .minuteSecond)
        return Duration.seconds(seconds).formatted(format)
    }
}
