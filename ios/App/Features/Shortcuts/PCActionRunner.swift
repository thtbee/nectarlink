// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import UIKit
import UniformTypeIdentifiers

/// Does what Shortcuts, Siri and the Controls ask for. The app may have been started just
/// for this, without a screen: the core comes up, the PC is waited for, and it answers
/// within the 30 seconds iOS gives.
@MainActor
final class PCActionRunner {
    /// Longer than a PC on the same network needs, shorter than iOS waits.
    static let limit = Duration.seconds(20)

    private let model: AppModel
    private let center: TransferCenter

    init(model: AppModel, center: TransferCenter = .shared) {
        self.model = model
        self.center = center
    }

    /// Makes this the one that does the actions. Called as the app starts, before iOS runs
    /// an intent in it.
    func activate() {
        PCActionDesk.run = { [self] action, pc, progress in try await run(action, on: pc, progress: progress) }
    }

    func run(_ action: PCAction, on pc: String, progress: (@MainActor (Double) -> Void)? = nil) async throws -> PCActionResult {
        // Started only for this, the core may sleep again right away.
        defer { model.outsideEnded() }
        let name = model.pc(pc)?.name ?? Snapshot.read()?.pcs.first { $0.id == pc }?.name
            ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        do {
            if let progress, case .files(let urls, let names) = action {
                return try await send(Array(zip(urls, names)), to: pc, progress: progress)
            }
            return try await Self.within(Self.limit) { [self] in try await perform(action, on: pc) }
        } catch let error as PCActionError {
            throw error
        } catch is TimedOut {
            throw PCActionError.noAnswer(name)
        } catch let error as NectarlinkError {
            switch error {
            case .Offline, .Timeout, .Network: throw PCActionError.noAnswer(name)
            default: throw PCActionError(Problem.describe(error, pc: name))
            }
        } catch {
            throw PCActionError(Problem.describe(error, pc: name))
        }
    }

    private func perform(_ action: PCAction, on pc: String) async throws -> PCActionResult {
        switch action {
        case .wake:
            // It's asleep, so there's no connection to wait for.
            _ = try await model.readyNode(pc: pc, within: .zero)
            try await model.attempt { try await $0.wake(id: pc, network: nil) }
            return .done
        case .lock:
            try await connected(pc) { try await $0.pcPower(id: pc, sleep: false) }
            return .done
        case .ring:
            _ = try await model.readyNode(pc: pc)
            let on = model.pc(pc)?.isRinging != true
            try await connected(pc) { try await $0.ring(id: pc, on: on) }
            return .done
        case .tile(let tile):
            try await connected(pc) { try await $0.deckPress(id: pc, tile: tile) }
            return .done
        case .text(let text):
            guard !text.isEmpty else { throw PCActionError(String(localized: "intent.no_text", defaultValue: "There's no text to send.")) }
            return try await queued(pc) { try await $0.sendClipboard(id: pc, text: text) }
        case .link(let url):
            return try await queued(pc) { try await $0.openLink(id: pc, url: url.absoluteString) }
        case .clipboard:
            return try await sendClipboard(to: pc)
        case .files(let urls, let names):
            return try await send(Array(zip(urls, names)), to: pc, progress: nil)
        }
    }

    /// For something that's pointless later: it needs the PC now.
    private func connected(_ pc: String, _ work: @escaping @Sendable (NectarlinkNode) async throws -> Void) async throws {
        _ = try await model.readyNode(pc: pc)
        guard model.pc(pc)?.isConnected == true else { throw NectarlinkError.Offline }
        try await model.attempt(work)
    }

    /// For something the core keeps until the PC is back.
    private func queued(_ pc: String, _ work: @escaping @Sendable (NectarlinkNode) async throws -> Void) async throws -> PCActionResult {
        _ = try await model.readyNode(pc: pc)
        let isConnected = model.pc(pc)?.isConnected == true
        try await model.attempt(work)
        return isConnected ? .done : .waiting
    }

    // MARK: Clipboard

    enum Copied: Equatable, Sendable {
        case text(String)
        /// As it's on the clipboard, in any format.
        case image(Data)
    }

    private func sendClipboard(to pc: String) async throws -> PCActionResult {
        // iOS lets the app read it once it's really on screen, and asks the user first.
        for _ in 0..<60 where UIApplication.shared.applicationState != .active {
            try await Task.sleep(for: .milliseconds(50))
        }
        guard let copied = Self.read(.general) else {
            throw PCActionError(String(localized: "intent.clipboard_empty", defaultValue: "There's nothing on the clipboard, or NectarLink may not read it."))
        }
        switch copied {
        case .text(let text): return try await queued(pc) { try await $0.sendClipboard(id: pc, text: text) }
        case .image(let data):
            guard let picture = await CopiedPicture.make(from: data) else {
                throw PCActionError(String(localized: "clip.nothing", defaultValue: "There's no text or picture to send on the clipboard."))
            }
            return try await queued(pc) { try await $0.sendClipboardImage(id: pc, mime: picture.mime, bytes: picture.data) }
        }
    }

    /// What's copied, in the best form a PC takes: text before a picture, as pages often
    /// bring both.
    static func read(_ board: UIPasteboard) -> Copied? {
        if board.hasStrings || board.hasURLs, let text = board.string ?? board.url?.absoluteString, !text.isEmpty { return .text(text) }
        // Not `hasImages`: to iOS, a HEIC on its own is no picture.
        let pictures = board.types.filter { UTType($0)?.conforms(to: .image) == true }
        for type in [UTType.png.identifier, UTType.jpeg.identifier].filter(pictures.contains) + pictures {
            if let data = board.data(forPasteboardType: type), !data.isEmpty { return .image(data) }
        }
        return nil
    }

    // MARK: Files

    private func send(_ files: [(URL, String)], to pc: String, progress: (@MainActor (Double) -> Void)?) async throws -> PCActionResult {
        // As long as iOS gives it, the core stays awake for it.
        center.hold()
        defer { center.release() }
        _ = try await model.readyNode(pc: pc)
        let isConnected = model.pc(pc)?.isConnected == true
        let job = center.send(own: files.map { (url: $0.0, name: $0.1) }, fromApp: true, to: pc)
        // Without more time, small ones are done while iOS still waits and the rest goes on when
        // the app is opened. With it, this lasts while something moves.
        let clock = ContinuousClock()
        let start = clock.now
        var lastMove = start, lastDone: UInt64 = 0
        while progress == nil ? clock.now < start + .seconds(12) : clock.now < lastMove + .seconds(WorkLedger.patience) {
            if case .failed(let why) = job.phase { throw PCActionError(why) }
            if case .cancelled = job.phase { throw CancellationError() }
            if let id = job.transfer {
                guard isConnected else { return .waiting }
                let transfer = model.transfers.first { $0.id == id }
                if let transfer, !transfer.isOver, transfer.done + (transfer.reading ?? 0) != lastDone {
                    lastDone = transfer.done + (transfer.reading ?? 0)
                    lastMove = clock.now
                    if let progress { progress(WorkLedger.Piece(transfer, gathered: false).part) }
                }
                switch transfer?.status {
                case .done:
                    progress?(1)
                    return .done
                case .failed(let reason):
                    throw PCActionError(TransferWords.failure(reason, incoming: false, pc: model.pc(pc)?.name ?? ""))
                case .cancelled: throw CancellationError()
                default: break
                }
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        return isConnected ? .unfinished : .waiting
    }

    // MARK: Time

    struct TimedOut: Error {}

    static func within<T: Sendable>(_ limit: Duration, _ work: @escaping @MainActor @Sendable () async throws -> T) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask { try await work() }
            group.addTask {
                try await Task.sleep(for: limit)
                throw TimedOut()
            }
            defer { group.cancelAll() }
            guard let first = try await group.next() else { throw TimedOut() }
            return first
        }
    }
}
