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

    @Test("a note that waits or couldn't go doesn't say it was sent")
    func notesOnTheirWay() {
        func line(_ target: String, incoming: Bool = false) -> String {
            PreviewScreens.note("n", "Hello", incoming: incoming, at: .now, target: target).meta(dayShown: true, concealed: false)
        }
        #expect(line("").hasPrefix("Sent to Studio PC"))
        #expect(line("waiting").hasPrefix("Waiting for Studio PC") && line("sending").hasPrefix("Waiting for Studio PC"))
        #expect(line("failed").hasPrefix("Not sent") && !line("failed").contains("Studio PC"))
        #expect(line("", incoming: true).hasPrefix("From Studio PC"))
        // A file's target is something else.
        #expect(PreviewScreens.entry(1, .file, "a.zip", at: .now, incoming: false, target: "waiting").meta(dayShown: true, concealed: false).hasPrefix("Sent to"))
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

    @Test("a note says how far it got, and one from the PC never waits")
    func states() {
        func state(_ target: String, incoming: Bool = false) -> NoteState? {
            ChatItem(PreviewScreens.note("a", "x", incoming: incoming, at: .now, target: target))?.state
        }
        #expect(state("") == .sent && state("waiting") == .waiting && state("sending") == .waiting && state("failed") == .failed)
        #expect(state("something new") == .sent && state("waiting", incoming: true) == .sent)
    }

    @Test("a change to a note the PC has needs the PC, any other can wait for it")
    func draftOffline() {
        #expect(ChatDraft(text: "x").canGo(isConnected: false))
        #expect(!ChatDraft(text: "x", editing: "a").canGo(isConnected: false))
        #expect(ChatDraft(text: "x", editing: "a").canGo(isConnected: true))
        #expect(ChatDraft(text: "x", editing: "a", editsUnsent: true).canGo(isConnected: false))
        #expect(!ChatDraft(text: " ").canGo(isConnected: true))
        // It went out while it was being changed.
        var draft = ChatDraft(text: "x", editing: "a", editsUnsent: true)
        draft.keepUp(with: ChatItem.list([note("a", 1, incoming: false)], pc: PreviewModel.studio))
        #expect(draft.editing == "a" && !draft.editsUnsent)
    }

    @Test("files that wait are in the chat where they'll be once sent, and never twice")
    func queue() throws {
        func item(_ id: String, _ seconds: Int64, _ kind: FfiQueueKind = .files, _ status: FfiQueueStatus = .waiting) -> FfiQueueItem {
            var item = PreviewScreens.item(id, seconds, kind, "a.pdf", status, files: 1)
            item.createdAt = seconds * 1000
            return item
        }
        var other = item("x", 1)
        other.deviceId = "another"
        let sent = PreviewScreens.entry(9, .file, "a.pdf", at: Date(timeIntervalSince1970: 4), incoming: false, ref: "q1")
        let queue = [item("q1", 3), item("q2", 2), item("q3", 2, .recording, .sending), item("l", 1, .link), item("c", 1, .clipboard), other]
        let items = ChatItem.list([note("a", 2), sent], queue: queue, paused: ["q2"], pc: PreviewModel.studio)
        #expect(items.map(\.id) == ["note-a", "send-q2", "send-q3", "send-q1"])
        #expect(items.map { $0.queued?.state } == [nil, .paused, .sending, nil])
        // The same item on screen before and after it went.
        #expect(ChatItem.list([], queue: [item("q1", 3)], pc: PreviewModel.studio).map(\.id) == ["send-q1"])
        let failed = try #require(ChatItem(item("f", 1, .files, .failed(error: "Device unreachable")), isPaused: false))
        #expect(failed.queued?.state == .failed("Device unreachable"))
    }

    @Test("files can be cancelled one by one only while there are several and none went")
    func queuedFiles() throws {
        func files(_ edit: (inout FfiQueueItem) -> Void) throws -> [String] {
            var item = try #require(PreviewScreens.waitingFiles.first)
            edit(&item)
            return try #require(ChatItem(item, isPaused: false)?.queued?.files)
        }
        #expect(try files { _ in } == ["Garden 1.heic", "Garden 2.heic", "Garden 3.heic"])
        #expect(try files { $0.started = true }.isEmpty)
        #expect(try files { $0.status = .sending }.isEmpty)
        #expect(try files { $0.files.removeLast(2) }.isEmpty)
        // All of them are told as one, also when they can't be picked any more.
        #expect(PreviewScreens.waitingFiles.compactMap { ChatItem($0, isPaused: false)?.queued?.count } == [3, 2])
    }
}

/// The notes an earlier version kept in a file of its own go to the core once.
@MainActor
@Suite("Moving waiting notes to the core")
struct ChatMoveTests {
    private struct Ended: Error {}

    /// What the core keeps, and what the app would do with it.
    @MainActor
    private final class Core {
        var kept: [TimelineEntry] = []
        /// What it does with the next note: nothing special when empty.
        var answers: [@MainActor (Core, ChatMove.Note) throws -> Void] = []

        func keep(_ note: ChatMove.Note) throws {
            if !answers.isEmpty { return try answers.removeFirst()(self, note) }
            take(note)
        }

        func take(_ note: ChatMove.Note) {
            var entry = PreviewScreens.note(UUID().uuidString, note.text, incoming: false, at: .now, target: "waiting")
            entry.deviceId = note.pc
            kept.append(entry)
        }

        func has(_ note: ChatMove.Note) -> Bool {
            guard let handed = note.handed else { return false }
            return ChatMove.isKept(note, handed: handed, among: kept)
        }

        func texts(_ pc: String) -> [String] { kept.filter { $0.deviceId == pc }.map(\.detail) }
    }

    /// The file as the version before wrote it.
    private func leave(_ notes: [(pc: String, text: String)]) throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: "chat-waiting.json", directoryHint: .notDirectory)
        let list = notes.map { ["id": UUID().uuidString, "pc": $0.pc, "text": $0.text, "written": 700_000_000.0] as [String: Any] }
        try JSONSerialization.data(withJSONObject: list).write(to: file)
        return file
    }

    /// A start of the app: a new one each time, as nothing is left in memory.
    private func start(_ file: URL, _ core: Core) async {
        await ChatMove(file: file).run(isKept: { core.has($0) }, keep: { try core.keep($0) })
    }

    private func isThere(_ file: URL) -> Bool { FileManager.default.fileExists(atPath: file.path) }

    @Test("all of them go in the order they were written, and the file goes after the last")
    func inOrder() async throws {
        let file = try leave([("pc", "one"), ("laptop", "other"), ("pc", "two"), ("pc", "two")])
        let core = Core()
        await start(file, core)
        // The same text twice was written twice.
        #expect(core.texts("pc") == ["one", "two", "two"] && core.texts("laptop") == ["other"])
        #expect(!isThere(file))
        await start(file, core)
        #expect(core.kept.count == 4)
    }

    @Test("the app ends before the core has the note: it goes at the next start")
    func endsBefore() async throws {
        let file = try leave([("pc", "one"), ("pc", "two")])
        let core = Core()
        core.answers = [{ core, note in core.take(note) }, { _, _ in throw Ended() }]
        await start(file, core)
        #expect(core.texts("pc") == ["one"] && isThere(file))
        await start(file, core)
        #expect(core.texts("pc") == ["one", "two"] && !isThere(file))
    }

    @Test("the app ends after the core took the note: it doesn't go twice")
    func endsAfter() async throws {
        let file = try leave([("pc", "one"), ("pc", "two")])
        let core = Core()
        core.answers = [{ core, note in
            core.take(note)
            throw Ended()
        }]
        await start(file, core)
        #expect(core.texts("pc") == ["one"] && isThere(file))
        await start(file, core)
        #expect(core.texts("pc") == ["one", "two"] && !isThere(file))
    }

    @Test("one that can't go holds up those after it to the same PC, and no others")
    func oneStays() async throws {
        let file = try leave([("pc", "one"), ("laptop", "other"), ("pc", "two")])
        let core = Core()
        core.answers = [{ _, _ in throw NectarlinkError.Storage(reason: "full") }]
        await start(file, core)
        #expect(core.texts("pc").isEmpty && core.texts("laptop") == ["other"])
        await start(file, core)
        #expect(core.texts("pc") == ["one", "two"] && !isThere(file))
    }

    @Test("notes to a PC that was removed go with it")
    func removedPC() async throws {
        let file = try leave([("gone", "one"), ("gone", "two"), ("pc", "three")])
        let core = Core()
        core.answers = [{ _, _ in throw NectarlinkError.NotPaired }]
        await start(file, core)
        #expect(core.texts("gone").isEmpty && core.texts("pc") == ["three"] && !isThere(file))
    }

    @Test("an older note with the same words isn't taken for the one that's being moved")
    func sameWords() async throws {
        let file = try leave([("pc", "Milk")])
        let core = Core()
        var old = PreviewScreens.note("old", "Milk", incoming: false, at: .now.addingTimeInterval(-3600))
        old.deviceId = "pc"
        core.kept = [old]
        core.answers = [{ _, _ in throw Ended() }]
        await start(file, core)
        await start(file, core)
        #expect(core.texts("pc") == ["Milk", "Milk"])
    }

    @Test("without a file nothing happens")
    func nothing() async {
        let core = Core()
        await start(FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).json"), core)
        #expect(core.kept.isEmpty)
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
