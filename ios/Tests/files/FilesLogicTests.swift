// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import PDFKit
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import NectarLink

@MainActor
@Suite("ReceivedStore")
struct ReceivedStoreTests {
    let folder: URL
    let root: URL
    let store: ReceivedStore

    init() throws {
        folder = try temporaryFolder()
        root = folder.appending(path: "Received", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        store = ReceivedStore(root: root, notes: folder.appending(path: "received.json"))
    }

    @Test func listsWhatIsThereWithWhereItCameFrom() async throws {
        try Data("abc".utf8).write(to: root.appending(path: "a.txt"))
        try FileManager.default.createDirectory(at: root.appending(path: "Trip"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: root.appending(path: ".nectarlink-incoming"), withIntermediateDirectories: true)
        store.arrived(["/gone/Received/a.txt"], from: PreviewModel.transfer("1", .incoming, ["a.txt"], total: 3, done: 3, .done(saved: [])), pc: "Studio PC")
        await store.reload()
        let items = try #require(store.items)
        #expect(Set(items.map(\.name)) == ["a.txt", "Trip"])
        let file = try #require(items.first { $0.name == "a.txt" })
        #expect(file.size == 3)
        #expect(file.pc == "Studio PC")
        #expect(items.first { $0.name == "Trip" }?.isFolder == true)
        // Kept for the next start of the app.
        let again = ReceivedStore(root: root, notes: folder.appending(path: "received.json"))
        await again.reload()
        #expect(again.items?.first { $0.name == "a.txt" }?.pc == "Studio PC")
    }

    @Test func deletesForGood() async throws {
        try Data("abc".utf8).write(to: root.appending(path: "a.txt"))
        await store.reload()
        try await store.delete(try #require(store.items))
        #expect(store.items == [])
        #expect(!FileManager.default.fileExists(atPath: root.appending(path: "a.txt").path))
    }

    @Test func findsAFileByAPathFromBeforeAnUpdate() throws {
        try FileManager.default.createDirectory(at: root.appending(path: "Trip"), withIntermediateDirectories: true)
        try Data("x".utf8).write(to: root.appending(path: "Trip/a b.txt"))
        #expect(ReceivedStore.url(forStored: "/var/old/Documents/Received/Trip/a b.txt", in: root)?.lastPathComponent == "a b.txt")
        #expect(ReceivedStore.url(forStored: "/var/old/Documents/Received/gone.txt", in: root) == nil)
        #expect(ReceivedStore.url(forStored: "/var/old/Documents/Received/../../received.json", in: root) == nil)
        #expect(ReceivedStore.url(forStored: "/var/old/Documents/Received", in: root) == nil)
        #expect(ReceivedStore.url(forStored: "", in: root) == nil)
    }

    @Test func followsTheFolder() async throws {
        let following = Task { await store.follow() }
        defer { following.cancel() }
        for _ in 0..<200 where store.items == nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(store.items == [])
        try Data("x".utf8).write(to: root.appending(path: "new.txt"))
        for _ in 0..<300 where store.items?.isEmpty != false { try await Task.sleep(for: .milliseconds(10)) }
        #expect(store.items?.map(\.name) == ["new.txt"])
    }

    @Test func onlyPicturesAndVideosGoToPhotos() {
        let item = { (name: String, type: UTType?, folder: Bool) in
            ReceivedItem(name: name, url: root, isFolder: folder, size: 1, date: .now, type: type, pc: nil).isPhotoOrVideo
        }
        #expect(item("a.heic", .heic, false))
        #expect(item("a.mov", .quickTimeMovie, false))
        #expect(!item("a.pdf", .pdf, false))
        #expect(!item("a", nil, false))
        #expect(!item("a", .folder, true))
    }
}

@Suite("ScanDocument")
struct ScanDocumentTests {
    @Test func tenPagesBecomeOneSmallPDF() throws {
        let url = try temporaryFolder().appending(path: "scan.pdf")
        try ScanDocument.write(count: 10, to: url, title: "Scan") { page($0) }
        let document = try #require(PDFDocument(url: url))
        #expect(document.pageCount == 10)
        let size = try #require(document.page(at: 0)).bounds(for: .mediaBox).size
        #expect(abs(size.height - 842) < 1)
        #expect(abs(size.width - 595) < 2)
        let bytes = try #require(url.resourceValues(forKeys: [.fileSizeKey]).fileSize)
        // Ten pages of 1240 by 1754 are 87 MB as pixels.
        #expect(bytes < 10_000_000)
    }

    @Test func aPageThatCantBeReadLeavesNoHalfScan() throws {
        let url = try temporaryFolder().appending(path: "scan.pdf")
        #expect(throws: ScanDocument.Failure.self) { try ScanDocument.write(count: 3, to: url, title: "") { $0 == 1 ? nil : page($0) } }
        #expect(!FileManager.default.fileExists(atPath: url.path))
        #expect(throws: ScanDocument.Failure.self) { try ScanDocument.write(count: 0, to: url, title: "") { page($0) } }
    }

    @Test func wideAndTallPagesKeepTheirShape() {
        #expect(ScanDocument.size(width: 100, height: 200) == CGSize(width: 421, height: 842))
        #expect(ScanDocument.size(width: 200, height: 100) == CGSize(width: 842, height: 421))
        #expect(ScanDocument.size(width: 0, height: 0).width > 0)
    }

    @Test func namesAreGoodForAnyPC() throws {
        let zone = try #require(TimeZone(secondsFromGMT: 0))
        #expect(ScanDocument.name(at: Date(timeIntervalSince1970: 0), in: zone) == "Scan 1970-01-01 00.00")
        #expect(ScanDocument.fileName("Invoice 3/4: March", otherwise: "x") == "Invoice 3-4- March.pdf")
        #expect(ScanDocument.fileName("a.PDF", otherwise: "x") == "a.pdf")
        #expect(ScanDocument.fileName(" .. ", otherwise: "Scan") == "Scan.pdf")
        #expect(ScanDocument.fileName(String(repeating: "ü", count: 300), otherwise: "x").utf8.count <= 204)
    }

    private func page(_ number: Int) -> CGImage? {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: 1240, height: 1754), format: format).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 1240, height: 1754))
            ("Page \(number)" as NSString).draw(at: CGPoint(x: 100, y: 100), withAttributes: [.font: UIFont.systemFont(ofSize: 90)])
        }.cgImage
    }
}

@MainActor
@Suite("Send words")
struct SendViewTests {
    let job = SendJob(pc: "pc", picked: 12)

    func view(_ transfer: Transfer?, reachable: Bool = true, goesOn: Bool = false) -> SendView {
        SendView(job: job, transfer: transfer, pcName: "Studio PC", isReachable: reachable, goesOn: goesOn)
    }

    func transfer(_ status: TransferStatus, done: UInt64 = 0) -> Transfer {
        PreviewModel.transfer("t", .outgoing, ["a", "b", "c"], total: 30, done: done, status)
    }

    @Test func eachStateHasItsWords() {
        job.phase = .gathering(done: 2, fraction: 0.5)
        #expect(view(nil).detail == "3 of 12")
        job.phase = .handedOver("t")
        var batch = OutgoingSources.Batch(id: job.id, pc: "pc", created: .now)
        batch.items = (0..<3).map { .init(name: "\($0)", folder: nil, size: 10, place: .own("items/\($0)")) }
        job.batch = batch
        let running = view(transfer(.running, done: 12), goesOn: true)
        #expect(running.heading == "Sending to Studio PC")
        #expect(running.detail.hasPrefix("Sending 2 of 3"))
        #expect(running.note == "You can leave the app.")
        #expect(view(transfer(.running, done: 12)).note == nil, "never promised without iOS's leave")
        #expect(view(nil).detail == "Waiting for Studio PC.")
        #expect(view(transfer(.waiting), reachable: false).note != nil)
        #expect(view(transfer(.waiting)).heading == "3 files" && view(nil).heading == "3 files", "nothing is being sent yet")
        #expect(view(transfer(.waiting)).fraction == 0 && view(nil).fraction == 0, "and nothing moves")
        let done = view(transfer(.done(saved: []), done: 30))
        #expect(done.isDone && done.heading == "Sent to Studio PC")
        let failed = view(transfer(.failed(reason: "noSpace")))
        #expect(failed.canRetry && failed.detail == "Not enough space on Studio PC.")
    }

    @Test func failuresAreAboutTheRightDevice() {
        #expect(TransferWords.failure("noSpace", incoming: true, pc: "PC") == "Not enough space on this iPhone.")
        #expect(TransferWords.failure("denied", incoming: false, pc: "PC") == "PC doesn't accept files from this iPhone.")
        #expect(QueueWords.reason(.fileChanged(name: "a.txt"), pc: "PC").contains("changed"))
        #expect(!QueueWords.reason(.fileGone(name: "a.txt"), pc: "PC").contains("a.txt"))
        #expect(QueueWords.reason(.peerFull, pc: "PC") == "Not enough space on PC.")
        #expect(QueueWords.reason(.expiredTwoWeeks, pc: "PC") == "It waited too long for PC and was dropped.")
        #expect(!TransferWords.failure("new", incoming: false, pc: "PC").isEmpty)
    }

    @Test func aFullIPhoneIsSaidWhilePreparing() {
        let full = NSError(domain: NSCocoaErrorDomain, code: CocoaError.Code.fileWriteOutOfSpace.rawValue)
        #expect(TransferWords.failure(preparing: full) { _ in "?" } == "Not enough space on this iPhone to get them ready.")
        #expect(TransferWords.failure(preparing: NectarlinkError.Offline) { _ in "core" } == "core")
    }
}

@MainActor
@Suite("Shortcuts and Controls", .serialized)
struct PCActionTests {
    let group: URL
    let notes: ControlNotes

    init() throws {
        group = try temporaryFolder()
        notes = ControlNotes(group: group)
    }

    func snapshot(connectedOnce: Bool = true, pcs: [Snapshot.PC]? = nil) -> Snapshot {
        let pcs = pcs ?? [
            .init(id: "a", name: "Studio PC", os: "windows", link: .offline, deck: [.init(id: "x/y", label: "Mute", icon: "mic_off", page: "Main")]),
            .init(id: "b", name: "Laptop", os: "linux", link: .offline),
        ]
        return Snapshot(writtenMs: 0, connectedOnce: connectedOnce, selected: "b", pcs: pcs)
    }

    /// Sets who does the actions, for one test.
    func running(_ run: (@MainActor (PCAction, String, (@MainActor (Double) -> Void)?) async throws -> PCActionResult)?, _ test: () async throws -> Void) async throws {
        let before = PCActionDesk.run
        defer { PCActionDesk.run = before }
        PCActionDesk.run = run
        try await test()
    }

    @Test func withoutAChoiceItsThePCInUse() async throws {
        var asked: [String] = []
        try await running({ _, pc, _ in asked.append(pc); return .done }) {
            try await PCActionDesk.perform(.lock, on: nil, snapshot: snapshot(), group: group)
            try await PCActionDesk.perform(.lock, on: "a", snapshot: snapshot(), group: group)
        }
        #expect(asked == ["b", "a"])
    }

    @Test func failuresAreHonestAndTheControlSaysThem() async throws {
        try await running({ _, _, _ in throw PCActionError.noAnswer("Studio PC") }) {
            await #expect(throws: PCActionError("Studio PC didn't answer.")) {
                try await PCActionDesk.perform(.wake, on: "a", snapshot: snapshot(), group: group)
            }
        }
        #expect(notes.read(control: "wake") == "Studio PC didn't answer.")
        try await running({ _, _, _ in .done }) { try await PCActionDesk.perform(.wake, on: "a", snapshot: snapshot(), group: group) }
        #expect(notes.read(control: "wake") == nil)
    }

    @Test func nothingIsClaimedBeforeTheAppWasEverUsed() async throws {
        try await running({ _, _, _ in .done }) {
            await #expect(throws: PCActionError.noPC) { try await PCActionDesk.perform(.lock, on: nil, snapshot: nil, group: group) }
            await #expect(throws: PCActionError.noPC) { try await PCActionDesk.perform(.lock, on: nil, snapshot: snapshot(pcs: []), group: group) }
            await #expect(throws: PCActionError.noPC) { try await PCActionDesk.perform(.lock, on: "unpaired", snapshot: snapshot(), group: group) }
            await #expect(throws: PCActionError.openFirst) {
                try await PCActionDesk.perform(.lock, on: "a", snapshot: snapshot(connectedOnce: false), group: group)
            }
        }
        // In the widget extension nobody does them.
        try await running(nil) {
            await #expect(throws: PCActionError.openFirst) { try await PCActionDesk.perform(.lock, on: "a", snapshot: snapshot(), group: group) }
        }
    }

    @Test func aTileIsKnownByItsPCAndItsOwnID() throws {
        let pc = snapshot().pcs[0]
        let tile = DeckTileEntity(pc.deck[0], of: pc)
        let parts = try #require(DeckTileEntity.parts(of: tile.id))
        #expect(parts.pc == "a" && parts.tile == "x/y")
        #expect(tile.place == "Studio PC, Main")
        #expect(tile.icon == "mic.slash")
        #expect(DeckTileEntity.parts(of: "x") == nil)
        #expect(DeckTileEntity.parts(of: "/x") == nil)
        #expect(DeckSymbol.name(for: "something new") == "square.grid.2x2")
    }

    /// A PC that takes what it's asked to.
    final class PCNode: NectarlinkNode, @unchecked Sendable {
        nonisolated(unsafe) var asked: [String] = []
        nonisolated(unsafe) var refusal: NectarlinkError?
        convenience init() { self.init(noHandle: .init()) }
        private func note(_ what: String) throws {
            if let refusal { throw refusal }
            asked.append(what)
        }
        override func pcPower(id: String, sleep: Bool) async throws { try note(sleep ? "sleep" : "lock") }
        override func wake(id: String, network: UInt64?) async throws { try note("wake") }
        override func ring(id: String, on: Bool) async throws { try note(on ? "ring" : "stop") }
        override func deckPress(id: String, tile: String) async throws { try note("tile \(tile)") }
        override func sendClipboard(id: String, text: String) async throws { try note("text \(text)") }
        override func openLink(id: String, url: String) async throws { try note("link \(url)") }
        override func sendClipboardImage(id: String, mime: String, bytes: Data) async throws {
            try note("picture \(mime) \(bytes.starts(with: [0xFF, 0xD8, 0xFF]) ? "jpeg" : "other")")
        }
    }

    func runner(_ node: PCNode, connection: PC.Connection = .connected(.init())) -> PCActionRunner {
        let model = makeModel()
        model.preview(node, pcs: [PreviewModel.pc(connection: connection)])
        return PCActionRunner(model: model)
    }

    @Test func eachActionAsksThePCForTheRightThing() async throws {
        let node = PCNode()
        let runner = runner(node)
        let pc = PreviewModel.studio
        for action in [PCAction.lock, .wake, .ring, .tile("mute"), .text("hi"), .link(URL(string: "https://a.b/c")!)] {
            #expect(try await runner.run(action, on: pc) == .done)
        }
        #expect(node.asked == ["lock", "wake", "ring", "tile mute", "text hi", "link https://a.b/c"])
        await #expect(throws: PCActionError.self) { try await runner.run(.text(""), on: pc) }
    }

    /// Photos copies a HEIC. Each time the user sends it, it goes, whatever went before.
    @Test func aCopiedPhotoGoesAsAJPEGEachTime() async throws {
        let heic = try CopiedPictureTests.file(.heic, turn: .right)
        let board = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: board.name) }
        board.setData(heic, forPasteboardType: UTType.heic.identifier)
        #expect(PCActionRunner.read(board) == .image(heic))
        // With a JPEG beside it, that one goes.
        let jpeg = try CopiedPictureTests.file(.jpeg)
        board.setItems([[UTType.heic.identifier: heic, UTType.jpeg.identifier: jpeg]])
        #expect(PCActionRunner.read(board) == .image(jpeg))
        board.setItems([["app.nectarlink.none": Data([1])]])
        #expect(PCActionRunner.read(board) == nil)

        let provider = NSItemProvider()
        provider.registerDataRepresentation(for: .heic, visibility: .all) { give in
            give(heic, nil)
            return nil
        }
        let node = PCNode()
        let model = makeModel()
        let pc = PreviewModel.pc()
        model.preview(node, pcs: [pc])
        for _ in 0..<2 { #expect(await model.sendClip([provider], to: pc) != nil) }
        #expect(node.asked == ["picture image/jpeg jpeg", "picture image/jpeg jpeg"])
    }

    @Test func aPCThatIsOffCanBeWokenAndGetsTextsLaterButCantBeLocked() async throws {
        let node = PCNode()
        // Not reconnecting: there's nothing to wait for, so the test doesn't either.
        let model = makeModel()
        var pc = PreviewModel.pc(connection: .offline(lastSeen: nil))
        pc.reconnect = false
        model.preview(node, pcs: [pc])
        let runner = PCActionRunner(model: model)
        #expect(try await runner.run(.wake, on: pc.id) == .done)
        #expect(try await runner.run(.text("hi"), on: pc.id) == .waiting)
        await #expect(throws: PCActionError("Studio PC didn't answer.")) { try await runner.run(.lock, on: pc.id) }
        #expect(node.asked == ["wake", "text hi"])
    }

    @Test func aRefusalIsNotCalledNoAnswer() async {
        let node = PCNode()
        node.refusal = .Denied
        await #expect(throws: PCActionError("Studio PC doesn't allow this iPhone to do that.")) {
            try await runner(node).run(.lock, on: PreviewModel.studio)
        }
        node.refusal = .Timeout
        await #expect(throws: PCActionError("Studio PC didn't answer.")) { try await runner(node).run(.lock, on: PreviewModel.studio) }
    }

    /// Sends files and says how far they are.
    final class SendingNode: NectarlinkNode, @unchecked Sendable {
        convenience init() { self.init(noHandle: .init()) }
        override func sendFilesFromApp(id: String, files: [FileToSend]) async throws -> String { "t" }
        override func peerOffers(id: String, capability: String) throws -> Bool { true }
    }

    @Test func aLargeSendGoesOnWhileItMovesAndSaysHowFarItIs() async throws {
        let folder = try temporaryFolder(), file = folder.appending(path: "a")
        try Data("abcd".utf8).write(to: file)
        let model = makeModel()
        model.preview(SendingNode(), pcs: [PreviewModel.pc()])
        let center = TransferCenter(
            sources: OutgoingSources(root: folder.appending(path: "Outgoing")), outbox: nil,
            received: ReceivedStore(root: folder, notes: folder.appending(path: "n")), makeRun: { FakeRun() }, notify: { _, _ in }
        )
        center.attach(model, router: Router()) {}
        var heard: [Double] = []
        let sending = Task { try await PCActionRunner(model: model, center: center).run(.files([file], names: ["a.txt"]), on: PreviewModel.studio) { heard.append($0) } }
        for _ in 0..<200 where center.jobs.first?.transfer == nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(center.holdsNodeAwake)
        for done in [1, 2, 3] as [UInt64] {
            model.apply([.transfer(transfer: PreviewModel.transfer("t", .outgoing, ["a.txt"], total: 4, done: done, .running))])
            try await Task.sleep(for: .milliseconds(150))
        }
        model.apply([.transfer(transfer: PreviewModel.transfer("t", .outgoing, ["a.txt"], total: 4, done: 4, .done(saved: [])))])
        #expect(try await sending.value == .done)
        #expect(heard == heard.sorted() && heard.count >= 3 && heard.last == 1)
        #expect(!center.holdsNodeAwake)
    }

    @Test func itGivesUpInTime() async {
        await #expect(throws: PCActionRunner.TimedOut.self) {
            try await PCActionRunner.within(.milliseconds(50)) { try await Task.sleep(for: .seconds(30)) }
        }
    }
}
