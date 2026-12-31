// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Testing
@testable import NectarLink

@MainActor
@Suite("Live Activities for a PC's tasks")
struct TaskActivitiesTests {
    final class Board: ActivityBoard {
        struct Off: Error {}
        var isOff = false
        var shown: [(id: String, attributes: TaskAttributes, state: TaskAttributes.ContentState)] = []
        var gone: [String: Date?] = [:]
        var stale: [String: Date?] = [:]

        func start(_ attributes: TaskAttributes, _ state: TaskAttributes.ContentState, staleAt: Date) throws {
            if isOff { throw Off() }
            shown.append((attributes.task, attributes, state))
            stale[attributes.task] = staleAt
        }
        func update(_ id: String, _ state: TaskAttributes.ContentState, staleAt: Date?) async {
            guard let index = shown.firstIndex(where: { $0.id == id }) else { return }
            shown[index].state = state
            stale[id] = staleAt
        }
        func end(_ id: String, _ state: TaskAttributes.ContentState?, goneAt: Date?) async {
            guard let index = shown.firstIndex(where: { $0.id == id }) else { return }
            if let state { shown[index].state = state } else { shown.remove(at: index) }
            gone[id] = goneAt
        }
    }

    private let board = Board()
    private let now = Date(timeIntervalSince1970: 1_790_000_000)

    private func activities() -> TaskActivities { TaskActivities(board: board, patience: .milliseconds(20)) { [now] in now } }

    private func task(_ id: String = "t", active: Bool = true, elapsed: UInt64 = 60_000, code: Int32? = nil) -> TaskNotify {
        TaskNotify(id: id, title: "cargo test", active: active, elapsedMs: elapsed, exitCode: code)
    }

    @Test func showsATaskAndHowItEnded() async {
        let activities = activities()
        activities.note(task(), from: "a", named: "Studio PC")
        #expect(board.shown.first?.state.phase == .running(since: now.addingTimeInterval(-60)))
        // Said again after a reconnect: still one.
        activities.note(task(elapsed: 90_000), from: "a", named: "Studio PC")
        await activities.settled()
        #expect(board.shown.count == 1 && board.shown[0].state.phase == .running(since: now.addingTimeInterval(-90)))
        activities.note(task(active: false, elapsed: 252_000, code: 1), from: "a", named: "Studio PC")
        await activities.settled()
        #expect(board.shown[0].state.phase == .ended(took: 252, exitCode: 1))
        #expect(board.gone["t"] == now.addingTimeInterval(TaskActivities.afterglow))
    }

    @Test func watchingThatWasCalledOffLeavesNothing() async {
        let activities = activities()
        activities.note(task(), from: "a", named: "Studio PC")
        activities.note(task(active: false), from: "a", named: "Studio PC")
        await activities.settled()
        #expect(board.shown.isEmpty)
        // One that ended before this iPhone heard of it is the notification's business.
        activities.note(task("other", active: false, code: 0), from: "a", named: "Studio PC")
        #expect(board.shown.isEmpty)
    }

    /// Asleep, the app hears of no end: no clock may go on as if it did.
    @Test func theClockStopsWhenTheAppSleeps() async {
        let activities = activities()
        activities.note(task(), from: "a", named: "Studio PC")
        #expect(board.stale["t"] == now.addingTimeInterval(TaskActivities.trust))
        activities.fallAsleep()
        await activities.settled()
        #expect(board.shown[0].state.phase == .unheard(since: now.addingTimeInterval(-60), heard: now))
        activities.note(task(), from: "a", named: "Studio PC")
        await activities.settled()
        #expect(board.shown[0].state.phase == .running(since: now.addingTimeInterval(-60)))
        // Stopped without a word, iOS says that it's stale.
        #expect(board.shown[0].state.shown(isStale: true) == .unheard(since: now.addingTimeInterval(-60), heard: now))
    }

    @Test func aTaskThePCNoLongerSpeaksOfIsTakenAway() async throws {
        let activities = activities()
        for id in ["old", "still", "done"] { activities.note(task(id), from: "a", named: "Studio PC") }
        activities.note(task("elsewhere"), from: "b", named: "Laptop")
        activities.note(task("done", active: false, code: 0), from: "a", named: "Studio PC")
        activities.fallAsleep()
        activities.connected("a")
        activities.note(task("still"), from: "a", named: "Studio PC")
        for _ in 0..<400 where board.shown.count > 3 { try await Task.sleep(for: .milliseconds(5)) }
        #expect(Set(board.shown.map(\.id)) == ["still", "done", "elsewhere"])
        activities.forget("a")
        await activities.settled()
        #expect(board.shown.map(\.id) == ["elsewhere"])
    }

    /// From Wi-Fi to the relay and back: the PC says nothing again, and nothing ended.
    @Test func anotherWayToThePCEndsNothing() async throws {
        let activities = activities()
        activities.connected("a")
        activities.note(task(), from: "a", named: "Studio PC")
        activities.connected("a")
        try await Task.sleep(for: .milliseconds(80))
        await activities.settled()
        #expect(board.shown.count == 1)
    }

    @Test func aRefusalBreaksNothing() {
        board.isOff = true
        activities().note(task(), from: "a", named: "Studio PC")
        #expect(board.shown.isEmpty)
    }

    @Test func iOSMayShowThem() {
        #expect(Bundle.main.object(forInfoDictionaryKey: "NSSupportsLiveActivities") as? Bool == true)
    }

    @Test func saysHowLongItTook() {
        #expect(TaskWords.took(252).contains("4") && TaskWords.took(252).contains("12"))
        #expect(TaskWords.took(7_260).contains("2") && !TaskWords.took(7_265).contains("5"))
        #expect(TaskWords.symbol(.ended(took: 1, exitCode: 2)) != TaskWords.symbol(.ended(took: 1, exitCode: 0)))
    }
}
