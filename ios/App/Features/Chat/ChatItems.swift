// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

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
        case .file, .photo, .recording:
            id = "entry-\(entry.id)"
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

    private static let notePrefix = "chat:"

    /// The timeline's kinds the chat shows.
    static let kinds: [TimelineKind] = [.message, .file, .photo, .recording, .link]

    /// The chat with `pc` among `entries` (in any order), oldest first; each note once.
    static func list(_ entries: [TimelineEntry], pc: String) -> [ChatItem] {
        var seen: Set<String> = []
        return entries
            .filter { $0.deviceId == pc }
            .sorted { ($0.timestamp, $0.id) < ($1.timestamp, $1.id) }
            .compactMap { ChatItem($0) }
            .filter { seen.insert($0.id).inserted }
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

    /// The draft as it's sent: without blank lines around it or trailing spaces.
    var note: String {
        var end = text[...]
        while let last = end.last, last.isWhitespace { end.removeLast() }
        while let first = end.first, first.isNewline { end.removeFirst() }
        return String(end)
    }

    var charactersOver: Int { max(0, note.unicodeScalars.count - Self.maxCharacters) }
    var canSend: Bool { !note.allSatisfy(\.isWhitespace) && charactersOver == 0 }

    /// `sent` arrived: what was typed since is the next note, and is never thrown away.
    mutating func arrived(_ sent: String) {
        if note == sent { text = "" }
        editing = nil
    }

    /// The note being changed was deleted on the other side: nothing is left to change.
    mutating func keepUp(with items: [ChatItem]) {
        guard let editing, !items.contains(where: { $0.noteID == editing }) else { return }
        self = ChatDraft()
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
