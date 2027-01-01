// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Synchronization
import Testing
@testable import NectarLink

/// iOS's time in the background, given or not, and taken back when a test says so.
@MainActor
final class FakeRun: ContinuedRun {
    var starts = true
    private(set) var shown: [Int64] = []
    private(set) var titles: [String] = []
    private(set) var finished: Bool?
    private(set) var isStarted = false
    private var ended: (@MainActor (ContinuedRunEnd) -> Void)?

    func start(title: String, subtitle: String, ended: @escaping @MainActor (ContinuedRunEnd) -> Void) -> Bool {
        guard starts else { return false }
        isStarted = true
        titles.append(title)
        self.ended = ended
        return true
    }

    func show(title: String, subtitle: String, completed: Int64, of total: Int64) {
        titles.append(title)
        shown.append(completed)
    }

    func finish(success: Bool) { finished = success }
    func end(_ end: ContinuedRunEnd) { ended?(end) }
}

/// A core that takes files and texts and keeps a queue.
final class FileNode: NectarlinkNode, @unchecked Sendable {
    struct Sent: Equatable, Sendable {
        var pc: String
        var names: [String]
        var fromApp: Bool
    }

    let sent = Mutex<[Sent]>([])
    let texts = Mutex<[String]>([])
    let links = Mutex<[String]>([])
    let cancelled = Mutex<[String]>([])
    let queue = Mutex<[FfiQueueItem]>([])
    let refusal = Mutex<NectarlinkError?>(nil)

    convenience init() { self.init(noHandle: .init()) }

    private func take(_ id: String, _ files: [FileToSend], fromApp: Bool) throws -> String {
        if let refusal = refusal.withLock({ $0 }) { throw refusal }
        let names = files.map { file in
            guard case .uri(let name, let uri, _) = file, uri.hasPrefix("nectarlink-out:") else { return "a path!" }
            return name
        }
        return sent.withLock {
            $0.append(Sent(pc: id, names: names, fromApp: fromApp))
            return "t\($0.count)"
        }
    }

    /// Runs before the caller hears the transfer's ID.
    let taken = Mutex<(@Sendable (String) async -> Void)?>(nil)

    private func hand(_ id: String, _ files: [FileToSend], fromApp: Bool) async throws -> String {
        let transfer = try take(id, files, fromApp: fromApp)
        await taken.withLock { $0 }?(transfer)
        return transfer
    }

    override func sendFiles(id: String, files: [FileToSend]) async throws -> String { try await hand(id, files, fromApp: false) }
    override func sendFilesFromApp(id: String, files: [FileToSend]) async throws -> String { try await hand(id, files, fromApp: true) }
    override func sendClipboard(id: String, text: String) async throws { texts.withLock { $0.append(text) } }
    override func openLink(id: String, url: String) async throws { links.withLock { $0.append(url) } }

    /// What goes under a name the share sheet used, and how the PC answers to texts and links.
    let finished = Mutex<[String]>([])
    let answer = Mutex<NectarlinkError?>(nil)

    private func finish(_ what: String) throws {
        if let answer = answer.withLock({ $0 }) { throw answer }
        finished.withLock { $0.append(what) }
    }

    override func finishSharedFiles(id: String, transfer: String, files: [FileToSend]) async throws -> String {
        finished.withLock { $0.append("files \(transfer)") }
        return transfer
    }
    override func finishSharedText(id: String, note: String, text: String) async throws { try finish("text \(note)") }
    override func finishSharedLink(id: String, note: String, url: String, title: String?) async throws { try finish("link \(note)") }
    override func cancelTransfer(transferId: String) { cancelled.withLock { $0.append(transferId) } }
    override func sendQueue(peerId: String?) throws -> [FfiQueueItem] { queue.withLock { $0 } }
    override func peerOffers(id: String, capability: String) throws -> Bool { true }

    static func item(_ id: String, _ status: FfiQueueStatus) -> FfiQueueItem {
        FfiQueueItem(
            id: id, seq: 1, deviceId: "pc", deviceName: "PC", kind: .files, status: status, createdAt: 0, expiresAt: 0, attempts: 0,
            title: "", detail: "", bytesTotal: 0, bytesDone: 0, filesTotal: 1, filesDone: 0, files: []
        )
    }
}

@MainActor
@Suite("TransferCenter")
struct TransferCenterTests {
    let folder: URL
    let sources: OutgoingSources
    let outbox: Outbox
    let model = makeModel()
    let router = Router()
    let node = FileNode()
    let defaults: UserDefaults
    let world = World()

    @MainActor final class World {
        var runs: [FakeRun] = []
        var givesTime = true
        var isOnScreen = true
        var notices: [TransferNotices.Kind] = []
        var workEnded = 0
    }

    init() throws {
        folder = try temporaryFolder()
        sources = OutgoingSources(root: folder.appending(path: "Outgoing"))
        outbox = Outbox(group: folder.appending(path: "group"))
        defaults = try #require(UserDefaults(suiteName: "files-\(UUID().uuidString)"))
        model.preview(node, pcs: [PreviewModel.pc()])
    }

    func makeCenter() -> TransferCenter {
        let world = world
        let center = TransferCenter(
            sources: sources, outbox: outbox,
            received: ReceivedStore(root: folder.appending(path: "Received"), notes: folder.appending(path: "received.json")),
            defaults: defaults,
            makeRun: {
                let run = FakeRun()
                run.starts = world.givesTime
                world.runs.append(run)
                return run
            },
            isOnScreen: { world.isOnScreen }, notify: { kind, _ in world.notices.append(kind) }
        )
        center.attach(model, router: router) { world.workEnded += 1 }
        return center
    }

    /// A file of `size` bytes that takes no space.
    func file(_ name: String, size: UInt64 = 4) throws -> URL {
        let url = folder.appending(path: name)
        FileManager.default.createFile(atPath: url.path, contents: nil)
        let handle = try FileHandle(forWritingTo: url)
        try handle.truncate(atOffset: size)
        try handle.close()
        return url
    }

    func until(_ what: String, _ done: @MainActor () -> Bool) async throws {
        for _ in 0..<500 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out: \(what)")
    }

    func transfer(_ id: String, _ direction: TransferDirection = .outgoing, total: UInt64 = 100, done: UInt64 = 0, _ status: TransferStatus) -> Transfer {
        PreviewModel.transfer(id, direction, ["a.bin"], total: total, done: done, status)
    }

    func transfer(_ id: String, _ status: TransferStatus) -> Transfer {
        transfer(id, .outgoing, status)
    }

    // MARK: Sending

    @Test func pickedFilesGoAndTheirNotesGoWhenDone() async throws {
        let center = makeCenter()
        let job = center.send(files: [try file("a.txt"), try file("b.txt")], to: PreviewModel.studio)
        try await until("handed over") { job.transfer == "t1" }
        #expect(node.sent.withLock { $0 } == [.init(pc: PreviewModel.studio, names: ["a.txt", "b.txt"], fromApp: false)])
        #expect(sources.batch(job.id)?.transfer == "t1")
        #expect(world.runs.isEmpty, "a small send needs no time of its own")
        center.apply(transfer("t1", .done(saved: [])))
        try await until("cleaned up") { sources.all().isEmpty }
    }

    @Test func aLargeSendAsksForTimeAndGivesItBack() async throws {
        let center = makeCenter()
        let job = center.send(files: [try file("big.bin", size: 100_000_000)], to: PreviewModel.studio)
        try await until("handed over") { job.transfer != nil }
        let run = try #require(world.runs.first)
        #expect(run.titles.first == "Sending to Studio PC")
        #expect(center.holdsNodeAwake)
        center.apply(transfer("t1", total: 100, done: 10, .running))
        center.apply(transfer("t1", total: 100, done: 60, .running))
        #expect(run.shown == run.shown.sorted())
        #expect((run.shown.last ?? 0) > 500_000)
        #expect(run.finished == nil)
        center.apply(transfer("t1", total: 100, done: 100, .done(saved: [])))
        #expect(run.finished == true)
        #expect(!center.holdsNodeAwake)
        #expect(world.workEnded == 1)
        #expect(world.runs.count == 1)
    }

    @Test func aLargeSendToAPCThatIsOffAsksForNothing() async throws {
        model.preview(node, pcs: [PreviewModel.pc(connection: .offline(lastSeen: nil))])
        let center = makeCenter()
        let job = center.send(files: [try file("big.bin", size: 100_000_000)], to: PreviewModel.studio)
        try await until("handed over") { job.transfer != nil }
        #expect(world.runs.isEmpty)
    }

    @Test func whenIOSTakesTheTimeBackItSaysPausedAndNothingIsCancelled() async throws {
        let center = makeCenter()
        let job = center.send(files: [try file("big.bin", size: 100_000_000)], to: PreviewModel.studio)
        try await until("handed over") { job.transfer != nil }
        center.apply(transfer("t1", total: 100_000_000, done: 10, .running))
        world.isOnScreen = false
        world.runs[0].end(.stopped)
        #expect(center.paused == ["t1"])
        #expect(world.notices == [.paused(what: "Sending to Studio PC")])
        #expect(!center.holdsNodeAwake)
        #expect(world.workEnded == 1)
        #expect(node.cancelled.withLock { $0 }.isEmpty)

        // Opened again: it moves, so it isn't paused any more, and a tap keeps it going.
        world.isOnScreen = true
        center.apply(transfer("t1", total: 100_000_000, done: 20, .running))
        #expect(center.paused.isEmpty)
        #expect(world.runs.count == 1, "only a tap asks again after iOS took it back")
        #expect(center.canKeepGoing(transfer("t1", total: 100_000_000, done: 20, .running)))
        #expect(center.keepGoing("t1"))
        #expect(world.runs.count == 2)
    }

    @Test func aRefusalIsSaidAndIsNoPause() async throws {
        let center = makeCenter()
        let coming = transfer("in", .incoming, total: 50_000_000, done: 5, .running)
        center.apply(coming)
        center.keepGoing("in")
        world.runs[0].end(.refused)
        #expect(center.isRefused)
        #expect(center.paused.isEmpty)
        #expect(!center.holdsNodeAwake)
        #expect(world.notices.isEmpty)
    }

    @Test func aStallGivesTheTimeBackAndGoesOnByItselfOnScreen() async throws {
        let center = makeCenter()
        center.apply(transfer("in", .incoming, total: 50_000_000, done: 5, .running))
        #expect(center.keepGoing("in"))
        center.check(now: .now + 10)
        #expect(world.runs[0].finished == nil)
        center.check(now: .now + 21)
        #expect(world.runs[0].finished == false)
        #expect(center.paused.isEmpty, "on screen nobody paused it")
        center.apply(transfer("in", .incoming, total: 50_000_000, done: 9, .running))
        #expect(world.runs.count == 2)

        world.isOnScreen = false
        center.check(now: .now + 21)
        #expect(center.paused == ["in"])
        #expect(world.notices == [.paused(what: "Receiving from Studio PC")])
    }

    @Test func keepReceivingIsOfferedForLargeOnesOnly() {
        let center = makeCenter()
        #expect(!center.canKeepGoing(transfer("a", .incoming, total: 1000, done: 5, .running)))
        let large = transfer("b", .incoming, total: 50_000_000, done: 5, .running)
        center.apply(large)
        #expect(center.canKeepGoing(large))
        center.keepGoing("b")
        #expect(!center.canKeepGoing(large))
        #expect(!center.canKeepGoing(transfer("c", .incoming, total: 50_000_000, .paused)))
    }

    @Test func aRefusedSendSaysWhyAndLeavesNothing() async throws {
        node.refusal.withLock { $0 = .Denied }
        let center = makeCenter()
        let job = center.send(files: [try file("a.txt")], to: PreviewModel.studio)
        try await until("failed") { job.isOver }
        #expect(job.phase == .failed("Studio PC doesn't allow this iPhone to do that."))
        #expect(sources.all().isEmpty)
        #expect(center.ledger.isEmpty)
    }

    @Test func filesThatCantBeOpenedAreAnError() async throws {
        let center = makeCenter()
        let job = center.send(files: [folder.appending(path: "gone")], to: PreviewModel.studio)
        try await until("failed") { job.isOver }
        #expect(job.phase == .failed("Those files can't be opened."))
    }

    @Test func cancelStopsItWhereverItIs() async throws {
        let center = makeCenter()
        let early = center.send(files: [try file("a.txt")], to: PreviewModel.studio)
        center.cancel(early)
        #expect(early.phase == .cancelled)
        let late = center.send(files: [try file("b.txt")], to: PreviewModel.studio)
        try await until("handed over") { late.transfer != nil }
        center.cancel(late)
        try await until("cancelled in the core") { node.cancelled.withLock { $0 }.contains(late.transfer ?? "") }
        center.apply(transfer(late.transfer ?? "", .cancelled))
        try await until("cleaned up") { sources.all().isEmpty }
    }

    @Test func aSendCancelledWhileItGetsReadyNeverGoesLater() async throws {
        let center = makeCenter()
        for number in 0..<20 {
            let job = center.send(files: [try file("\(number).txt")], to: PreviewModel.studio)
            await Task.yield()
            center.cancel(job)
            await job.work?.value
        }
        #expect(sources.all().filter { $0.transfer == nil }.isEmpty)
        #expect(sources.sweep(active: []).isEmpty)
    }

    @Test func filesOfAFailedSendStayForAnotherTryAndGoWhenItsCleared() async throws {
        let center = makeCenter()
        let job = center.send(files: [try file("a.txt")], to: PreviewModel.studio)
        try await until("handed over") { job.transfer == "t1" }
        node.queue.withLock { $0 = [FileNode.item("t1", .failed(why: .failed))] }
        let failed = transfer("t1", .failed(reason: "noSpace"))
        model.apply([.transfer(transfer: failed)])
        center.apply(failed)
        center.queueChanged()
        try await Task.sleep(for: .seconds(2.5))
        #expect(sources.batch(job.id) != nil)
        node.queue.withLock { $0 = [] }
        center.queueChanged()
        try await until("cleaned up") { sources.all().isEmpty }
    }

    // MARK: After the app was stopped

    @Test func whatMovedWhenTheAppWasStoppedIsPaused() async throws {
        makeCenter().apply(transfer("t9", total: 100, done: 10, .running))
        node.queue.withLock { $0 = [FileNode.item("t9", .waiting)] }
        let center = makeCenter()
        #expect(center.paused.isEmpty)
        center.nodeStarted()
        try await until("paused") { center.paused == ["t9"] }
        // One that's gone meanwhile isn't.
        node.queue.withLock { $0 = [] }
        let later = makeCenter()
        #expect(later.paused == ["t9"])
        later.nodeStarted()
        try await until("forgotten") { later.paused.isEmpty }
    }

    @Test func aBatchTheCoreNeverGotGoesOnTheNextStart() async throws {
        var batch = OutgoingSources.Batch(id: UUID(), pc: PreviewModel.studio, created: .now)
        _ = try PickedItems.add([file("a.txt")], to: &batch)
        try sources.save(batch)
        let center = makeCenter()
        center.nodeStarted()
        try await until("sent") { node.sent.withLock { $0.count } == 1 }
        #expect(center.jobs.first?.id == batch.id)
    }

    // MARK: From the extensions

    func share(to pc: String?) throws -> UUID {
        var draft = try outbox.begin(pc: pc, source: .share)
        try draft.add(file: file("p-\(UUID().uuidString)"), name: "p.heic", type: "public.heic", move: true)
        try draft.add(text: "hello", fileName: "Text.txt")
        draft.add(link: URL(string: "https://nectarlink.org")!)
        try draft.commit()
        return draft.id
    }

    @Test func aShareIsTakenSentAndReported() async throws {
        let id = try share(to: PreviewModel.studio)
        let center = makeCenter()
        await center.takeOutbox()
        #expect(outbox.waiting().isEmpty)
        #expect(node.sent.withLock { $0 } == [.init(pc: PreviewModel.studio, names: ["p.heic"], fromApp: true)])
        #expect(node.texts.withLock { $0 } == ["hello"])
        #expect(node.links.withLock { $0 } == ["https://nectarlink.org"])
        #expect(outbox.state(of: id)?.state == .taken)
        center.apply(transfer("t1", .done(saved: [])))
        #expect(outbox.state(of: id) == OutboxState(.sent, pcName: "Studio PC"))
        try await until("cleaned up") { sources.all().isEmpty }
    }

    /// The share sheet sent some of it before iOS ended it.
    private func begun(through: Set<Int>) throws -> UUID {
        let id = try share(to: PreviewModel.studio)
        let claim = try #require(outbox.claim(id))
        if !through.isEmpty { claim.through(through) }
        claim.giveBack()
        return id
    }

    @Test func whatTheShareSheetBeganIsFinishedUnderItsNames() async throws {
        let id = try begun(through: [])
        await makeCenter().takeOutbox()
        #expect(node.finished.withLock { $0 } == ["files app_\(id)", "text \(id)/1", "link \(id)/2"])
        // Nothing went the usual way as well.
        #expect(node.sent.withLock { $0.isEmpty } && node.texts.withLock { $0.isEmpty } && node.links.withLock { $0.isEmpty })
    }

    @Test func onlyTheRestOfItGoes() async throws {
        let id = try begun(through: [0, 1])
        await makeCenter().takeOutbox()
        #expect(node.finished.withLock { $0 } == ["link \(id)/2"])
        #expect(outbox.state(of: id)?.state == .sent)
        #expect(sources.all().isEmpty)
    }

    @Test func aTextThatMayHaveArrivedWaitsForThePCsWord() async throws {
        let id = try begun(through: [0])
        node.answer.withLock { $0 = .Offline }
        let center = makeCenter()
        await center.takeOutbox()
        #expect(outbox.state(of: id)?.state == .waiting)
        #expect(sources.all().map(\.begun) == [["\(id)/1", "\(id)/2"]])
        #expect(node.texts.withLock { $0.isEmpty }, "it might come twice")
        node.answer.withLock { $0 = nil }
        center.connected("another")
        center.connected(PreviewModel.studio)
        try await until("the PC took both") { node.finished.withLock { $0 } == ["text \(id)/1", "link \(id)/2"] }
        try await until("cleaned up") { sources.all().isEmpty }
    }

    @Test func aPCThatNeverTookAKeyGetsItTheUsualWay() async throws {
        _ = try begun(through: [0])
        node.answer.withLock { $0 = .Unsupported }
        await makeCenter().takeOutbox()
        #expect(node.texts.withLock { $0 } == ["hello"] && node.links.withLock { $0 } == ["https://nectarlink.org"])
    }

    @Test func oneThatIsOverBeforeItsIDIsKnownIsStillFinished() async throws {
        let center = makeCenter(), model = model
        node.taken.withLock {
            $0 = { id in
                await MainActor.run {
                    let done = PreviewModel.transfer(id, .outgoing, ["p.heic"], total: 4, done: 4, .done(saved: []))
                    model.apply([.transfer(transfer: done)])
                    center.apply(done)
                }
            }
        }
        let id = try share(to: PreviewModel.studio)
        await center.takeOutbox()
        #expect(outbox.state(of: id)?.state == .sent)
        #expect(center.ledger.isEmpty)
        try await until("cleaned up") { sources.all().isEmpty }
    }

    @Test func aKnockWhileTheAppRunsIsEnough() async throws {
        let center = makeCenter()
        center.nodeStarted()
        try await Task.sleep(for: .milliseconds(100))
        _ = try share(to: PreviewModel.studio)
        DarwinSignal.outbox.post()
        try await until("sent") { node.sent.withLock { $0.count } == 1 }
        withExtendedLifetime(center) {}
    }

    @Test func aShareForAPCThatIsGoneAsksWhich() async throws {
        _ = try share(to: "gone")
        let center = makeCenter()
        await center.takeOutbox()
        #expect(center.undecided.count == 1)
        #expect(router.sheet == .sendWaiting)
        #expect(node.sent.withLock { $0 }.isEmpty)
        await center.decide(PreviewModel.studio)
        #expect(node.sent.withLock { $0 }.map(\.pc) == [PreviewModel.studio])
        #expect(center.undecided.isEmpty)
    }

    @Test func aShareToAPCThatIsOffWaits() async throws {
        model.preview(node, pcs: [PreviewModel.pc(connection: .offline(lastSeen: nil))])
        let id = try share(to: PreviewModel.studio)
        await makeCenter().takeOutbox()
        #expect(outbox.state(of: id) == OutboxState(.waiting, pcName: "Studio PC"))
    }

    @Test func aDamagedShareIsSaidOnceAndNotKept() async throws {
        let id = try share(to: PreviewModel.studio)
        try Data("x".utf8).write(to: folder.appending(path: "group/outbox/\(id.uuidString)/manifest.json"))
        await makeCenter().takeOutbox()
        #expect(outbox.waiting().isEmpty)
        #expect(outbox.state(of: id)?.state == .failed)
        #expect(model.lastError?.text == "Something you shared couldn't be read. Share it again.")
    }

    /// The iPhone is locked while the app goes on in the background: what was shared then used to
    /// be thrown away as damaged.
    @Test func aShareThatCantBeReadNowWaits() async throws {
        let id = try share(to: PreviewModel.studio)
        let manifest = folder.appending(path: "group/outbox/\(id.uuidString)/manifest.json"), away = folder.appending(path: "away.json")
        try FileManager.default.moveItem(at: manifest, to: away)
        try FileManager.default.createDirectory(at: manifest, withIntermediateDirectories: false)
        let center = makeCenter()
        await center.takeOutbox()
        #expect(outbox.waiting().count == 1 && outbox.state(of: id) == nil && model.lastError == nil)
        try FileManager.default.removeItem(at: manifest)
        try FileManager.default.moveItem(at: away, to: manifest)
        await center.takeOutbox()
        #expect(outbox.waiting().isEmpty && node.sent.withLock { $0 }.count == 1)
    }

    // MARK: Receiving

    @Test func whatArrivesOffScreenIsSaid() throws {
        let center = makeCenter()
        center.apply(transfer("in", .incoming, total: 100, done: 5, .running))
        world.isOnScreen = false
        center.apply(transfer("in", .incoming, total: 100, done: 100, .done(saved: ["/x/Received/a.bin"])))
        #expect(world.notices == [.received(what: "a.bin", pc: "Studio PC", files: 1)])
    }

    @Test func aDocumentHandedOverOpensTheListAndTheFile() throws {
        let center = makeCenter()
        let received = folder.appending(path: "Received")
        try FileManager.default.createDirectory(at: received, withIntermediateDirectories: true)
        try Data("x".utf8).write(to: received.appending(path: "a.pdf"))
        var transfer = transfer("in", .incoming, .done(saved: ["/old/container/Documents/Received/a.pdf"]))
        transfer.openOnArrival = true
        center.apply(transfer)
        #expect(router.homePath == [.received])
        #expect(center.received.opened?.lastPathComponent == "a.pdf")
    }
}
