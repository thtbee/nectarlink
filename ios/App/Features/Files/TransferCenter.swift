// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation
import Synchronization
import UIKit
import os

/// Files on their way, in both directions: gets them ready, hands them to the core, takes
/// what extensions left, keeps large ones going after the user left the app, and says so
/// when iOS stops them.
@MainActor
@Observable
final class TransferCenter {
    static let shared: TransferCenter = {
        #if DEBUG
        if let made = FilesPreview.center() { return made }
        #endif
        return TransferCenter()
    }()

    /// From here on a transfer asks iOS for time in the background. Smaller ones are done
    /// in the seconds the app has anyway.
    static let largeBytes: Int64 = 25_000_000
    static let manyFiles = 20

    // MARK: State

    /// What's being sent since the app started, newest first.
    private(set) var jobs: [SendJob] = []
    /// Transfers iOS stopped, until they move again. Kept over a restart.
    private(set) var paused: Set<String> = []
    /// Things from the share sheet whose PC isn't known: the user has to say.
    private(set) var undecided: [OutgoingSources.Batch] = []
    /// The app has iOS's leave to go on in the background.
    private(set) var isContinuing = false
    /// iOS said no the last time it was asked, so a large file needs the app to stay open.
    private(set) var isRefused = false

    /// Whether the core has to keep running although the app isn't on screen.
    var holdsNodeAwake: Bool { isContinuing || holds > 0 }

    /// Something else that has iOS's leave to go on: a Shortcut on iOS 27.
    @ObservationIgnored private var holds = 0

    func hold() {
        holds += 1
    }

    func release() {
        holds -= 1
        if !holdsNodeAwake { workEnded() }
    }

    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private weak var router: Router?
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored let received: ReceivedStore
    @ObservationIgnored private let sources: OutgoingSources
    @ObservationIgnored private let outbox: Outbox?
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let makeRun: @MainActor () -> any ContinuedRun
    @ObservationIgnored private let isOnScreen: @MainActor () -> Bool
    @ObservationIgnored private let notify: @MainActor (TransferNotices.Kind, String) -> Void

    @ObservationIgnored private(set) var ledger = WorkLedger()
    @ObservationIgnored private var run: (any ContinuedRun)?
    @ObservationIgnored private var ticking: Task<Void, Never>?
    @ObservationIgnored private var listening: Task<Void, Never>?
    /// What the user asked to have done, also after leaving: only this keeps the app going.
    @ObservationIgnored private var wanted: Set<String> = []
    /// Transfers whose files had to be gathered first.
    @ObservationIgnored private var gathered: Set<String> = []
    /// Moving when last seen, on disk: if the app is stopped without a word, this is what was paused.
    @ObservationIgnored private var moving: Set<String> = []
    @ObservationIgnored private var isTakingOutbox = false
    @ObservationIgnored private var outboxChangedMeanwhile = false
    @ObservationIgnored private var again: Task<Void, Never>?
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "transfers")

    private static let pausedKey = "transfers.paused"
    private static let movingKey = "transfers.moving"

    init(
        sources: OutgoingSources = .shared,
        outbox: Outbox? = AppGroup.container.map(Outbox.init(group:)),
        received: ReceivedStore = .shared,
        defaults: UserDefaults = .standard,
        makeRun: @escaping @MainActor () -> any ContinuedRun = { SystemContinuedRun() },
        isOnScreen: @escaping @MainActor () -> Bool = { UIApplication.shared.applicationState != .background },
        notify: @escaping @MainActor (TransferNotices.Kind, String) -> Void = { TransferNotices.post($0, id: $1) }
    ) {
        self.sources = sources
        self.outbox = outbox
        self.received = received
        self.defaults = defaults
        self.makeRun = makeRun
        self.isOnScreen = isOnScreen
        self.notify = notify
        paused = Set(defaults.stringArray(forKey: Self.pausedKey) ?? [])
        moving = Set(defaults.stringArray(forKey: Self.movingKey) ?? [])
    }

    // MARK: Called by the shell

    /// `workEnded` is called when nothing keeps the core awake any more.
    func attach(_ model: AppModel, router: Router, workEnded: @escaping @MainActor () -> Void) {
        self.model = model
        self.router = router
        self.workEnded = workEnded
    }

    /// The core runs: whatever was left behind goes on, and what extensions left is taken.
    func nodeStarted() {
        listen()
        TransferNotices.clearPaused()
        Task {
            await goOn()
            await takeOutbox()
        }
    }

    func apply(_ transfer: Transfer) {
        let id = transfer.id
        if transfer.isOver {
            let wasKnown = ledger.pieces[id] != nil
            ledger.end(id)
            setPaused(id, false)
            setMoving(id, false)
            wanted.remove(id)
            finished(transfer, wasKnown: wasKnown)
        } else {
            let piece = WorkLedger.Piece(transfer, gathered: gathered.contains(id))
            ledger.set(id, piece)
            if case .moving(let bytes) = piece.step, bytes > 0 {
                setPaused(id, false)
                setMoving(id, true)
                // It stood still so long that the time was given back, and goes on now.
                if wanted.contains(id), run == nil, isOnScreen() { startRun() }
            }
            if transfer.status == .paused {
                // Paused by hand, here or on the PC: that isn't iOS's doing.
                setMoving(id, false)
                wanted.remove(id)
            }
        }
        update()
    }

    /// The core's queue changed: files of something that was cancelled or cleared can go.
    func queueChanged() {
        guard let model, sweeping == nil else { return }
        sweeping = Task {
            // Several changes come together.
            try? await Task.sleep(for: .seconds(2))
            sweeping = nil
            guard let queue = try? await model.attempt({ try $0.sendQueue(peerId: nil) }) else { return }
            await sweep(Set(queue.map(\.id)))
        }
    }
    @ObservationIgnored private var sweeping: Task<Void, Never>?

    // MARK: Sending

    /// Sends what was picked in Files, folders included. Nothing is copied.
    @discardableResult
    func send(files urls: [URL], to pc: String) -> SendJob {
        begin(SendJob(pc: pc, picked: urls.count), expects: nil) { [sources] job in
            let (batch, skipped, cloud) = try await Self.inBackground {
                var batch = OutgoingSources.Batch(id: job.id, pc: pc, created: .now)
                let result = try PickedItems.add(urls, to: &batch)
                try sources.save(batch)
                return (batch, result.skipped, result.cloud)
            }
            job.skipped = skipped
            job.batch = batch
            self.expect(batch.bytes, files: batch.items.count, for: job)
            for (done, item) in cloud.enumerated() {
                self.gathering(job, done: done, of: cloud.count, fraction: 0)
                try await Self.fetch(OutgoingSources.address(batch.id, item.item), from: sources)
            }
            return batch
        }
    }

    /// Sends photos and videos from Apple's picker, as they are in the library.
    @discardableResult
    func send(photos providers: [NSItemProvider], liveVideos: Bool, to pc: String) -> SendJob {
        // The picker doesn't say how large they are: a video counts as a large file, a photo as 5 MB.
        let guess = providers.reduce(Int64(0)) { sum, provider in
            sum + (ItemTypes.isVideo(provider.registeredContentTypes) ? WorkLedger.unknownSize : WorkLedger.unknownSize / 10)
        }
        let count = providers.count, picked = PickedPhotos(providers)
        return begin(SendJob(pc: pc, picked: count), expects: guess) { [sources] job in
            try sources.prepareFolder(job.id)
            var batch = OutgoingSources.Batch(id: job.id, pc: pc, created: .now)
            let folder = sources.folder(job.id)
            let numbers = Counter()
            var full = false
            for done in 0..<count {
                try Task.checkCancellation()
                self.gathering(job, done: done, of: count, fraction: 0)
                do {
                    batch.items += try await PhotoExport.export(picked.providers[done], liveVideo: liveVideos, to: folder, number: { numbers.next() }) { fraction in
                        Task { @MainActor in self.gathering(job, done: done, of: count, fraction: fraction) }
                    }
                } catch is CancellationError {
                    throw CancellationError()
                } catch {
                    if TransferWords.isFull(error) {
                        full = true
                        break
                    }
                    Self.log.notice("a photo couldn't be taken out: \((error as NSError).code, privacy: .public)")
                    job.skipped += 1
                }
            }
            if full { throw PickedItems.Failure.noSpace }
            guard !batch.items.isEmpty else { throw TransferWords.PhotoFailure.notFetched }
            try sources.save(batch)
            job.batch = batch
            return batch
        }
    }

    /// Sends files the app made: they're moved into the batch. `fromApp` for something
    /// another app handed over, which stays off the PC's clipboard.
    @discardableResult
    func send(own files: [(url: URL, name: String)], fromApp: Bool = false, to pc: String) -> SendJob {
        begin(SendJob(pc: pc, picked: files.count), expects: nil) { [sources] job in
            let batch = try await Self.inBackground {
                try sources.prepareFolder(job.id)
                var batch = OutgoingSources.Batch(id: job.id, pc: pc, created: .now)
                batch.fromApp = fromApp
                for (number, file) in files.enumerated() {
                    let path = "items/\(number)"
                    let target = sources.folder(job.id).appending(path: path)
                    try FileManager.default.moveItem(at: file.url, to: target)
                    try FileManager.default.setAttributes(
                        [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication], ofItemAtPath: target.path
                    )
                    let size = try target.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
                    batch.items.append(.init(name: file.name, folder: nil, size: Int64(size), place: .own(path)))
                }
                try sources.save(batch)
                return batch
            }
            job.batch = batch
            self.expect(batch.bytes, files: batch.items.count, for: job)
            return batch
        }
    }

    /// Stops a send, wherever it is, and deletes what was made for it.
    func cancel(_ job: SendJob) {
        job.work?.cancel()
        if let transfer = job.transfer {
            Task { await model?.perform(pc: job.pc) { $0.cancelTransfer(transferId: transfer) } }
        } else {
            over(job, .cancelled)
        }
    }

    /// Takes a finished or failed send off the list.
    func dismiss(_ job: SendJob) {
        jobs.removeAll { $0.id == job.id }
    }

    /// Asks iOS for time for a transfer that runs already: one from the PC, or one iOS
    /// stopped before. Only after a tap. False when iOS won't.
    @discardableResult
    func keepGoing(_ transfer: String) -> Bool {
        wanted.insert(transfer)
        guard run == nil else { return true }
        return startRun()
    }

    /// Whether "Keep receiving" (or sending) has a point: it's large, still going, and
    /// nothing keeps it going yet.
    func canKeepGoing(_ transfer: Transfer) -> Bool {
        guard !transfer.isOver, transfer.status != .paused, transfer.status != .requested else { return false }
        return Int64(clamping: transfer.total) >= Self.largeBytes && !(isContinuing && wantedIDs.contains(transfer.id))
    }
    /// `wanted`, for the screens.
    private(set) var wantedIDs: Set<String> = []

    // MARK: A send, step by step

    private func begin(
        _ job: SendJob, expects bytes: Int64?, _ gather: @escaping @MainActor (SendJob) async throws -> OutgoingSources.Batch
    ) -> SendJob {
        jobs.insert(job, at: 0)
        let id = job.id.uuidString
        ledger.set(id, .init(pc: job.pc, incoming: false, files: job.picked, total: bytes ?? 0, gathers: true, step: .gathering(0)))
        // Photos can take minutes to come from iCloud, so the time is asked for right at the tap.
        if let bytes, bytes >= Self.largeBytes || job.picked >= Self.manyFiles { keepGoing(id) }
        job.work = Task {
            do {
                let batch = try await gather(job)
                try Task.checkCancellation()
                try await hand(batch, job)
            } catch is CancellationError {
                over(job, .cancelled)
                // What was made after the cancel would be sent on the next start.
                sources.remove(job.id)
            } catch let error as AppModel.NotRunning where error.status != .failed {
                // It's kept, and goes when the core runs.
                ledger.end(id)
                unwant(id)
                job.phase = .waiting
                update()
            } catch {
                over(job, .failed(TransferWords.failure(preparing: error) { model?.message(for: $0, pc: job.pc) ?? "" }))
            }
        }
        return job
    }

    /// The size is known now. A large one asks for time, while the tap is only just past.
    private func expect(_ bytes: Int64, files: Int, for job: SendJob) {
        let id = job.id.uuidString
        guard var piece = ledger.pieces[id] else { return }
        piece.total = bytes
        piece.files = files
        ledger.set(id, piece)
        let reachable = model?.pc(job.pc).map { pc in
            if case .offline = pc.connection { false } else { true }
        } ?? false
        if reachable, bytes >= Self.largeBytes || files >= Self.manyFiles { keepGoing(id) }
        update()
    }

    private func gathering(_ job: SendJob, done: Int, of count: Int, fraction: Double) {
        // A photo's last word can come after the next one has begun.
        guard case .gathering(let before, _) = job.phase, done >= before, count > 0 else { return }
        setPaused(job.id.uuidString, false)
        job.phase = .gathering(done: done, fraction: fraction)
        let id = job.id.uuidString
        guard var piece = ledger.pieces[id] else { return }
        piece.step = .gathering((Double(done) + fraction) / Double(count))
        ledger.set(id, piece)
        update()
    }

    private func hand(_ batch: OutgoingSources.Batch, _ job: SendJob?) async throws {
        guard let model else { throw AppModel.NotRunning(status: .idle) }
        let files = OutgoingSources.files(of: batch)
        let transfer = try await model.attempt { node in
            // From where the share sheet stopped, if it began.
            if batch.begun != nil { return try await node.finishSharedFiles(id: batch.pc, transfer: DirectSend.transfer(of: batch.id), files: files) }
            return batch.fromApp ? try await node.sendFilesFromApp(id: batch.pc, files: files) : try await node.sendFiles(id: batch.pc, files: files)
        }
        try? sources.note(transfer: transfer, for: batch.id)
        let id = batch.id.uuidString
        if ledger.pieces[transfer] == nil {
            ledger.rename(id, to: transfer)
        } else {
            ledger.end(id)
        }
        if wanted.contains(id) {
            unwant(id)
            want(transfer)
        }
        if batch.items.contains(where: { if case .own = $0.place { true } else { false } }) { gathered.insert(transfer) }
        job?.phase = .handedOver(transfer)
        if job?.work?.isCancelled == true {
            // Cancel came while the core took it.
            await model.perform(pc: batch.pc) { $0.cancelTransfer(transferId: transfer) }
        }
        if let known = model.transfers.first(where: { $0.id == transfer }), known.isOver {
            // A small one can be over before its ID gets here. Now it's known whose it was.
            ledger.end(transfer)
            apply(known)
        }
        update()
    }

    private func over(_ job: SendJob, _ phase: SendJob.Phase) {
        guard !job.isOver else { return }
        job.phase = phase
        ledger.end(job.id.uuidString)
        unwant(job.id.uuidString)
        setPaused(job.id.uuidString, false)
        sources.remove(job.id)
        if case .failed(let why) = phase, !isOnScreen() {
            notify(.failed(what: TransferWords.title(names: [], files: job.picked), why: why), job.id.uuidString)
        }
        update()
    }

    private func finished(_ transfer: Transfer, wasKnown: Bool) {
        let pc = model?.pc(transfer.deviceId)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        let what = TransferWords.title(names: transfer.names, files: Int(transfer.files))
        let incoming = transfer.direction == .incoming
        gathered.remove(transfer.id)
        switch transfer.status {
        case .done(let saved):
            // A copy to look at isn't one that was received.
            if incoming, PCFileFetcher.isOnlyToLookAt(saved) { return }
            if incoming {
                received.arrived(saved, from: transfer, pc: pc)
                if transfer.openOnArrival || transfer.shareOnArrival, isOnScreen() { showArrival(transfer, saved) }
            } else {
                tell(.init(.sent, pcName: pc), about: transfer.id)
                drop(transfer.id)
            }
            if wasKnown, !isOnScreen() {
                notify(incoming ? .received(what: what, pc: pc, files: Int(transfer.files)) : .sent(what: what, pc: pc), transfer.id)
            }
        case .failed(let reason):
            // Its files stay, for "Try again", until it's cleared from the queue.
            let why = TransferWords.failure(reason, incoming: incoming, pc: pc)
            tell(.init(.failed, pcName: pc, reason: why), about: transfer.id)
            if wasKnown, !isOnScreen(), reason != "interrupted" { notify(.failed(what: what, why: why), transfer.id) }
        case .cancelled:
            tell(.init(.failed, pcName: pc, reason: String(localized: "transfer.cancelled", defaultValue: "Cancelled")), about: transfer.id)
            if !incoming { drop(transfer.id) }
        default:
            break
        }
    }

    /// A document the PC handed over to look at, or files to pass on, while the app is open.
    private func showArrival(_ transfer: Transfer, _ saved: [String]) {
        guard let router, router.sheet == nil else { return }
        received.present(saved, sharing: transfer.shareOnArrival)
        if router.homePath.last != .received || router.tab != .home { router.jump(to: .home, .received) }
    }

    /// Deletes what a transfer sent from: the PC has it, or nobody wants it.
    private func drop(_ transfer: String) {
        Task.detached { [sources] in
            // Texts and links that came along may still have to go.
            if let batch = sources.batch(ofTransfer: transfer), batch.words.isEmpty { sources.remove(batch.id) }
        }
    }

    // MARK: After a start

    /// Goes on with what an earlier run of the app left: batches the core never got.
    private func goOn() async {
        guard let model, let queue = try? await model.attempt({ try $0.sendQueue(peerId: nil) }) else { return }
        let waiting = Set(queue.filter { $0.status == .waiting || $0.status == .sending }.map(\.id))
        // They moved when the app was stopped, and nobody could say so.
        for id in moving {
            if waiting.contains(id) { setPaused(id, true) }
            setMoving(id, false)
        }
        for id in paused where !waiting.contains(id) && !model.transfers.contains(where: { $0.id == id && !$0.isOver }) {
            setPaused(id, false)
        }
        await sweep(Set(queue.map(\.id)))
    }

    private func sweep(_ active: Set<String>) async {
        // The list was read a moment ago: what was handed over since isn't in it.
        let busy = Set(jobs.filter { job in
            switch job.phase {
            case .gathering: true
            case .handedOver(let id): model?.transfers.first { $0.id == id }?.isOver != true
            case .waiting, .failed, .cancelled: false
            }
        }.map(\.id)).union(undecided.map(\.id))
        let untaken = await Task.detached { [sources] in sources.sweep(active: active, keeping: busy) }.value
        for batch in untaken where !undecided.contains(where: { $0.id == batch.id }) {
            await deliver(batch)
        }
    }

    // MARK: From the extensions

    private func listen() {
        guard listening == nil, outbox != nil else { return }
        listening = Task { [weak self] in
            for await _ in DarwinSignal.outbox.stream() { await self?.takeOutbox() }
        }
    }

    /// Takes everything out of the outbox and sends it.
    func takeOutbox() async {
        guard let outbox, let model, model.node != nil else { return }
        guard !isTakingOutbox else {
            outboxChangedMeanwhile = true
            return
        }
        isTakingOutbox = true
        defer { isTakingOutbox = false }
        repeat {
            outboxChangedMeanwhile = false
            let (entries, isBusy) = await Task.detached { () -> ([Outbox.Entry], Bool) in
                outbox.cleanUp()
                let isBusy = outbox.takeBack()
                return (outbox.waiting(), isBusy)
            }.value
            if isBusy { lookAgain() }
            for entry in entries { await take(entry, from: outbox) }
        } while outboxChangedMeanwhile
    }

    /// The share sheet is sending something itself. If iOS ends it, the rest is the app's.
    private func lookAgain() {
        guard again == nil else { return }
        again = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Outbox.claimLifetime))
            self?.again = nil
            await self?.takeOutbox()
        }
    }

    private func take(_ entry: Outbox.Entry, from outbox: Outbox) async {
        let sources = sources
        do {
            let batch = try await Self.inBackground {
                let manifest = try outbox.take(entry, to: sources.folder(entry.id))
                let folder = sources.folder(entry.id)
                let batch = OutgoingSources.Batch(manifest, through: Outbox.through(in: folder), wasBegun: Outbox.wasBegun(in: folder))
                try sources.save(batch)
                return batch
            }
            outbox.report(.init(.taken), for: entry.id)
            // "Tap to send" was the way here, or isn't needed any more.
            TransferNotices.clearShare(entry.id)
            await deliver(batch)
        } catch OutboxError.unreadable {
            // The iPhone is locked, and the app goes on in the background. It's taken once that's over.
        } catch {
            let why = TransferWords.failure(preparing: error) { model?.message(for: $0) ?? "" }
            outbox.report(.init(.failed, reason: why), for: entry.id)
            model?.lastError = Problem(why)
            // Told once, and can't be read any better later. One from a newer version can.
            if error as? OutboxError == .damaged { outbox.discard(entry.id) }
        }
    }

    /// Sends a batch that's whole, from an extension or an earlier run of the app.
    private func deliver(_ batch: OutgoingSources.Batch) async {
        guard let model else { return }
        guard let pc = model.pc(batch.pc) else {
            if !undecided.contains(where: { $0.id == batch.id }) { undecided.append(batch) }
            if let router, router.sheet == nil { router.sheet = .sendWaiting }
            return
        }
        var batch = batch
        do {
            if !batch.items.isEmpty, batch.transfer == nil {
                let job = jobs.first { $0.id == batch.id } ?? SendJob(id: batch.id, pc: pc.id, picked: batch.items.count)
                job.batch = batch
                if !jobs.contains(where: { $0.id == batch.id }) { jobs.insert(job, at: 0) }
                ledger.set(batch.id.uuidString, .init(
                    pc: pc.id, incoming: false, files: batch.items.count, total: batch.bytes, gathers: false, step: .waiting
                ))
                if pc.isConnected, batch.bytes >= Self.largeBytes || batch.items.count >= Self.manyFiles, isOnScreen() {
                    keepGoing(batch.id.uuidString)
                }
                try await hand(batch, job)
                batch = sources.batch(batch.id) ?? batch
            }
            // Texts and links one by one: each is off the list once the core has it.
            while let words = batch.words.first {
                let name = batch.begun?.first
                do {
                    try await model.attempt { try await Self.send(words, named: name, to: pc.id, $0) }
                } catch NectarlinkError.Offline where name != nil {
                    // Only the PC knows whether it has this one already. It's asked when it's back.
                    outbox?.report(.init(.waiting, pcName: pc.name), for: batch.id)
                    return
                }
                batch.wordWent()
                try sources.save(batch)
            }
            let onlyWords = batch.items.isEmpty
            // The files can have gone while the words were on their way.
            let isOver = model.transfers.contains { transfer in
                transfer.id == batch.transfer && (transfer.status == .cancelled || transfer.isDone)
            }
            if onlyWords || isOver { sources.remove(batch.id) }
            if !pc.isConnected {
                outbox?.report(.init(.waiting, pcName: pc.name), for: batch.id)
            } else if onlyWords {
                outbox?.report(.init(.sent, pcName: pc.name), for: batch.id)
            }
        } catch is AppModel.NotRunning {
            // Next time.
            ledger.end(batch.id.uuidString)
            unwant(batch.id.uuidString)
            update()
        } catch {
            let why = model.message(for: error, pc: pc.id)
            outbox?.report(.init(.failed, pcName: pc.name, reason: why), for: batch.id)
            model.lastError = Problem(why)
            if let job = jobs.first(where: { $0.id == batch.id }), job.transfer == nil {
                over(job, .failed(why))
            } else if !batch.items.isEmpty, let transfer = batch.transfer,
                      model.transfers.first(where: { $0.id == transfer })?.isOver != true {
                // Its files are still on their way from here. Only the words are given up, and the
                // rest goes with the transfer.
                batch.words = []
                try? sources.save(batch)
            } else {
                sources.remove(batch.id)
            }
        }
    }

    /// `name` for one the share sheet began to send: the PC takes it once under that name.
    private nonisolated static func send(_ words: OutgoingSources.Words, named name: String?, to pc: String, _ node: NectarlinkNode) async throws {
        if let name {
            do {
                switch words {
                case .text(let text): try await node.finishSharedText(id: pc, note: name, text: text)
                case .link(let link): try await node.finishSharedLink(id: pc, note: name, url: link, title: nil)
                }
                return
            } catch NectarlinkError.Unsupported {
                // It never took anything from the share sheet, so nothing can come twice.
            }
        }
        switch words {
        case .text(let text): try await node.sendClipboard(id: pc, text: text)
        case .link(let link): try await node.openLink(id: pc, url: link)
        }
    }

    /// A PC is back: what waited for its word goes on.
    func connected(_ pc: String) {
        Task {
            let waits = await Task.detached { [sources] in sources.all().contains { $0.pc == pc && $0.begun?.isEmpty == false } }.value
            if waits { await goOn() }
        }
    }

    /// The user said which PC gets what was waiting for an answer.
    func decide(_ pc: String) async {
        let batches = undecided
        undecided = []
        for var batch in batches {
            batch.pc = pc
            do {
                try sources.save(batch)
                await deliver(batch)
            } catch {
                model?.report(error)
            }
        }
    }

    /// The user doesn't want it sent after all.
    func discardUndecided() {
        for batch in undecided { sources.remove(batch.id) }
        undecided = []
    }

    private func tell(_ state: OutboxState, about transfer: String) {
        guard let outbox, let job = jobs.first(where: { $0.transfer == transfer }), job.batch?.fromApp == true else { return }
        outbox.report(state, for: job.id)
    }

    // MARK: Going on in the background

    @discardableResult
    private func startRun() -> Bool {
        guard run == nil, isOnScreen(), !ledger.isEmpty else { return false }
        let run = makeRun()
        let (title, subtitle) = headline()
        guard run.start(title: title, subtitle: subtitle, ended: { [weak self] in self?.runEnded($0) }) else { return false }
        self.run = run
        isContinuing = true
        isRefused = false
        ledger.touch()
        tick()
        update()
        return true
    }

    private func update() {
        if wantedIDs != wanted { wantedIDs = wanted }
        guard let run else {
            if ledger.isEmpty { ledger.reset() }
            return
        }
        let isMoving = ledger.pieces.values.contains { if case .moving = $0.step { true } else { false } }
        guard !ledger.isEmpty, isMoving || !wanted.isEmpty else {
            // Everything it was asked for is done, and nothing else is on its way.
            stopRun(success: true)
            return
        }
        let (title, subtitle) = headline()
        run.show(title: title, subtitle: subtitle, completed: ledger.completed, of: WorkLedger.units)
    }

    private func tick() {
        ticking?.cancel()
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard let self, !Task.isCancelled else { return }
                self.check()
            }
        }
    }

    /// Nothing moved for a while: the PC is gone, or the network. iOS gets its time back
    /// before it takes it, and the core closes its connections in order.
    func check(now: Date = .now) {
        guard run != nil, ledger.isStalled(now: now) else { return }
        if !isOnScreen() { sayPaused() }
        stopRun(success: false)
    }

    private func stopRun(success: Bool) {
        run?.finish(success: success)
        run = nil
        ticking?.cancel()
        ticking = nil
        isContinuing = false
        if ledger.isEmpty { ledger.reset() }
        workEnded()
    }

    /// iOS took the time back, or the user stopped it in iOS's own view. The transfer isn't
    /// cancelled: it goes on when the app is opened, where it can be.
    private func runEnded(_ end: ContinuedRunEnd) {
        guard run != nil else { return }
        isRefused = end == .refused
        if end == .stopped { sayPaused() }
        wanted = []
        wantedIDs = []
        run = nil
        ticking?.cancel()
        ticking = nil
        isContinuing = false
        workEnded()
    }

    private func sayPaused() {
        // One that waits for a PC that isn't there wasn't stopped by the iPhone.
        let stopped = ledger.pieces.filter { id, piece in
            if case .gathering = piece.step { true } else { moving.contains(id) }
        }
        for id in stopped.keys { setPaused(id, true) }
        guard !stopped.isEmpty, !isOnScreen() else { return }
        notify(.paused(what: headline().title), "paused")
    }

    private func headline() -> (title: String, subtitle: String) {
        let pieces = Array(ledger.pieces.values)
        let pcs = Set(pieces.map(\.pc))
        let name = pcs.count == 1 ? pcs.first.flatMap { model?.pc($0)?.name } : nil
        let directions = Set(pieces.map(\.incoming))
        let title: String = if let name, directions.count == 1 {
            TransferWords.heading(incoming: directions.contains(true), pc: name)
        } else {
            String(localized: "transfer.moving", defaultValue: "Sending and receiving files")
        }
        let files = pieces.reduce(0) { $0 + $1.files }
        let percent = (Double(ledger.completed) / Double(WorkLedger.units)).formatted(.percent.precision(.fractionLength(0)))
        let count = String(localized: "transfer.count", defaultValue: "\(files) files", comment: "A number of files, 1 or more")
        return (title, "\(count) · \(percent)")
    }

    #if DEBUG
    /// A send in a state of its own, for previews and UI tests.
    func preview(_ job: SendJob, undecided batch: OutgoingSources.Batch? = nil, paused id: String? = nil) {
        jobs.insert(job, at: 0)
        if let batch { undecided.append(batch) }
        if let id { paused.insert(id) }
    }
    #endif

    // MARK: Small things

    private func want(_ id: String) {
        wanted.insert(id)
    }

    private func unwant(_ id: String) {
        wanted.remove(id)
    }

    private func setPaused(_ id: String, _ on: Bool) {
        guard paused.contains(id) != on else { return }
        if on { paused.insert(id) } else { paused.remove(id) }
        defaults.set(paused.sorted(), forKey: Self.pausedKey)
    }

    private func setMoving(_ id: String, _ on: Bool) {
        guard moving.contains(id) != on else { return }
        if on { moving.insert(id) } else { moving.remove(id) }
        defaults.set(moving.sorted(), forKey: Self.movingKey)
    }

    private nonisolated static func inBackground<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await Task.detached(operation: work).value
    }

    enum FetchFailure: Error { case notFetched }

    /// Has iCloud fetch a file, by opening it once.
    private nonisolated static func fetch(_ address: String, from sources: OutgoingSources) async throws {
        let waiting = Mutex<(stop: FetchCancel?, cancelled: Bool)>((nil, false))
        let isThere = await withTaskCancellationHandler {
            await Task.detached {
                let descriptor = sources.open(address) { stop in
                    let cancelled = waiting.withLock { state in
                        state.stop = stop
                        return state.cancelled
                    }
                    if cancelled { stop() }
                }
                if let descriptor { close(descriptor) }
                return descriptor != nil
            }.value
        } onCancel: {
            let stop = waiting.withLock { state in
                state.cancelled = true
                return state.stop
            }
            stop?()
        }
        try Task.checkCancellation()
        guard isThere else { throw FetchFailure.notFetched }
    }
}

extension Transfer {
    var isDone: Bool {
        if case .done = status { true } else { false }
    }
}

/// What Apple's photo picker gave. Its providers stay on the main actor.
@MainActor
private final class PickedPhotos {
    let providers: [NSItemProvider]

    init(_ providers: [NSItemProvider]) {
        self.providers = providers
    }
}

/// Numbers for files, handed out where the photo picker's callbacks run.
private final class Counter: Sendable {
    private let value = Mutex(0)

    func next() -> Int {
        value.withLock { number in
            defer { number += 1 }
            return number
        }
    }
}
