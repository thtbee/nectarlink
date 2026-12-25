// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Observation

/// The Timeline's list: what's looked for, what was read, and reading on.
@MainActor
@Observable
final class TimelineModel {
    /// What's being looked for. A new one starts the list over.
    struct Filter: Hashable, Sendable {
        var kind: TimelineKind?
        var pc: String?
        var search = ""

        var isEverything: Bool { kind == nil && pc == nil && query == nil }
        var query: String? {
            let text = search.trimmingCharacters(in: .whitespacesAndNewlines)
            return text.isEmpty ? nil : text
        }
    }

    struct Day: Identifiable, Equatable {
        let id: Int64
        let title: String
        var entries: [TimelineEntry]
    }

    var filter = Filter()
    private(set) var entries: [TimelineEntry] = []
    private(set) var hasMore = false
    /// The filter the list was read for; nil before the first read.
    private(set) var loaded: Filter?
    private(set) var isLoadingMore = false

    nonisolated static let pageSize: UInt32 = 50

    typealias Page = @Sendable (Filter, _ offset: UInt32) async -> TimelinePage?

    /// Reads the list again, as far as it was shown: it neither jumps back to its first page nor
    /// keeps a row that's gone.
    func read(_ page: Page) async {
        let wanted = filter
        let again = loaded == wanted
        if let loaded, loaded.search != wanted.search {
            // Waits for the next letter before it searches.
            try? await Task.sleep(for: .milliseconds(200))
            if Task.isCancelled { return }
        }
        let count = again ? entries.count : 1
        var read: [TimelineEntry] = []
        var offset: UInt32 = 0
        var more = false
        repeat {
            guard let next = await page(wanted, offset) else {
                // The core isn't running, or the read failed. What's right for this filter stays.
                if offset > 0 { break }
                if !again {
                    entries = []
                    hasMore = false
                    loaded = nil
                }
                return
            }
            if Task.isCancelled { return }
            read = Self.append(next.items, to: read)
            offset += UInt32(next.items.count)
            more = next.hasMore && !next.items.isEmpty
        } while more && read.count < count
        guard filter == wanted else { return }
        entries = read
        hasMore = more
        loaded = wanted
    }

    func readMore(_ page: Page) async {
        guard hasMore, !isLoadingMore, let wanted = loaded else { return }
        isLoadingMore = true
        defer { isLoadingMore = false }
        guard let next = await page(wanted, UInt32(entries.count)), loaded == wanted else { return }
        entries = Self.append(next.items, to: entries)
        hasMore = next.hasMore && !next.items.isEmpty
    }

    /// Gone from the list at once; the read that follows settles the rest.
    func remove(_ id: Int64) { entries.removeAll { $0.id == id } }

    /// The list in groups by day.
    func days(now: Date = .now, calendar: Calendar = .current) -> [Day] {
        var days: [Day] = []
        for entry in entries {
            let title = HistoryText.day(entry.timestamp, now: now, calendar: calendar)
            if days.last?.title == title {
                days[days.count - 1].entries.append(entry)
            } else {
                days.append(Day(id: entry.id, title: title, entries: [entry]))
            }
        }
        return days
    }

    /// Each entry once: paging by offset repeats a row when the timeline changed between pages.
    static func append(_ page: [TimelineEntry], to shown: [TimelineEntry]) -> [TimelineEntry] {
        var ids = Set(shown.map(\.id))
        return shown + page.filter { ids.insert($0.id).inserted }
    }
}
