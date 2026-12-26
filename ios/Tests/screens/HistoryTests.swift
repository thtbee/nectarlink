// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Testing

@testable import NectarLink

@Suite("Secrets")
struct SecretTextTests {
    @Test("codes, passwords, keys and card numbers are hidden", arguments: [
        "482913", "482-913", "G-482913", "Passw0rd!", "password: hunter22", "Your code is: 4829 PIN: 4829",
        "Passwort ist geheim12", "sk-abcdefghijklmnop1234", "ghp_abcdefghijklmnopqrst1234", "4242 4242 4242 4242",
        "aB3dE5fG7hJ9kL2m", "-----BEGIN OPENSSH PRIVATE KEY-----\nabc", "密码：abc12345",
    ])
    func secret(text: String) {
        #expect(SecretText.looksSecret(text))
    }

    @Test("ordinary text shows", arguments: [
        "", "Hello there", "https://nectarlink.org/v1.2.3?x=1", "Meeting moved to 15:30", "bee@example.com", "C:\\Users\\me\\file1.txt",
        "nectarlink-0.1.7", "2026-12-24", "Holiday2026", "4242 4242 4242 4241", "report_final-v2.pdf", "1234",
    ])
    func ordinary(text: String) {
        #expect(!SecretText.looksSecret(text))
    }

    @Test("a long document isn't a secret, whatever is in it")
    func long() {
        #expect(!SecretText.looksSecret(String(repeating: "word ", count: 1_000) + "password: hunter22"))
    }
}

@MainActor
@Suite("Timeline list")
struct TimelineModelTests {
    private func entry(_ id: Int64, at seconds: TimeInterval = 0) -> TimelineEntry {
        PreviewScreens.entry(id, .file, "\(id)", at: Date(timeIntervalSince1970: seconds), incoming: true)
    }

    private func page(_ all: [TimelineEntry], size: Int = 2) -> TimelineModel.Page {
        { _, offset in
            let items = Array(all.dropFirst(Int(offset)).prefix(size))
            return TimelinePage(items: items, hasMore: Int(offset) + items.count < all.count, total: UInt32(all.count))
        }
    }

    @Test("reads on page by page, and after a change as far as it was shown")
    func reading() async {
        let list = TimelineModel()
        let all = (1...5).map { entry($0) }
        await list.read(page(all))
        #expect(list.entries.map(\.id) == [1, 2] && list.hasMore)
        await list.readMore(page(all))
        #expect(list.entries.map(\.id) == [1, 2, 3, 4])
        await list.read(page([entry(9)] + all))
        #expect(list.entries.map(\.id) == [9, 1, 2, 3])
        await list.read(page([]))
        #expect(list.entries.isEmpty && !list.hasMore && list.loaded != nil)
    }

    @Test("nothing read isn't an empty Timeline")
    func failing() async {
        let list = TimelineModel()
        await list.read { _, _ in nil }
        #expect(list.loaded == nil)
        await list.read(page([entry(1)]))
        await list.read { _, _ in nil }
        #expect(list.entries.map(\.id) == [1])
    }

    @Test("a row that moved between pages shows once")
    func repeats() {
        #expect(TimelineModel.append([entry(2), entry(3)], to: [entry(1), entry(2)]).map(\.id) == [1, 2, 3])
    }

    @Test("rows are in groups by day")
    func days() async throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 3, day: 10, hour: 1)))
        let list = TimelineModel()
        let all = [entry(1, at: now.timeIntervalSince1970 - 60), entry(2, at: now.timeIntervalSince1970 - 7_200), entry(3, at: now.timeIntervalSince1970 - 9_000), entry(4, at: 0)]
        await list.read(page(all, size: 9))
        let days = list.days(now: now, calendar: calendar)
        #expect(days.map { $0.entries.map(\.id) } == [[1], [2, 3], [4]])
        #expect(days[0].title == HistoryText.day(Int64(now.timeIntervalSince1970), now: now, calendar: calendar))
    }

    @Test("the clipboard history is searched by text, device and the word for a picture")
    func clips() {
        let clips = [
            PreviewScreens.clip("a", "Honey Lane", at: .now), PreviewScreens.clip("b", "", at: .now, kind: .image),
        ]
        #expect(ClipSearch.matching(clips, " honey ").map(\.id) == ["a"])
        #expect(ClipSearch.matching(clips, HistoryText.picture).map(\.id) == ["b"])
        #expect(ClipSearch.matching(clips, "studio").count == 2)
        #expect(ClipSearch.matching(clips, "").count == 2)
    }

    @Test("a clip's text looks secret by what the core keeps beside its title too")
    func secretEntry() {
        var clip = PreviewScreens.entry(1, .clip, "Text", at: .now, incoming: true)
        #expect(!clip.looksSecret)
        clip.target = "Passw0rd!"
        #expect(clip.looksSecret)
        clip.detail = "image/png"
        #expect(!clip.looksSecret && clip.isPictureClip)
    }
}

@MainActor
@Suite("Chat")
struct ChatTests {
    private func note(_ id: String, _ time: Int64, incoming: Bool = true, text: String = "x") -> TimelineEntry {
        var entry = PreviewScreens.note(id, text, incoming: incoming, at: Date(timeIntervalSince1970: TimeInterval(time)))
        entry.id = time
        return entry
    }

    @Test("notes and files, oldest first, each once, only with this PC")
    func list() {
        var other = note("z", 1)
        other.deviceId = "another"
        let file = PreviewScreens.entry(50, .file, "a.pdf", at: Date(timeIntervalSince1970: 2), incoming: true)
        let clip = PreviewScreens.entry(51, .clip, "text", at: Date(timeIntervalSince1970: 2), incoming: true)
        let items = ChatItem.list([note("b", 3), file, note("a", 1), note("b", 3), other, clip], pc: PreviewModel.studio)
        #expect(items.map(\.id) == ["note-a", "entry-50", "note-b"])
        #expect(items[0].noteID == "a")
    }

    @Test("a message without a note's ID isn't one")
    func notANote() {
        var entry = note("a", 1)
        entry.refId = "chat:"
        #expect(ChatItem(entry) == nil)
        entry.refId = nil
        #expect(ChatItem(entry) == nil)
    }

    @Test("the newest of several reads, and whether there's more")
    func newest() {
        let notes = [note("c", 5), note("b", 3)], files = [note("d", 4)]
        let read = ChatItem.newest([(notes, false), (files, false)], limit: 2)
        #expect(read.entries.map(\.timestamp) == [5, 4] && read.more)
        #expect(!ChatItem.newest([(notes, false)], limit: 2).more)
        #expect(ChatItem.newest([(notes, true)], limit: 2).more)
    }

    @Test("a draft is sent without blank lines around it, and what's typed since stays")
    func draft() {
        var draft = ChatDraft(text: "\n\n  hello \n world  \n")
        #expect(draft.note == "  hello \n world")
        #expect(draft.canSend)
        draft.arrived(draft.note)
        #expect(draft.text.isEmpty)
        draft = ChatDraft(text: "one more", editing: "a")
        draft.arrived("one")
        #expect(draft.text == "one more" && draft.editing == nil)
        #expect(!ChatDraft(text: " \n ").canSend)
        #expect(ChatDraft(text: String(repeating: "\u{1F600}", count: 8_193)).charactersOver == 1)
    }

    @Test("a note deleted on the other side can't be changed any more")
    func editingGone() {
        let items = ChatItem.list([note("a", 1)], pc: PreviewModel.studio)
        var draft = ChatDraft(text: "x", editing: "a")
        draft.keepUp(with: items)
        #expect(draft.editing == "a")
        draft.keepUp(with: [])
        #expect(draft == ChatDraft())
    }

    @Test("the list follows what's new only for a reader at the end")
    func arrival() {
        let items = ChatItem.list([note("a", 1), note("b", 2), note("mine", 3, incoming: false)], pc: PreviewModel.studio)
        let first = items[0], second = items[1], mine = items[2]
        #expect(ChatArrival(before: nil, newest: first, items: items, atEnd: false) == .follow)
        #expect(ChatArrival(before: first, newest: second, items: items, atEnd: true) == .follow)
        #expect(ChatArrival(before: first, newest: second, items: items, atEnd: false) == .tell)
        #expect(ChatArrival(before: second, newest: mine, items: items, atEnd: false) == .follow)
        #expect(ChatArrival(before: second, newest: second, items: items, atEnd: false) == .stay)
        // The newest was deleted.
        #expect(ChatArrival(before: second, newest: first, items: [first], atEnd: false) == .stay)
        #expect(ChatArrival(before: first, newest: nil, items: [], atEnd: true) == .stay)
    }

    @Test("notes written offline wait, go in order, and stay when one can't go")
    func outbox() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString).appending(path: "waiting.json")
        let outbox = ChatOutbox(file: file)
        outbox.add("one", for: "pc")
        outbox.add("two", for: "pc")
        outbox.add("other", for: "laptop")
        // Kept over a restart.
        let again = ChatOutbox(file: file)
        #expect(again.waiting(for: "pc").map(\.text) == ["one", "two"])
        var sent: [String] = []
        await again.flush("pc") { text in
            if text == "two" { throw NectarlinkError.Offline }
            sent.append(text)
        }
        #expect(sent == ["one"])
        #expect(again.waiting(for: "pc").map(\.text) == ["two"])
        await again.flush("pc") { sent.append($0) }
        #expect(sent == ["one", "two"])
        again.drop(pc: "laptop")
        #expect(ChatOutbox(file: file).notes.isEmpty)
        try FileManager.default.removeItem(at: file.deletingLastPathComponent())
    }
}

@Suite("On its way")
struct HomeActivityTests {
    @Test("each thing once: running ones, then what waits, in its order")
    func list() {
        let list = HomeActivity.list(transfers: PreviewModel.transfers, queue: PreviewScreens.waiting.reversed())
        // "2" is done and "4" failed without a place in the queue; "3" waits in both.
        #expect(list.map(\.id) == ["1", "q1", "3", "q3", "q4"])
        if case .waiting = list[2] {} else { Issue.record("a file that only waits is the queue's") }
    }

    @Test("a queued file is a transfer once it goes")
    func going() {
        var transfer = PreviewModel.transfers[2]
        transfer.status = .running
        let list = HomeActivity.list(transfers: [transfer], queue: PreviewScreens.waiting)
        #expect(list.first == .transfer(transfer))
        #expect(list.filter { $0.id == "3" }.count == 1)
    }

    @Test("progress never leaves 0 to 1")
    func fraction() {
        var transfer = PreviewModel.transfers[0]
        #expect(abs(transfer.fraction - 0.375) < 0.001)
        transfer.done = transfer.total * 2
        #expect(transfer.fraction == 1)
        transfer.total = 0
        #expect(transfer.fraction == 0)
    }
}
