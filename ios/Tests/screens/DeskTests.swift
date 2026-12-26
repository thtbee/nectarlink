// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation
import Testing
@testable import NectarLink

@Suite("The desk clock's to-do list")
@MainActor
struct DeskTaskTests {
    private let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return calendar
    }()

    private func at(_ hour: Int, _ minute: Int = 0, day: Int = 10) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: 3, day: day, hour: hour, minute: minute))!
    }

    @Test("text becomes one line, not too long, and an empty one no task")
    func clean() {
        #expect(DeskTasks.clean("  Buy\n\tmilk  \u{0007} now ") == "Buy milk now")
        #expect(DeskTasks.clean(" \n ").isEmpty)
        #expect(DeskTasks.clean(String(repeating: "👩‍👩‍👧", count: 300)).count == DeskTasks.longest)
        let store = DeskTaskStore(file: nil)
        #expect(!store.add("  "))
        #expect(store.tasks.isEmpty)
    }

    @Test("a reminder comes at its time on the wall, also in another time zone")
    func wallTime() {
        let time = WallTime(at(7, 30), in: calendar)
        var tokyo = calendar
        tokyo.timeZone = TimeZone(identifier: "Asia/Tokyo")!
        #expect(tokyo.component(.hour, from: time.date(in: tokyo)) == 7)
        #expect(time.date(in: tokyo) != time.date(in: calendar))
    }

    @Test("it reminds until answered, again after ten minutes when put off, and not once ticked")
    func reminding() {
        var task = DeskTask(text: "Bread", due: WallTime(at(8), in: calendar))
        #expect(!task.isDue(at: at(7, 59), in: calendar))
        #expect(task.isDue(at: at(8), in: calendar))
        task.snooze(from: at(8, 1))
        #expect(!task.isDue(at: at(8, 5), in: calendar) && task.isDue(at: at(8, 11), in: calendar))
        #expect(task.shownTime(in: calendar) == at(8, 11))
        task.answer()
        #expect(!task.isDue(at: at(9), in: calendar))
        #expect(task.shownTime(in: calendar) == at(8))
        task.set(WallTime(at(10), in: calendar), rings: true)
        #expect(task.isDue(at: at(10), in: calendar), "another time reminds anew")
        task.toggle(at: at(10, 1), in: calendar)
        #expect(!task.isDue(at: at(11), in: calendar) && task.shownTime(in: calendar) == nil)
        task.toggle(at: at(11), in: calendar)
        #expect(!task.isDue(at: at(11, 5), in: calendar), "not again the moment it's back")
        task.set(nil, rings: true)
        #expect(!task.rings)
    }

    @Test("tasks move among the open ones, go and come back where they were")
    func order() {
        let store = DeskTaskStore(file: nil)
        for name in ["a", "b", "c", "d"] { store.add(name) }
        store.toggle(store.tasks[1].id, at: at(9))
        #expect(DeskTasks.ordered(store.tasks).map(\.text) == ["a", "c", "d", "b"])
        store.move(IndexSet(integer: 0), to: 3)
        #expect(DeskTasks.ordered(store.tasks).map(\.text) == ["c", "d", "a", "b"])
        store.remove([store.tasks[1].id])
        #expect(store.tasks.map(\.text) == ["c", "a", "b"])
        store.undo()
        #expect(store.tasks.map(\.text) == ["c", "d", "a", "b"])
        store.undo()
        #expect(store.tasks.count == 4)
        store.clearDone()
        #expect(store.tasks.map(\.text) == ["c", "d", "a"])
        #expect(store.open == 3)
    }

    @Test("done ones go early in the morning")
    func daily() {
        var done = DeskTask(text: "yesterday")
        done.doneAt = at(23, day: 9)
        var night = DeskTask(text: "at night")
        night.doneAt = at(5)
        let tasks = [done, night, DeskTask(text: "open")]
        #expect(DeskTasks.clearedDaily(tasks, at: at(3), in: calendar).count == 3)
        #expect(DeskTasks.clearedDaily(tasks, at: at(8), in: calendar).map(\.text) == ["at night", "open"])
    }

    @Test("how a time is written and how much it stands out")
    func times() {
        let now = at(8)
        let german = Locale(identifier: "de_DE")
        #expect(DeskTasks.text(at(9, 5), at: now, in: calendar, locale: german) == "09:05" || DeskTasks.text(at(9, 5), at: now, in: calendar, locale: german) == "9:05")
        #expect(DeskTasks.text(at(9, day: 12), at: now, in: calendar, locale: german).contains("Do"))
        #expect(DeskTasks.text(at(9, day: 30), at: now, in: calendar, locale: german).contains("30"))
        #expect(DeskTasks.tone(at(8, 30), at: now) == .soon)
        #expect(DeskTasks.tone(at(12), at: now) == .later)
        #expect(DeskTasks.tone(at(7), at: now) == .overdue)
    }

    @Test("the list is kept in a file of its own")
    func kept() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "desk-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = DeskTaskStore(file: file)
        store.add("Milk", due: WallTime(at(8), in: calendar), rings: true)
        #expect(DeskTaskStore(file: file).tasks == store.tasks)
        try Data("nonsense".utf8).write(to: file)
        #expect(DeskTaskStore(file: file).tasks.isEmpty)
    }

    private final class Reminders: DeskReminding {
        var scheduled: [[DeskTask]] = []
        func schedule(_ tasks: [DeskTask]) { scheduled.append(tasks) }
    }

    @Test("every change plans the reminders anew, and nothing else does")
    func planned() {
        let reminders = Reminders()
        let store = DeskTaskStore(file: nil, reminders: reminders)
        store.add("a")
        store.toggle(store.tasks[0].id)
        store.edit(UUID(), text: "nobody", due: nil, rings: false)
        store.clearDaily(at: .now)
        #expect(reminders.scheduled.count == 2)
    }
}

@Suite("The desk clock")
struct DeskClockTests {
    @Test("night goes over midnight, and a pick by hand holds until the clock changes")
    func night() {
        var style = DeskStyle()
        #expect(style.isNight(minute: 23 * 60) && style.isNight(minute: 60) && !style.isNight(minute: 12 * 60) && !style.isNight(minute: 7 * 60))
        (style.nightFrom, style.nightTo) = (60, 300)
        #expect(style.isNight(minute: 60) && !style.isNight(minute: 300))
        style.dimsAtNight = false
        #expect(!style.isNight(minute: 100))

        var night = DeskNight()
        night.clock(says: true)
        #expect(night.isNight)
        night.toggle()
        #expect(!night.isNight)
        night.clock(says: true)
        #expect(!night.isNight, "nothing changed")
        night.clock(says: false)
        night.clock(says: true)
        #expect(night.isNight)
    }

    @Test("what's lit moves a little each minute and comes back")
    func drift() {
        let path = (0..<DeskDrift.steps).map { DeskDrift.offset(minute: $0) }
        #expect(Set(path.map { "\($0.width) \($0.height)" }).count > 10)
        #expect(path.allSatisfy { abs($0.width) <= DeskDrift.width && abs($0.height) <= DeskDrift.height })
        #expect(DeskDrift.offset(minute: 3) == DeskDrift.offset(minute: 3 + DeskDrift.steps))
    }

    @Test("the time is as big as there's room for, and smaller beside the list")
    func size() {
        let upright = CGSize(width: 402, height: 780), sideways = CGSize(width: 750, height: 380)
        func points(_ room: CGSize, _ isSideways: Bool, _ hasCompany: Bool, stacked: Bool = false) -> Double {
            DeskClockSize.points(in: room, face: .sans, extra: 0, isStacked: stacked, isSideways: isSideways, hasCompany: hasCompany)
        }
        #expect(points(upright, false, false) * 2.65 <= 402)
        #expect(points(upright, false, false, stacked: true) > points(upright, false, false))
        #expect(points(sideways, true, true) < points(sideways, true, false))
        #expect(points(.zero, false, false) == 0)
    }

    @Test("12 and 24 hours, as the iPhone has them")
    func hours() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        let evening = Date(timeIntervalSince1970: 19 * 3600 + 300), midnight = Date(timeIntervalSince1970: 0)
        let english = DeskTime(evening, locale: Locale(identifier: "en_US"), calendar: calendar)
        #expect(english.hour == "7" && english.minute == "05" && english.half != nil)
        #expect(DeskTime(midnight, locale: Locale(identifier: "en_US"), calendar: calendar).hour == "12")
        let german = DeskTime(midnight, locale: Locale(identifier: "de_DE"), calendar: calendar)
        #expect(german.hour == "00" && german.half == nil)
    }
}
