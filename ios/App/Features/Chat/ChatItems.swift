// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

/// How far a note got. The core keeps it in the `target` of its entry.
enum NoteState: Equatable, Sendable {
    /// The PC has it, or wrote it.
    case sent
    /// It goes out once the PC is connected.
    case waiting
    /// The PC doesn't take it: its app is too old for notes.
    case failed

    init(target: String) {
        self = switch target {
        case "waiting", "sending": .waiting
        case "failed": .failed
        default: .sent
        }
    }
}

/// Files in the chat that still have to go: what the core's send queue has of them.
struct QueuedSend: Equatable, Sendable {
    enum State: Equatable, Sendable {
        case waiting
        case sending
        case paused
        /// Why, as the core says it.
        case failed(String)
    }

    /// The queue's ID for it, and the transfer's once it goes.
    let id: String
    let state: State
    /// The files that can be cancelled one by one, by their place in the queue's list. None once
    /// sending began: the PC knows them as one from then on.
    let files: [String]
    /// How many go together.
    var count = 1

    /// The files of one send that are listed. Cancelling one brings the next in.
    static let listed = 200
}

/// Something in the chat with one PC: a note typed on either side, or a file sent between them.
struct ChatItem: Identifiable, Equatable, Sendable {
    enum Content: Equatable, Sendable {
        /// `noteID` is the ID both devices know the note by.
        case note(noteID: String, text: String)
        case link(URL)
        case file(name: String, target: String, size: UInt64, kind: TimelineKind)
    }

    /// Stays the same while the item is on screen.
    let id: String
    let entryID: Int64
    let content: Content
    let incoming: Bool
    /// Unix seconds.
    let timestamp: Int64
    /// How far a note got.
    var state = NoteState.sent
    /// Set while it's in the send queue.
    var queued: QueuedSend?

    var noteID: String? {
        if case let .note(id, _) = content { id } else { nil }
    }

    init?(_ entry: TimelineEntry) {
        switch entry.kind {
        case .message:
            guard let ref = entry.refId, ref.hasPrefix(Self.notePrefix), ref.count > Self.notePrefix.count else { return nil }
            let note = String(ref.dropFirst(Self.notePrefix.count))
            id = "note-\(note)"
            content = .note(noteID: note, text: entry.detail)
            if !entry.incoming { state = NoteState(target: entry.target) }
        case .file, .photo, .recording:
            // The same as in the queue before, so it stays one item on screen.
            id = if let ref = entry.refId, !ref.isEmpty, !entry.incoming { Self.sendID(ref) } else { "entry-\(entry.id)" }
            content = .file(name: entry.title, target: entry.target, size: entry.sizeBytes, kind: entry.kind)
        case .link:
            guard let url = URL(string: entry.target.isEmpty ? entry.title : entry.target) else { return nil }
            id = "entry-\(entry.id)"
            content = .link(url)
        case .clip, .session:
            return nil
        }
        entryID = entry.id
        incoming = entry.incoming
        timestamp = entry.timestamp
    }

    /// Files of the send queue. Nil for anything else in it: links and copied text show once they went.
    init?(_ item: FfiQueueItem, isPaused: Bool) {
        let kind: TimelineKind
        switch item.kind {
        case .files, .folder: kind = .file
        case .recording: kind = .recording
        case .clipboard, .clipboardImage, .link, .handoffDocument, .taskNotify, .cameraRequest: return nil
        }
        let state: QueuedSend.State = switch item.status {
        case let .failed(error), let .expired(error): .failed(error)
        case _ where isPaused: .paused
        case .sending: .sending
        case .waiting: .waiting
        }
        let canPick = item.files.count > 1 && !item.started && item.status == .waiting
        id = Self.sendID(item.id)
        entryID = 0
        content = .file(
            name: QueueWords.title(item), target: item.files.count == 1 && item.kind != .folder ? item.files[0].path : "",
            size: item.bytesTotal, kind: kind
        )
        incoming = false
        timestamp = item.createdAt / 1000
        queued = QueuedSend(id: item.id, state: state, files: canPick ? item.files.prefix(QueuedSend.listed).map(\.name) : [], count: max(Int(item.filesTotal), item.files.count))
    }

    private static func sendID(_ transfer: String) -> String { "send-\(transfer)" }

    private static let notePrefix = "chat:"

    /// The timeline's kinds the chat shows.
    static let kinds: [TimelineKind] = [.message, .file, .photo, .recording, .link]

    /// The chat with `pc` among `entries` (in any order) and the send `queue`, oldest first; each
    /// thing once. What went a moment ago can be in both, and shows as sent.
    static func list(_ entries: [TimelineEntry], queue: [FfiQueueItem] = [], paused: Set<String> = [], pc: String) -> [ChatItem] {
        var seen: Set<String> = []
        let there = entries
            .filter { $0.deviceId == pc }
            .sorted { ($0.timestamp, $0.id) < ($1.timestamp, $1.id) }
            .compactMap { ChatItem($0) }
            .filter { seen.insert($0.id).inserted }
        let waiting = queue
            .filter { $0.deviceId == pc }
            .sorted { $0.seq < $1.seq }
            .compactMap { ChatItem($0, isPaused: paused.contains($0.id)) }
            .filter { seen.insert($0.id).inserted }
        // What's queued in the same second comes after what's there: that's where its entry will be.
        return (there + waiting).enumerated()
            .sorted { ($0.element.timestamp, $0.offset) < ($1.element.timestamp, $1.offset) }
            .map(\.element)
    }

    /// The newest `limit` of several reads (each newest first, with whether it has more), and
    /// whether there are more. Each read holds its kind's newest `limit`, or all of them.
    static func newest(_ reads: [(entries: [TimelineEntry], more: Bool)], limit: Int) -> (entries: [TimelineEntry], more: Bool) {
        let all = reads.flatMap { $0.entries }.sorted { ($0.timestamp, $0.id) > ($1.timestamp, $1.id) }
        return (Array(all.prefix(limit)), all.count > limit || reads.contains { $0.more })
    }

    /// Whether the item at `index` starts a new day, so a day goes above it.
    static func startsDay(_ items: [ChatItem], _ index: Int, calendar: Calendar = .current) -> Bool {
        guard index > 0 else { return true }
        let before = Date(timeIntervalSince1970: TimeInterval(items[index - 1].timestamp))
        return !calendar.isDate(before, inSameDayAs: Date(timeIntervalSince1970: TimeInterval(items[index].timestamp)))
    }
}

/// What's being written in the chat.
struct ChatDraft: Equatable, Sendable {
    /// The longest note, in characters as the core counts them.
    static let maxCharacters = 8192

    var text = ""
    /// The note being changed, when it isn't a new one.
    var editing: String?
    /// The PC doesn't have that note yet, so it can be changed while the PC is away. One it has
    /// would only change here.
    var editsUnsent = false

    /// The draft as it's sent: without blank lines around it or trailing spaces.
    var note: String {
        var end = text[...]
        while let last = end.last, last.isWhitespace { end.removeLast() }
        while let first = end.first, first.isNewline { end.removeFirst() }
        return String(end)
    }

    var charactersOver: Int { max(0, note.unicodeScalars.count - Self.maxCharacters) }
    var canSend: Bool { !note.allSatisfy(\.isWhitespace) && charactersOver == 0 }

    /// Whether it can go with the PC there or away. A new note waits for the PC.
    func canGo(isConnected: Bool) -> Bool { canSend && (isConnected || editing == nil || editsUnsent) }

    /// `sent` arrived: what was typed since is the next note, and is never thrown away.
    mutating func arrived(_ sent: String) {
        if note == sent { text = "" }
        editing = nil
        editsUnsent = false
    }

    /// The note being changed was deleted on the other side: nothing is left to change.
    mutating func keepUp(with items: [ChatItem]) {
        guard let editing else { return }
        if let note = items.first(where: { $0.noteID == editing }) {
            // It may have gone out meanwhile.
            editsUnsent = note.state != .sent
        } else {
            self = ChatDraft()
        }
    }
}

/// What the chat does when its newest item changes.
enum ChatArrival: Equatable, Sendable {
    /// Goes to the newest one: the reader is at the end, or sent it.
    case follow
    /// Reading further up: only a button says there's something new.
    case tell
    case stay

    init(before: ChatItem?, newest: ChatItem?, items: [ChatItem], atEnd: Bool) {
        guard let newest else {
            self = .stay
            return
        }
        guard let before else {
            self = .follow
            return
        }
        let isGone = newest.id != before.id && !items.contains { $0.id == before.id }
        if newest.timestamp < before.timestamp || isGone {
            // The newest one was taken away and nothing came.
            self = atEnd ? .follow : .stay
        } else if newest.id == before.id {
            self = .stay
        } else {
            self = atEnd || !newest.incoming ? .follow : .tell
        }
    }
}
