// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import ActivityKit
import Foundation
import NectarlinkCore
import os

/// Where Live Activities are: iOS, or a list in a test.
@MainActor
protocol ActivityBoard {
    /// What's showing, by its ID: also from before the app was started again.
    var shown: [(id: String, attributes: TaskAttributes, state: TaskAttributes.ContentState)] { get }
    func start(_ attributes: TaskAttributes, _ state: TaskAttributes.ContentState, staleAt: Date) throws
    func update(_ id: String, _ state: TaskAttributes.ContentState, staleAt: Date?) async
    /// Nil leaves nothing on the Lock Screen.
    func end(_ id: String, _ state: TaskAttributes.ContentState?, goneAt: Date?) async
}

/// Shows what the PCs are busy with as Live Activities, and never more than is known: once the
/// app sleeps nobody tells it that a task ended, so the clock stops and it says so.
@MainActor
final class TaskActivities {
    /// iOS calls it stale after this, should the app be stopped without a word. Renewed while it runs.
    static let trust: TimeInterval = 15 * 60
    /// The end stays on the Lock Screen this long.
    static let afterglow: TimeInterval = 30 * 60

    private let board: any ActivityBoard
    private let clock: @MainActor () -> Date
    /// After a PC is back, how long it has to speak of a task it had.
    private let patience: Duration
    /// When each running one was last spoken of.
    private var heard: [String: Date] = [:]
    /// Ended here. iOS may not have heard yet, and nothing said later may undo it.
    private var over: Set<String> = []
    private var checks: [String: Task<Void, Never>] = [:]
    /// PCs that are connected: a link that only takes another way isn't a PC that's back.
    private var online: Set<String> = []
    private var renewing: Task<Void, Never>?
    /// The last thing asked of iOS: updates must arrive in order.
    private var latest: Task<Void, Never>?
    private static let log = Logger(subsystem: "app.nectarlink", category: "activities")

    init(board: any ActivityBoard = SystemActivityBoard(), patience: Duration = .seconds(30), clock: @escaping @MainActor () -> Date = { .now }) {
        self.board = board
        self.patience = patience
        self.clock = clock
    }

    /// A PC said something about a task.
    func note(_ task: TaskNotify, from pc: String, named pcName: String) {
        let now = clock(), elapsed = TimeInterval(task.elapsedMs) / 1000
        let known = open.first { $0.attributes.pc == pc && $0.attributes.task == task.id }
        guard task.active else {
            guard let known else { return }
            heard[known.id] = nil
            over.insert(known.id)
            // Without a code, watching was called off: there's nothing to say.
            let last = task.exitCode.map { TaskAttributes.ContentState(phase: .ended(took: elapsed, exitCode: $0), heard: now) }
            let gone = last == nil ? nil : now.addingTimeInterval(Self.afterglow)
            inOrder { [board] in await board.end(known.id, last, goneAt: gone) }
            return
        }
        let state = TaskAttributes.ContentState(phase: .running(since: now.addingTimeInterval(-elapsed)), heard: now)
        if let known {
            heard[known.id] = now
            inOrder { [board] in await board.update(known.id, state, staleAt: now.addingTimeInterval(Self.trust)) }
        } else {
            do {
                let attributes = TaskAttributes(pc: pc, pcName: pcName, task: task.id, title: task.title)
                try board.start(attributes, state, staleAt: now.addingTimeInterval(Self.trust))
                for one in open where one.attributes.pc == pc && one.attributes.task == task.id { heard[one.id] = now }
            } catch {
                // Turned off in Settings, too many of them, or the app isn't on screen.
                Self.log.notice("no Live Activity: \(String(describing: error), privacy: .public)")
            }
        }
        renew()
    }

    /// The core goes to sleep: from now on nobody says when a task ends.
    func fallAsleep() {
        renewing?.cancel()
        renewing = nil
        for check in checks.values { check.cancel() }
        checks = [:]
        online = []
        for one in running {
            let state = TaskAttributes.ContentState(phase: .unheard(since: one.since, heard: one.state.heard), heard: one.state.heard)
            heard[one.id] = nil
            inOrder { [board] in await board.update(one.id, state, staleAt: nil) }
        }
    }

    /// Everything asked of iOS so far has arrived there.
    func settled() async {
        await latest?.value
    }

    /// A PC is back: it says again what still runs, and what ended meanwhile. A task it doesn't
    /// speak of is over, only nobody knows how.
    func connected(_ pc: String) {
        guard online.insert(pc).inserted else { return }
        let since = clock()
        checks[pc] = Task { [weak self, patience] in
            guard (try? await Task.sleep(for: patience)) != nil, let self else { return }
            checks[pc] = nil
            for one in open where one.attributes.pc == pc && (heard[one.id] ?? .distantPast) < since { take(one.id) }
        }
    }

    func disconnected(_ pc: String) {
        online.remove(pc)
        checks[pc]?.cancel()
        checks[pc] = nil
    }

    /// The PC was unpaired.
    func forget(_ pc: String) {
        disconnected(pc)
        for one in board.shown where one.attributes.pc == pc { take(one.id) }
    }

    private func take(_ id: String) {
        heard[id] = nil
        over.insert(id)
        inOrder { [board] in await board.end(id, nil, goneAt: nil) }
    }

    /// What hasn't ended.
    private var open: [(id: String, attributes: TaskAttributes, state: TaskAttributes.ContentState)] {
        board.shown.filter { one in
            if case .ended = one.state.phase { return false }
            return !over.contains(one.id)
        }
    }

    private var running: [(id: String, since: Date, state: TaskAttributes.ContentState)] {
        open.compactMap { one in
            guard case .running(let since) = one.state.phase else { return nil }
            return (one.id, since, one.state)
        }
    }

    /// While the app is awake and connected, a task that runs is known to run.
    private func renew() {
        guard renewing == nil else { return }
        renewing = Task { [weak self] in
            while (try? await Task.sleep(for: .seconds(Self.trust / 2))) != nil {
                guard let self else { return }
                let now = clock()
                for one in running where heard[one.id] != nil {
                    let state = TaskAttributes.ContentState(phase: one.state.phase, heard: now)
                    inOrder { [board] in await board.update(one.id, state, staleAt: now.addingTimeInterval(Self.trust)) }
                }
            }
        }
    }

    private func inOrder(_ work: @escaping @MainActor () async -> Void) {
        let earlier = latest
        latest = Task {
            await earlier?.value
            await work()
        }
    }
}

/// iOS's own.
@MainActor
struct SystemActivityBoard: ActivityBoard {
    var shown: [(id: String, attributes: TaskAttributes, state: TaskAttributes.ContentState)] {
        Activity<TaskAttributes>.activities
            .filter { $0.activityState == .active || $0.activityState == .stale }
            .map { ($0.id, $0.attributes, $0.content.state) }
    }

    func start(_ attributes: TaskAttributes, _ state: TaskAttributes.ContentState, staleAt: Date) throws {
        _ = try Activity.request(attributes: attributes, content: ActivityContent(state: state, staleDate: staleAt))
    }

    func update(_ id: String, _ state: TaskAttributes.ContentState, staleAt: Date?) async {
        await Self.activity(id)?.update(ActivityContent(state: state, staleDate: staleAt))
    }

    func end(_ id: String, _ state: TaskAttributes.ContentState?, goneAt: Date?) async {
        let content = state.map { ActivityContent(state: $0, staleDate: nil) }
        await Self.activity(id)?.end(content, dismissalPolicy: goneAt.map { .after($0) } ?? .immediate)
    }

    private nonisolated static func activity(_ id: String) -> Activity<TaskAttributes>? {
        Activity<TaskAttributes>.activities.first { $0.id == id }
    }
}
