// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkShared
import Observation

/// The desk clock's to-do list, in the app's own folder: never sent to a PC, never in a backup.
@MainActor
@Observable
final class DeskTaskStore {
    static let shared = DeskTaskStore(file: standardFile, reminders: standardReminders)

    private static var isMadeUp: Bool {
        #if DEBUG
        ScreenStates.isActive
        #else
        false
        #endif
    }

    private static var standardFile: URL? {
        isMadeUp ? nil : Folders.standard.data.appending(path: "desk-tasks.json", directoryHint: .notDirectory)
    }

    private static var standardReminders: (any DeskReminding)? { isMadeUp ? nil : DeskReminders() }

    private(set) var tasks: [DeskTask] = []
    /// The last tasks taken off, for Undo.
    private(set) var removed: [(index: Int, task: DeskTask)] = []

    @ObservationIgnored private let kept: KeptFile<[DeskTask]>
    /// What's in the file is in `tasks`.
    @ObservationIgnored private var isLoaded = false
    @ObservationIgnored private let reminders: (any DeskReminding)?

    init(file: URL?, reminders: (any DeskReminding)? = nil) {
        kept = KeptFile(file, empty: [])
        self.reminders = reminders
        load()
    }

    /// Reads the list if that didn't work yet. What was added meanwhile comes after it.
    private func load() {
        guard !isLoaded, let before = kept.value else { return }
        isLoaded = true
        tasks = before + tasks.filter { task in !before.contains { $0.id == task.id } }
    }

    var open: Int { tasks.count { !$0.isDone } }

    /// Whose reminder waits for an answer.
    func due(at now: Date) -> DeskTask? { tasks.first { $0.isDue(at: now) } }

    @discardableResult
    func add(_ text: String, due: WallTime? = nil, rings: Bool = false) -> Bool {
        let clean = DeskTasks.clean(text)
        guard !clean.isEmpty else { return false }
        change { $0.append(DeskTask(text: clean, due: due, rings: rings && due != nil)) }
        return true
    }

    func edit(_ id: UUID, text: String, due: WallTime?, rings: Bool) {
        let clean = DeskTasks.clean(text)
        update(id) { task in
            if !clean.isEmpty { task.text = clean }
            task.set(due, rings: rings)
        }
    }

    func toggle(_ id: UUID, at now: Date = .now) { update(id) { $0.toggle(at: now) } }
    func answer(_ id: UUID) { update(id) { $0.answer() } }
    func snooze(_ id: UUID, at now: Date = .now) { update(id) { $0.snooze(from: now) } }

    func remove(_ ids: Set<UUID>) {
        let gone = tasks.enumerated().filter { ids.contains($0.element.id) }.map { (index: $0.offset, task: $0.element) }
        guard !gone.isEmpty else { return }
        removed = gone
        change { $0.removeAll { ids.contains($0.id) } }
    }

    func clearDone() { remove(Set(tasks.filter(\.isDone).map(\.id))) }

    /// Puts back what was taken off last, where it was.
    func undo() {
        let back = removed
        removed = []
        change { tasks in
            for (index, task) in back where !tasks.contains(where: { $0.id == task.id }) { tasks.insert(task, at: min(index, tasks.count)) }
        }
    }

    /// Moves open tasks; `offsets` count among them.
    func move(_ offsets: IndexSet, to place: Int) {
        change { tasks in
            var open = tasks.filter { !$0.isDone }
            let moving = offsets.compactMap { open.indices.contains($0) ? open[$0] : nil }
            let target = place - offsets.count { $0 < place }
            open.removeAll { task in moving.contains { $0.id == task.id } }
            open.insert(contentsOf: moving, at: min(max(target, 0), open.count))
            tasks = open + tasks.filter(\.isDone)
        }
    }

    func clearDaily(at now: Date = .now) {
        let left = DeskTasks.clearedDaily(tasks, at: now)
        if left.count != tasks.count { change { $0 = left } }
    }

    private func update(_ id: UUID, _ edit: (inout DeskTask) -> Void) {
        change { tasks in
            guard let index = tasks.firstIndex(where: { $0.id == id }) else { return }
            edit(&tasks[index])
        }
    }

    private func change(_ edit: (inout [DeskTask]) -> Void) {
        load()
        var next = tasks
        edit(&next)
        guard next != tasks else { return }
        tasks = next
        // Without the rest of the list, its reminders would be taken for deleted ones.
        guard isLoaded else { return }
        _ = try? kept.change { [next] in $0 = next }
        reminders?.schedule(next)
    }
}

/// Reminds of tasks also while the app isn't running.
@MainActor
protocol DeskReminding {
    func schedule(_ tasks: [DeskTask])
}
