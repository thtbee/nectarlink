// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Testing
@testable import NectarLink

@Suite("OutgoingSources")
struct OutgoingSourcesTests {
    let folder: URL
    let sources: OutgoingSources

    init() throws {
        folder = try temporaryFolder()
        sources = OutgoingSources(root: folder.appending(path: "Outgoing", directoryHint: .isDirectory))
    }

    func write(_ text: String, to path: String) throws -> URL {
        let url = folder.appending(path: path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
        return url
    }

    func read(_ address: String) throws -> String {
        let descriptor = try #require(sources.open(address))
        return String(decoding: try FileHandle(fileDescriptor: descriptor, closeOnDealloc: true).readToEnd() ?? Data(), as: UTF8.self)
    }

    func batch(_ urls: [URL]) throws -> OutgoingSources.Batch {
        var batch = OutgoingSources.Batch(id: UUID(), pc: "pc", created: .now)
        _ = try PickedItems.add(urls, to: &batch)
        try sources.save(batch)
        return batch
    }

    @Test func aPickedFileIsReadWhereItIs() throws {
        let batch = try batch([write("hello", to: "picked/a.txt")])
        #expect(batch.items == [.init(name: "a.txt", folder: nil, size: 5, place: .picked(bookmark: 0, path: nil))])
        #expect(try read(OutgoingSources.address(batch.id, 0)) == "hello")
        // Nothing of it was copied.
        #expect(try FileManager.default.contentsOfDirectory(atPath: sources.folder(batch.id).appending(path: "items").path).isEmpty)
    }

    @Test func itIsStillFoundAfterTheAppRestartedAndTheFileWasRenamed() throws {
        let file = try write("hello", to: "picked/a.txt")
        let batch = try batch([file])
        try FileManager.default.moveItem(at: file, to: folder.appending(path: "picked/b.txt"))
        let again = OutgoingSources(root: sources.root)
        let descriptor = try #require(again.open(OutgoingSources.address(batch.id, 0)))
        close(descriptor)
        #expect(again.batch(batch.id)?.pc == "pc")
    }

    @Test func aFolderGoesWithEverythingInIt() throws {
        _ = try write("1", to: "Trip/one.txt")
        _ = try write("22", to: "Trip/Day 1/two.txt")
        _ = try write("x", to: "Trip/.DS_Store")
        try FileManager.default.createSymbolicLink(at: folder.appending(path: "Trip/link"), withDestinationURL: write("secret", to: "secret.txt"))
        let batch = try batch([folder.appending(path: "Trip", directoryHint: .isDirectory)])
        let found = Dictionary(uniqueKeysWithValues: batch.items.map { ($0.name, $0) })
        #expect(found.keys.sorted() == ["one.txt", "two.txt"])
        #expect(found["one.txt"]?.folder == "Trip")
        #expect(found["two.txt"]?.folder == "Trip/Day 1")
        let index = try #require(batch.items.firstIndex { $0.name == "two.txt" })
        #expect(try read(OutgoingSources.address(batch.id, index)) == "22")
    }

    @Test func twoFoldersOfOneNameStayTwo() throws {
        _ = try write("1", to: "a/Trip/one.txt")
        _ = try write("2", to: "b/Trip/one.txt")
        let batch = try batch([folder.appending(path: "a/Trip"), folder.appending(path: "b/Trip")])
        #expect(batch.items.compactMap(\.folder).sorted() == ["Trip", "Trip (2)"])
        #expect(PickedItems.free("a.pdf", in: ["a.pdf", "a (2).pdf"]) == "a (3).pdf")
        #expect(PickedItems.sendable("a\\b\nc") == "a_b_c")
    }

    @Test func nothingReadableAndTooManyAreErrors() throws {
        var batch = OutgoingSources.Batch(id: UUID(), pc: "pc", created: .now)
        #expect(throws: PickedItems.Failure.nothing) { try PickedItems.add([folder.appending(path: "gone.txt")], to: &batch) }
        batch.items = Array(repeating: .init(name: "x", folder: nil, size: 0, place: .own("items/0")), count: PickedItems.maxFiles)
        let file = try write("1", to: "one-more.txt")
        #expect(throws: PickedItems.Failure.tooMany(limit: 5000)) { try PickedItems.add([file], to: &batch) }
    }

    @Test func aMissingOneIsLeftOutAndCounted() throws {
        var batch = OutgoingSources.Batch(id: UUID(), pc: "pc", created: .now)
        let result = try PickedItems.add([folder.appending(path: "gone.txt"), write("1", to: "here.txt")], to: &batch)
        #expect(result.skipped == 1)
        #expect(batch.items.map(\.name) == ["here.txt"])
        #expect(batch.bookmarks.count == 1)
    }

    @Test(arguments: ["", "nectarlink-out:", "nectarlink-out:x/0", "file:///etc/passwd", "nectarlink-out:00000000-0000-0000-0000-000000000001/-1",
                      "nectarlink-out:00000000-0000-0000-0000-000000000001/0/1", "nectarlink-out:00000000-0000-0000-0000-000000000001/0"])
    func anAddressThatIsntOursOpensNothing(address: String) {
        #expect(sources.open(address) == nil)
    }

    @Test func aDeletedFileOpensNothing() throws {
        let file = try write("hello", to: "a.txt")
        let batch = try batch([file])
        try FileManager.default.removeItem(at: file)
        #expect(sources.open(OutgoingSources.address(batch.id, 0)) == nil)
        #expect(sources.open(OutgoingSources.address(batch.id, 1)) == nil)
    }

    @Test func sweepingKeepsWhatTheCoreStillHas() throws {
        let kept = try batch([write("1", to: "1.txt")]), done = try batch([write("2", to: "2.txt")]), untaken = try batch([write("3", to: "3.txt")])
        try sources.note(transfer: "t1", for: kept.id)
        try sources.note(transfer: "t2", for: done.id)
        try FileManager.default.createDirectory(at: sources.folder(UUID()), withIntermediateDirectories: true)
        let again = OutgoingSources(root: sources.root)
        #expect(again.sweep(active: ["t1"]).map(\.id) == [untaken.id])
        #expect(Set(again.all().map(\.id)) == [kept.id, untaken.id])
        #expect(try FileManager.default.contentsOfDirectory(atPath: sources.root.path).count == 2)
        #expect(again.batch(ofTransfer: "t1")?.id == kept.id)
    }

    @Test func whatAnExtensionLeftBecomesABatchAlsoAfterACrash() throws {
        let outbox = Outbox(group: folder.appending(path: "group"))
        var draft = try outbox.begin(pc: "pc", source: .share)
        try draft.add(file: write("photo", to: "p"), name: "p.heic", type: "public.heic", move: true)
        try draft.add(text: "hi", fileName: "Text.txt")
        try draft.commit()
        // Taken, and stopped before `batch.json` was written.
        try outbox.take(#require(outbox.waiting().first), to: sources.folder(draft.id))
        let batch = try #require(sources.sweep(active: []).first)
        #expect(batch.id == draft.id)
        #expect(batch.fromApp)
        #expect(batch.words == [.text("hi")])
        #expect(try read(OutgoingSources.address(batch.id, 0)) == "photo")
    }

    @Test func whatThePCHasAlreadyIsLeftOut() {
        let manifest = OutboxManifest(id: UUID(), createdMs: 0, pc: "pc", source: .share, items: [
            .init(kind: .file, name: "a.txt", type: "public.text", size: 3, file: "items/0"),
            .init(kind: .text, name: "", type: "public.text", size: 2, text: "hi"),
            .init(kind: .link, name: "", type: "public.url", size: 9, text: "https://a"),
        ])
        #expect(OutgoingSources.Batch(manifest).items.count == 1 && OutgoingSources.Batch(manifest).words.count == 2)
        let rest = OutgoingSources.Batch(manifest, through: [0, 1])
        #expect(rest.items.isEmpty && rest.words.count == 1)
    }
}
