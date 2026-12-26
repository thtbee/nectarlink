// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// A time as a clock on the wall shows it: a reminder for 7:30 comes at 7:30 wherever the iPhone is.
struct WallTime: Codable, Hashable, Sendable {
    var year: Int
    var month: Int
    var day: Int
    var hour: Int
    var minute: Int

    init(_ date: Date, in calendar: Calendar = .current) {
        let parts = Self.gregorian(calendar).dateComponents([.year, .month, .day, .hour, .minute], from: date)
        year = parts.year ?? 2000
        month = parts.month ?? 1
        day = parts.day ?? 1
        hour = parts.hour ?? 0
        minute = parts.minute ?? 0
    }

    var components: DateComponents { DateComponents(year: year, month: month, day: day, hour: hour, minute: minute) }

    func date(in calendar: Calendar = .current) -> Date { Self.gregorian(calendar).date(from: components) ?? .distantFuture }

    /// Kept by the calendar everybody's files share, whichever the iPhone shows.
    private static func gregorian(_ calendar: Calendar) -> Calendar {
        var own = Calendar(identifier: .gregorian)
        own.timeZone = calendar.timeZone
        return own
    }
}

/// One task on the desk clock's list. It stays on this iPhone.
struct DeskTask: Codable, Identifiable, Equatable, Sendable {
    let id: UUID
    var text: String
    var doneAt: Date?
    /// When to remind.
    var due: WallTime?
    /// Rings like an alarm until it's stopped, instead of one short sound.
    var rings = false
    /// The reminder for `due` came and was answered.
    var isAnswered = false
    /// It comes again then.
    var snoozedUntil: Date?

    init(id: UUID = UUID(), text: String, due: WallTime? = nil, rings: Bool = false) {
        self.id = id
        self.text = text
        self.due = due
        self.rings = rings
    }

    var isDone: Bool { doneAt != nil }

    /// When it reminds next, also when that has passed and nobody answered.
    func reminds(in calendar: Calendar = .current) -> Date? {
        guard !isDone else { return nil }
        return snoozedUntil ?? (isAnswered ? nil : due?.date(in: calendar))
    }

    /// The time its line shows.
    func shownTime(in calendar: Calendar = .current) -> Date? { isDone ? nil : snoozedUntil ?? due?.date(in: calendar) }

    func isDue(at now: Date, in calendar: Calendar = .current) -> Bool { reminds(in: calendar).map { $0 <= now } ?? false }

    mutating func answer() {
        isAnswered = true
        snoozedUntil = nil
    }

    mutating func snooze(from now: Date) {
        isAnswered = true
        snoozedUntil = now.addingTimeInterval(DeskTasks.snooze)
    }

    mutating func toggle(at now: Date, in calendar: Calendar = .current) {
        if isDone {
            doneAt = nil
            // One whose time has passed doesn't remind again the moment it's back.
            if let due, due.date(in: calendar) <= now { isAnswered = true }
        } else {
            doneAt = now
            snoozedUntil = nil
        }
    }

    /// Another time or another sound: it reminds anew.
    mutating func set(_ next: WallTime?, rings: Bool) {
        if next != due {
            isAnswered = false
            snoozedUntil = nil
        }
        due = next
        self.rings = rings && next != nil
    }
}

/// What can be done with the list, apart from where it's kept and how it looks.
enum DeskTasks {
    static let longest = 200
    static let snooze: TimeInterval = 600
    /// Done tasks go at this hour when they're cleared each day: past midnight, before the morning.
    static let clearHour = 4

    /// One line, no longer than a task may be.
    static func clean(_ text: String) -> String {
        let line = text.split { $0.isWhitespace || $0.isNewline || $0.unicodeScalars.allSatisfy { $0.properties.generalCategory == .control } }
            .joined(separator: " ")
        return String(line.prefix(longest)).trimmingCharacters(in: .whitespaces)
    }

    /// Open tasks in the user's order, then the done ones, the last ticked first.
    static func ordered(_ tasks: [DeskTask]) -> [DeskTask] {
        tasks.filter { !$0.isDone } + tasks.filter(\.isDone).sorted { ($0.doneAt ?? .distantPast) > ($1.doneAt ?? .distantPast) }
    }

    /// Without the ones ticked before the last `clearHour`.
    static func clearedDaily(_ tasks: [DeskTask], at now: Date, in calendar: Calendar = .current) -> [DeskTask] {
        guard let last = calendar.nextDate(after: now, matching: DateComponents(hour: clearHour, minute: 0), matchingPolicy: .nextTime, direction: .backward)
        else { return tasks }
        return tasks.filter { task in task.doneAt.map { $0 >= last } ?? true }
    }

    enum Tone { case later, soon, overdue }

    /// Within the hour a time stands out.
    static func tone(_ due: Date, at now: Date) -> Tone {
        let minutes = (due.timeIntervalSince(now) / 60).rounded(.down)
        return minutes < -1 ? .overdue : minutes <= 60 ? .soon : .later
    }

    /// "7:30", "Tue 7:30" in the coming week, else with the date.
    static func text(_ due: Date, at now: Date, in calendar: Calendar = .current, locale: Locale = .current) -> String {
        var style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: calendar.timeZone).hour().minute()
        if !calendar.isDate(due, inSameDayAs: now) {
            let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: due)).day ?? 0
            style = (1..<7).contains(days) ? style.weekday(.abbreviated) : style.month(.abbreviated).day()
        }
        return due.formatted(style)
    }
}
