// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation
import os

/// Notes written while the PC wasn't there. The core sends a note only to a connected PC, so they
/// wait here, in the app's own folder, and go in order the moment it connects.
@MainActor
@Observable
final class ChatOutbox {
    struct Note: Codable, Identifiable, Equatable, Sendable {
        let id: UUID
        let pc: String
        let text: String
        let written: Date
    }

    static let shared = ChatOutbox(file: standardFile)

    private static var standardFile: URL? {
        #if DEBUG
        // Made-up states keep nothing.
        if ScreenStates.isActive { return nil }
        #endif
        return Folders.standard.data.appending(path: "chat-waiting.json", directoryHint: .notDirectory)
    }

    private(set) var notes: [Note] = []
    @ObservationIgnored private let kept: KeptFile<[Note]>
    /// What's in the file is in `notes`.
    @ObservationIgnored private var isLoaded = false
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var sending: Set<String> = []
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "chat")

    /// Without a `file`, what waits is only kept in memory (previews, tests).
    init(file: URL?) {
        kept = KeptFile(file, empty: [])
        load()
    }

    /// Reads what waits if that didn't work yet. What was written meanwhile comes after it.
    private func load() {
        guard !isLoaded, let before = kept.value else { return }
        isLoaded = true
        notes = before + notes.filter { note in !before.contains { $0.id == note.id } }
    }

    /// Starts sending what waits, now and each time a PC connects. Calling it again changes nothing.
    func attach(_ model: AppModel) {
        guard self.model !== model else { return }
        self.model = model
        model.observe { [weak self] event in
            switch event {
            case let .linkChanged(id, .online): self?.flush(id)
            case let .deviceRemoved(id): self?.drop(pc: id)
            default: break
            }
        }
        for pc in model.pcs where pc.isConnected { flush(pc.id) }
    }

    func waiting(for pc: String) -> [Note] { notes.filter { $0.pc == pc } }

    func add(_ text: String, for pc: String) {
        notes.append(Note(id: UUID(), pc: pc, text: text, written: .now))
        save()
        if model?.pc(pc)?.isConnected == true { flush(pc) }
    }

    func remove(_ id: UUID) {
        load()
        notes.removeAll { $0.id == id }
        save()
    }

    func drop(pc: String) {
        load()
        guard notes.contains(where: { $0.pc == pc }) else { return }
        notes.removeAll { $0.pc == pc }
        save()
    }

    private func flush(_ pc: String) {
        load()
        guard let model, notes.contains(where: { $0.pc == pc }), sending.insert(pc).inserted else { return }
        Task {
            await flush(pc) { text in
                try await model.attempt { _ = try await $0.sendChat(id: pc, text: text) }
            }
            sending.remove(pc)
        }
    }

    /// Sends what waits for `pc`, oldest first, and stops at the first that can't go: it tries
    /// again at the next connection.
    func flush(_ pc: String, send: (String) async throws -> Void) async {
        while let note = notes.first(where: { $0.pc == pc }) {
            do {
                try await send(note.text)
                remove(note.id)
            } catch {
                Self.log.notice("a waiting note stays: \(String(describing: type(of: error)), privacy: .public)")
                return
            }
        }
    }

    private func save() {
        load()
        let notes = notes
        do {
            try kept.change { $0 = notes }
        } catch {
            Self.log.error("waiting notes couldn't be saved: \(error.localizedDescription, privacy: .private)")
        }
    }
}
