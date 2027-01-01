// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import Testing
@testable import NectarLink

/// The app's own lists while their files can't be read: nothing is taken for empty, and nothing
/// that was there is written over.
@MainActor
@Suite("Lists that can't be read yet")
struct KeptStoresTests {
    /// Puts a folder in the file's place, which is there and can't be read, and gives a way back.
    private func shut(_ file: URL) throws -> () throws -> Void {
        let away = file.appendingPathExtension("away")
        try FileManager.default.moveItem(at: file, to: away)
        try FileManager.default.createDirectory(at: file, withIntermediateDirectories: false)
        return {
            try FileManager.default.removeItem(at: file)
            try FileManager.default.moveItem(at: away, to: file)
        }
    }

    @Test func theToDoListKeepsBoth() throws {
        let file = try temporaryFolder().appending(path: "tasks.json")
        DeskTaskStore(file: file).add("Milk")
        let open = try shut(file)
        let store = DeskTaskStore(file: file)
        store.add("Bread")
        #expect(store.tasks.map(\.text) == ["Bread"])
        try open()
        store.add("Honey")
        #expect(store.tasks.map(\.text) == ["Milk", "Bread", "Honey"])
        #expect(DeskTaskStore(file: file).tasks == store.tasks)
    }

    @Test func notesThatWaitedForAPCStayUntilTheyCanBeRead() async throws {
        let file = try temporaryFolder().appending(path: "waiting.json")
        let note = ChatMove.Note(id: UUID(), pc: "pc", text: "one", written: .now)
        try JSONEncoder().encode([note]).write(to: file)
        let open = try shut(file)
        var moved: [String] = []
        let move = ChatMove(file: file)
        await move.run(isKept: { _ in false }, keep: { moved.append($0.text) })
        #expect(moved.isEmpty)
        try open()
        await move.run(isKept: { _ in false }, keep: { moved.append($0.text) })
        #expect(moved == ["one"] && !FileManager.default.fileExists(atPath: file.path))
    }

    @Test func aRecordingMadeMeanwhileJoinsTheOthers() async throws {
        let folder = try temporaryFolder()
        let make = {
            RecordingStore(folder: folder, wrap: { _, whole in
                try Data("whole".utf8).write(to: whole)
                return 12
            }, measure: { _ in 7 })
        }
        func record(_ store: RecordingStore, at minute: Double, _ label: String) async throws {
            let made = try store.begin(at: Date(timeIntervalSince1970: 1_790_000_000 + minute * 60), for: "pc")
            try Data("part".utf8).write(to: made.part)
            store.note(made.name, pc: "pc", markers: [.init(atMs: 1, label: label)])
            try await store.finish(made.name, at: Date(timeIntervalSince1970: 1_790_000_000 + minute * 60))
        }
        try await record(make(), at: 0, "first")
        let open = try shut(folder.appending(path: "recordings.json"))
        let store = make()
        await store.open()
        #expect(store.items == nil)
        try await record(store, at: 1, "second")
        #expect(store.items == nil)
        try open()
        await store.open()
        #expect(store.items?.map { $0.markers.first?.label } == ["second", "first"])
        // And one made before the list was ever opened.
        let again = make()
        try await record(again, at: 2, "third")
        #expect(again.items?.count == 3)
    }

    @Test func sharedFoldersStayShared() throws {
        let place = try temporaryFolder(), list = place.appending(path: "shared.json")
        let folders = ["Work", "Home"].map { place.appending(path: $0, directoryHint: .isDirectory) }
        for folder in folders + [place.appending(path: "own")] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        func open() -> SharedFolders { SharedFolders(own: place.appending(path: "own"), list: list) }
        try open().add(folders[0])
        let back = try shut(list)
        let shared = open()
        #expect(shared.folders.isEmpty)
        #expect(throws: KeptFileUnreadable()) { try shared.add(folders[1]) }
        try back()
        try shared.add(folders[1])
        #expect(open().folders.map(\.name) == ["Work", "Home"])
    }

    @Test func aFolderOfReceivedFilesThatCantBeReadForgetsNothing() async throws {
        let place = try temporaryFolder(), root = place.appending(path: "Received", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try Data("x".utf8).write(to: root.appending(path: "a.txt"))
        let store = ReceivedStore(root: root, notes: place.appending(path: "received.json"))
        store.arrived([root.appending(path: "a.txt").path], from: PreviewModel.transfers[1], pc: "Studio PC")
        await store.reload()
        #expect(store.items?.first?.pc == "Studio PC")
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: root.path)
        await store.reload()
        #expect(store.items?.count == 1)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: root.path)
        await store.reload()
        #expect(store.items?.first?.pc == "Studio PC")
        // Gone for good is something else: then the list is empty.
        try FileManager.default.removeItem(at: root)
        await store.reload()
        #expect(store.items?.isEmpty == true)
    }

    @Test func aBatchThatCantBeReadIsntSweptAway() throws {
        let root = try temporaryFolder(), sources = OutgoingSources(root: root)
        let batch = OutgoingSources.Batch(id: UUID(), pc: "pc", created: .now)
        try sources.save(batch)
        let open = try shut(sources.folder(batch.id).appending(path: "batch.json"))
        let later = OutgoingSources(root: root)
        #expect(later.sweep(active: []).isEmpty)
        try open()
        #expect(later.sweep(active: []).map(\.id) == [batch.id])
    }

    // MARK: The app's start

    @Test func beforeTheFirstUnlockTheMarkCantBeRead() throws {
        let mark = try temporaryFolder().appending(path: "deep/unlocked", directoryHint: .notDirectory)
        let unlock = FirstUnlock(mark: mark)
        // Never opened, and locked: wait.
        #expect(!unlock.hasHappened(isUnlocked: false))
        #expect(unlock.hasHappened(isUnlocked: true))
        // Locked again later, the mark is still readable.
        #expect(unlock.hasHappened(isUnlocked: false))
        // Restarted: it's there and can't be read.
        _ = try shut(mark)
        #expect(!unlock.hasHappened(isUnlocked: false))
    }
}
