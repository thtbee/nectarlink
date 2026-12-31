// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import Synchronization

enum KeyModifier: String, CaseIterable, Sendable {
    case ctrl, alt, shift, win
}

enum SlideCommand: String, Sendable {
    case next, previous, start, stop, black
}

enum TouchStep: Sendable {
    case down, move, up
}

enum MagnifyStep: String, CaseIterable, Sendable {
    case out, off, `in`
}

/// One input for a PC (`docs/protocol/remote.md`).
enum RemoteInput: Equatable, Sendable {
    case move(dx: Double, dy: Double)
    case scroll(dx: Double, dy: Double)
    case laser(x: Double, y: Double)
    case laserOff
    case button(MouseButton, ButtonAction)
    case gesture(PCGesture)
    case text(String)
    /// Dictated: a sentence somebody said is still wanted after the PC hung for a while.
    case said(String)
    case key(String, [KeyModifier])
    case slide(SlideCommand)
    case magnify(MagnifyStep)
    /// The controller as it is now. An `isUpdate` (a stick moved, or the regular repeat) gives
    /// way to a newer one; a button's press and release each go.
    case pad(PadState, isUpdate: Bool)
    case padOff
    /// A finger on the PC's picture, where it is there.
    case touch(TouchStep, ScreenPoint)
    /// The wheel at a place on the PC's picture, in notches.
    case scrollAt(ScreenPoint, dx: Double, dy: Double)
    /// A key of the PC's picture (`docs/protocol/mirror.md` §4): "recents" is Task View.
    case screenKey(String)

    /// This input with `later` in it, when the two can go as one: movement adds up, and of the
    /// laser's places only the last counts.
    func merged(with later: RemoteInput) -> RemoteInput? {
        switch (self, later) {
        case let (.move(ax, ay), .move(bx, by)): .move(dx: ax + bx, dy: ay + by)
        case let (.scroll(ax, ay), .scroll(bx, by)): .scroll(dx: ax + bx, dy: ay + by)
        case (.laser, .laser), (.pad(_, isUpdate: true), .pad(_, isUpdate: true)), (.touch(.move, _), .touch(.move, _)): later
        case let (.scrollAt(_, ax, ay), .scrollAt(place, bx, by)): .scrollAt(place, dx: ax + bx, dy: ay + by)
        default: nil
        }
    }

    /// Whether more of the same may still go into it while it waits.
    var isUpdate: Bool {
        switch self {
        case .move, .scroll, .laser, .pad(_, isUpdate: true), .touch(.move, _), .scrollAt: true
        default: false
        }
    }

    /// Goes out without the PC saying whether it took it.
    var isUnanswered: Bool {
        switch self {
        case .touch, .scrollAt, .screenKey: true
        default: isUpdate
        }
    }

    var isTyping: Bool {
        switch self {
        case .text, .said, .key: true
        default: false
        }
    }

    /// Goes even when the PC hung for a while: without it a button or the laser would stay on.
    var goesLate: Bool {
        switch self {
        case .button(_, .up), .laserOff, .padOff, .gesture(.switcherDone), .said, .touch(.up, _): true
        default: false
        }
    }
}

/// Which waiting input is too late to send. Input goes out one at a time, each once the PC
/// answered the one before, so while a PC hangs a held Delete piles up here, and all of it would
/// run the moment the PC is back. What waited behind a send that took `stuck` or longer isn't
/// sent any more. A long queue the PC answers steadily is never late, however long its end waits.
struct InputBacklog: Sendable {
    /// Longer than a hiccup of the Wi-Fi, short enough that nobody still means the key.
    static let stuck: TimeInterval = 1.5

    private var waitingSince: TimeInterval = 0
    private var lateBefore = -TimeInterval.infinity

    mutating func sending(at now: TimeInterval) { waitingSince = now }

    /// The PC answered, or the send failed.
    mutating func answered(at now: TimeInterval) {
        if now - waitingSince >= Self.stuck { lateBefore = now }
        waitingSince = now
    }

    /// Whether input queued at `time` waited behind a send that got stuck.
    func isLate(_ time: TimeInterval) -> Bool { time < lateBefore }
}

/// Counts input that wasn't sent, by reason, and says when a line for the activity log is due:
/// the first at once, then at most one every ten seconds with the count since.
struct InputDropLimiter: Sendable {
    static let every: TimeInterval = 10

    private var seen: [String: (loggedAt: TimeInterval, count: UInt64)] = [:]

    mutating func note(_ reason: String, at now: TimeInterval) -> UInt64? {
        guard var entry = seen[reason] else {
            seen[reason] = (now, 0)
            return 1
        }
        entry.count += 1
        guard now - entry.loggedAt >= Self.every else {
            seen[reason] = entry
            return nil
        }
        seen[reason] = (now, 0)
        return entry.count
    }
}

/// Sends input to one PC, in order, one at a time. While one is on its way the movements after
/// it add up, so a stalled link isn't followed by everything the finger did meanwhile. It runs
/// off the main thread: a busy screen never holds up the pointer, and sending never holds up the
/// screen.
final class RemoteQueue: Sendable {
    enum Outcome: Equatable, Sendable {
        case sent(RemoteInput)
        /// Waited behind a send that got stuck, so nobody means it any more.
        case late(RemoteInput)
        case failed(RemoteInput, reason: String)
    }

    private struct Waiting {
        var input: RemoteInput
        var queuedAt: TimeInterval
    }

    private struct State {
        var waiting: [Waiting] = []
        var isRunning = false
        var backlog = InputBacklog()
    }

    private let state = Mutex(State())
    private let send: @Sendable (RemoteInput) async throws -> Void
    /// A short word for the log, for an error `send` threw.
    private let reason: @Sendable (any Error) -> String
    private let report: @Sendable (Outcome) -> Void
    private let now: @Sendable () -> TimeInterval

    init(
        now: @escaping @Sendable () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        reason: @escaping @Sendable (any Error) -> String,
        report: @escaping @Sendable (Outcome) -> Void,
        send: @escaping @Sendable (RemoteInput) async throws -> Void
    ) {
        self.now = now
        self.reason = reason
        self.report = report
        self.send = send
    }

    func add(_ inputs: [RemoteInput]) {
        guard !inputs.isEmpty else { return }
        let time = now()
        let starts = state.withLock { state in
            for input in inputs { Self.append(Waiting(input: input, queuedAt: time), to: &state.waiting) }
            defer { state.isRunning = true }
            return !state.isRunning
        }
        guard starts else { return }
        Task.detached(priority: .high) { await self.run() }
    }

    func add(_ input: RemoteInput) { add([input]) }

    /// How many inputs wait now.
    var count: Int { state.withLock { $0.waiting.count } }

    /// Puts `next` into a waiting update of the same kind, or at the end. A click or a key keeps
    /// its place between the movements before and after it.
    private static func append(_ next: Waiting, to waiting: inout [Waiting]) {
        if next.input.isUpdate {
            for index in waiting.indices.reversed() {
                guard waiting[index].input.isUpdate else { break }
                if let merged = waiting[index].input.merged(with: next.input) {
                    waiting[index].input = merged
                    return
                }
            }
        }
        waiting.append(next)
    }

    private func run() async {
        while let next = take() {
            if next.late {
                report(.late(next.input))
                continue
            }
            do {
                try await send(next.input)
                answered()
                report(.sent(next.input))
            } catch {
                answered()
                report(.failed(next.input, reason: reason(error)))
            }
        }
    }

    private func take() -> (input: RemoteInput, late: Bool)? {
        let time = now()
        return state.withLock { state in
            guard !state.waiting.isEmpty else {
                state.isRunning = false
                return nil
            }
            let next = state.waiting.removeFirst()
            let late = state.backlog.isLate(next.queuedAt) && !next.input.goesLate
            if !late { state.backlog.sending(at: time) }
            return (next.input, late)
        }
    }

    private func answered() {
        let time = now()
        state.withLock { $0.backlog.answered(at: time) }
    }
}
