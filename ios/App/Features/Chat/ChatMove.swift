// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import NectarlinkShared
import os

/// Notes written while the PC was away used to wait in a file of the app's own. The core keeps
/// them now, so what's left in that file goes to it once, in the order it was written, and the
/// file goes when the last one was taken.
///
/// The app can end at any point of that. Each note is marked in the file before the core gets it:
/// a marked one that's still there is looked for in the chat first, so none goes twice.
@MainActor
final class ChatMove {
    struct Note: Codable, Equatable, Sendable {
        let id: UUID
        let pc: String
        let text: String
        let written: Date
        /// When it was first handed to the core, which may have it since.
        var handed: Date?
    }

    static let shared = ChatMove(file: standardFile)

    private static var standardFile: URL? {
        #if DEBUG
        // Made-up states have none.
        if ScreenStates.isActive { return nil }
        #endif
        return Folders.standard.data.appending(path: "chat-waiting.json", directoryHint: .notDirectory)
    }

    private let file: URL?
    private weak var model: AppModel?
    private var running: Task<Void, Never>?
    private static let log = Logger(subsystem: "app.nectarlink", category: "chat")

    init(file: URL?) { self.file = file }

    /// Moves what's there, now and, as long as something is left, each time a PC connects.
    func attach(_ model: AppModel) {
        guard file != nil, self.model !== model else { return }
        self.model = model
        model.observe { [weak self, weak model] event in
            guard case .linkChanged(_, .online) = event, let self, let model else { return }
            Task { await self.finish(model) }
        }
        Task { await finish(model) }
    }

    /// Returns once what can be moved now was. A new note waits for that, or it would overtake
    /// the ones before it.
    func finish(_ model: AppModel) async {
        if let running { return await running.value }
        let task = Task {
            await run { note in
                try await model.attempt { try Self.isKept(note, by: $0) }
            } keep: { note in
                try await model.attempt { _ = try await $0.sendChat(id: note.pc, text: note.text) }
            }
        }
        running = task
        await task.value
        running = nil
    }

    /// Hands over one note after another. One that can't go now stops those after it to the same
    /// PC, and stays in the file.
    func run(isKept: (Note) async throws -> Bool, keep: (Note) async throws -> Void) async {
        guard let file, FileManager.default.fileExists(atPath: file.path) else { return }
        let left = KeptFile<[Note]>(file, empty: [])
        var stuck: Set<String> = []
        // Nil while it can't be read: the next connection tries again.
        while let note = left.value?.first(where: { !stuck.contains($0.pc) }) {
            do {
                if note.handed != nil, try await isKept(note) {
                    Self.log.notice("a waiting note was moved already")
                } else {
                    try left.change { notes in
                        guard let index = notes.firstIndex(where: { $0.id == note.id }), notes[index].handed == nil else { return }
                        notes[index].handed = .now
                    }
                    try await keep(note)
                }
                try left.change { $0.removeAll { $0.id == note.id } }
            } catch NectarlinkError.NotPaired {
                // That PC was removed, and its chat with it.
                if (try? left.change { $0.removeAll { $0.pc == note.pc } }) == nil { stuck.insert(note.pc) }
            } catch {
                Self.log.notice("a waiting note stays for now: \(String(describing: type(of: error)), privacy: .public)")
                stuck.insert(note.pc)
            }
        }
        if left.value == [] { try? FileManager.default.removeItem(at: file) }
    }

    /// Whether the chat has `note` since it was handed over.
    nonisolated private static func isKept(_ note: Note, by node: NectarlinkNode) throws -> Bool {
        guard let handed = note.handed else { return false }
        let page = try node.timelinePage(kind: .message, deviceId: note.pc, search: nil, offset: 0, limit: 250)
        return isKept(note, handed: handed, among: page.items)
    }

    nonisolated static func isKept(_ note: Note, handed: Date, among entries: [TimelineEntry]) -> Bool {
        // The core's times are whole seconds.
        let since = Int64(handed.timeIntervalSince1970.rounded(.down))
        return entries.contains { !$0.incoming && $0.deviceId == note.pc && $0.detail == note.text && $0.timestamp >= since }
    }
}
