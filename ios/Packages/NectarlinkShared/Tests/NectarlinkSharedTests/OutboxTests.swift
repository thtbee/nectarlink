// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Testing
@testable import NectarlinkShared

@Suite struct OutboxTests {
    let group: URL
    let outbox: Outbox

    init() throws {
        group = FileManager.default.temporaryDirectory.appending(path: "outbox-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: group, withIntermediateDirectories: true)
        outbox = Outbox(group: group)
    }

    func file(_ text: String) throws -> URL {
        let url = group.appending(path: UUID().uuidString)
        try Data(text.utf8).write(to: url)
        return url
    }

    @Test func whatIsWrittenIsReadBack() throws {
        var draft = try outbox.begin(pc: "pc-1", source: .share, now: Date(timeIntervalSince1970: 5))
        try draft.add(file: file("photo"), name: "IMG_1.HEIC", type: "public.heic", move: true)
        try draft.add(text: "hello", fileName: "Text.txt")
        draft.add(link: URL(string: "https://nectarlink.org/?a=1")!, title: "NectarLink")
        try draft.commit()

        let entry = try #require(outbox.waiting().first)
        let manifest = try entry.manifest.get()
        #expect(manifest.version == 1)
        #expect(manifest.id == draft.id)
        #expect(manifest.createdMs == 5000)
        #expect(manifest.pc == "pc-1")
        #expect(manifest.items.map(\.kind) == [.file, .text, .link])
        #expect(manifest.items[0].size == 5)
        #expect(manifest.items[1].text == "hello")
        #expect(manifest.items[2].text == "https://nectarlink.org/?a=1")
        #expect(try Data(contentsOf: entry.folder.appending(path: "items/0")) == Data("photo".utf8))
    }

    @Test func theFormatStaysAsAgreed() throws {
        let manifest = OutboxManifest(
            id: UUID(uuidString: "00000000-0000-0000-0000-000000000001")!, createdMs: 7, pc: nil, source: .shortcut,
            items: [.init(kind: .file, name: "a.txt", type: "public.text", size: 3, file: "items/0", folder: "Trip/Day 1")]
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        #expect(String(decoding: try encoder.encode(manifest), as: UTF8.self) == """
        {"created_ms":7,"id":"00000000-0000-0000-0000-000000000001","items":[{"file":"items/0","folder":"Trip/Day 1","kind":"file","name":"a.txt","size":3,"type":"public.text"}],"source":"shortcut","version":1}
        """)
    }

    @Test func aHalfWrittenItemIsNeverSeen() throws {
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(text: "hello", fileName: "Text.txt")
        #expect(outbox.waiting().isEmpty)
        try draft.commit()
        #expect(outbox.waiting().count == 1)
    }

    @Test func movingTakesTheFileAndCopyingLeavesIt() throws {
        let moved = try file("a"), copied = try file("b")
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(file: moved, name: "a", type: "public.data", move: true)
        try draft.add(file: copied, name: "b", type: "public.data", move: false)
        #expect(!FileManager.default.fileExists(atPath: moved.path))
        #expect(FileManager.default.fileExists(atPath: copied.path))
    }

    @Test func nothingSharedIsAnErrorAndLeavesNothing() throws {
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(text: "  \n ", fileName: "Text.txt")
        #expect(throws: OutboxError.empty) { try draft.commit() }
        #expect(try FileManager.default.contentsOfDirectory(atPath: outbox.boxes.path).isEmpty)
    }

    @Test func longTextBecomesAFile() throws {
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(text: String(repeating: "a", count: Outbox.maxTextBytes), fileName: "Text.txt")
        try draft.add(text: String(repeating: "a", count: Outbox.maxTextBytes + 1), fileName: "Text.txt")
        #expect(draft.manifest.items.map(\.kind) == [.text, .file])
        #expect(draft.manifest.items[1].name == "Text.txt")
    }

    @Test func oldestFirst() throws {
        for (name, time) in [("late", 30.0), ("early", 10), ("middle", 20)] {
            var draft = try outbox.begin(pc: nil, source: .share, now: Date(timeIntervalSince1970: time))
            try draft.add(text: name, fileName: "Text.txt")
            try draft.commit()
        }
        #expect(try outbox.waiting().map { try $0.manifest.get().items[0].text } == ["early", "middle", "late"])
    }

    @Test func takingMovesItOutWhole() throws {
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(file: file("photo"), name: "p", type: "public.data", move: true)
        try draft.commit()
        let target = group.appending(path: "app/Outgoing/\(draft.id.uuidString)", directoryHint: .isDirectory)
        try outbox.take(#require(outbox.waiting().first), to: target)
        #expect(outbox.waiting().isEmpty)
        #expect(FileManager.default.fileExists(atPath: target.appending(path: "items/0").path))
        #expect(try Outbox.manifest(in: target, id: draft.id).get().items.count == 1)
    }

    @Test(arguments: [
        (#"{"version":2,"anything":true}"#, OutboxError.newerVersion(2)),
        ("not json", .damaged),
        (#"{"version":1}"#, .damaged),
    ])
    func whatCantBeReadSaysSoAndStays(json: String, error: OutboxError) throws {
        let id = UUID()
        try FileManager.default.createDirectory(at: outbox.folder(id), withIntermediateDirectories: true)
        try Data(json.utf8).write(to: outbox.folder(id).appending(path: "manifest.json"))
        let entry = try #require(outbox.waiting().first)
        #expect(throws: error) { try entry.manifest.get() }
        #expect(throws: error) { try outbox.take(entry, to: group.appending(path: "x")) }
        #expect(FileManager.default.fileExists(atPath: entry.folder.path))
        outbox.discard(id)
        #expect(outbox.waiting().isEmpty)
    }

    @Test(arguments: ["../../secret", "items/../manifest.json", "items/", "items/0/../../x", "/etc/passwd", "items/٣"])
    func aPathOutOfTheItemIsRefused(path: String) {
        let manifest = OutboxManifest(
            id: UUID(), createdMs: 0, pc: nil, source: .share,
            items: [.init(kind: .file, name: "x", type: "public.data", size: 1, file: path)]
        )
        #expect(!manifest.isSound)
    }

    @Test func anItemUnderAnotherIDIsDamaged() throws {
        var draft = try outbox.begin(pc: nil, source: .share)
        try draft.add(text: "hello", fileName: "Text.txt")
        try draft.commit()
        let other = UUID()
        try FileManager.default.moveItem(at: outbox.folder(draft.id), to: outbox.folder(other))
        #expect(throws: OutboxError.damaged) { try outbox.waiting()[0].manifest.get() }
    }

    @Test func cleaningUpRemovesOnlyWhatIsOld() throws {
        let draft = try outbox.begin(pc: nil, source: .share)
        outbox.report(OutboxState(.sent, pcName: "Studio PC"), for: draft.id)
        outbox.cleanUp()
        #expect(FileManager.default.fileExists(atPath: draft.part.path))
        #expect(outbox.state(of: draft.id)?.state == .sent)
        outbox.cleanUp(now: .now + 2 * 60 * 60)
        #expect(FileManager.default.fileExists(atPath: draft.part.path))
        #expect(outbox.state(of: draft.id) == nil)
        outbox.cleanUp(now: .now + 25 * 60 * 60)
        #expect(!FileManager.default.fileExists(atPath: draft.part.path))
    }

    @Test func aFullIPhoneIsToldApart() {
        let full = NSError(domain: NSCocoaErrorDomain, code: CocoaError.Code.fileWriteOutOfSpace.rawValue)
        let posix = NSError(domain: NSCocoaErrorDomain, code: 512, userInfo: [NSUnderlyingErrorKey: NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC))])
        #expect(Outbox.explain(full) as? OutboxError == .noSpace)
        #expect(Outbox.explain(posix) as? OutboxError == .noSpace)
        #expect(!(Outbox.explain(NSError(domain: NSCocoaErrorDomain, code: 4)) is OutboxError))
    }

    @Test(.timeLimit(.minutes(1))) func aKnockIsHeard() async {
        let signal = DarwinSignal(name: "app.nectarlink.test.\(UUID().uuidString)")
        let stream = signal.stream()
        signal.post()
        for await _ in stream { return }
    }

    // MARK: Sent by the extension itself

    private func item() throws -> UUID {
        var draft = try outbox.begin(pc: "pc", source: .share)
        try draft.add(file: file("photo"), name: "IMG_1.HEIC", type: "public.heic", move: true)
        try draft.add(text: "hello", fileName: "Text.txt")
        try draft.commit()
        return draft.id
    }

    @Test func onlyOneOfTheTwoGetsIt() throws {
        let id = try item()
        let claim = try #require(outbox.claim(id))
        #expect(outbox.waiting().isEmpty && outbox.claim(id) == nil)
        #expect(claim.manifest.items.count == 2)
        #expect(try Data(contentsOf: #require(claim.file(claim.manifest.items[0]))) == Data("photo".utf8))

        // The other way round: the app has it, and there's nothing left to claim.
        let other = try item()
        let taken = group.appending(path: "app/\(other)")
        try outbox.take(#require(outbox.waiting().first { $0.id == other }), to: taken)
        #expect(outbox.claim(other) == nil)
    }

    @Test func whatIsBeingSentIsLeftAloneAndWhatWasGivenUpComesBack() throws {
        let id = try item(), start = Date.now
        let claim = try #require(outbox.claim(id, now: start))
        claim.through([1])
        #expect(outbox.takeBack(now: start.addingTimeInterval(14)))
        #expect(outbox.waiting().isEmpty)
        #expect(claim.beat(now: start.addingTimeInterval(14)))
        #expect(outbox.takeBack(now: start.addingTimeInterval(28)))
        // iOS ended the extension: nothing moves the sign of life any more.
        #expect(!outbox.takeBack(now: start.addingTimeInterval(30)))
        let entry = try #require(outbox.waiting().first)
        #expect(entry.id == id && Outbox.through(in: entry.folder) == [1])
        // It was only asleep, and learns that it's the app's now.
        #expect(!claim.beat())
        claim.giveBack()
        claim.finish()
        #expect(outbox.waiting().map(\.id) == [id])
    }

    @Test func aSignFromTheFutureIsNoSign() throws {
        let id = try item()
        _ = try #require(outbox.claim(id, now: .now.addingTimeInterval(3600)))
        #expect(!outbox.takeBack())
        #expect(outbox.waiting().map(\.id) == [id])
    }

    @Test func givenBackItWaitsForTheAppAndSentItsGone() throws {
        let first = try item()
        let claim = try #require(outbox.claim(first))
        claim.through([0])
        claim.through([1])
        claim.giveBack()
        #expect(outbox.waiting().map(\.id) == [first])
        #expect(try Outbox.through(in: #require(outbox.waiting().first).folder) == [0, 1])
        let again = try #require(outbox.claim(first))
        again.finish()
        #expect(outbox.waiting().isEmpty && !outbox.takeBack())
    }
}
