// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkCore
import Observation
import os

/// What every screen reads: the PCs, the one in use, and the core.
///
/// `NodeLifecycle` gives it a running core and takes it away again. The core's events come
/// in through `EventBridge` and are folded in here, on the main actor. Calls that read the
/// database or wait for a PC never run on the main thread: use `perform` or `attempt`.
@MainActor
@Observable
final class AppModel {
    /// Where the core is in its life.
    enum Status: Equatable, Sendable {
        /// Not started, because no PC is paired and the network question wasn't explained yet.
        case idle
        case starting
        /// The iPhone restarted and wasn't unlocked since: the keychain can't be read yet.
        case waitingForUnlock
        case running
        /// The app was restored to another iPhone: its key stayed behind. Pairing starts over.
        case needsPairingAgain
        case failed
    }

    /// What the iPhone's network lets NectarLink do.
    enum LocalNetwork: Equatable, Sendable {
        case ok
        /// No Wi-Fi, cable or hotspot a PC could be on.
        case noWifi
        /// "Local Network" is off for NectarLink in Settings.
        case refused
    }

    /// Thrown instead of a core error when there's no core to ask.
    struct NotRunning: Error, Equatable {
        let status: Status

        var text: String {
            switch status {
            case .waitingForUnlock:
                String(localized: "problem.locked", defaultValue: "Unlock your iPhone first.")
            case .needsPairingAgain:
                String(localized: "problem.pair_again", defaultValue: "This iPhone needs to pair again.")
            case .idle:
                String(localized: "problem.no_pc", defaultValue: "Pair your PC first.")
            case .starting, .running, .failed:
                String(localized: "problem.core_failed", defaultValue: "NectarLink couldn't start. Restart it, or report the problem.")
            }
        }
    }

    // MARK: State

    private(set) var status: Status = .idle
    /// The core, while it runs. Its calls that aren't `async` may read the database: not from a view.
    private(set) var node: NectarlinkNode?
    /// Paired PCs, in the order they were paired.
    private(set) var pcs: [PC] = []
    private(set) var selectedID: String?
    var localNetwork: LocalNetwork = .ok
    /// File transfers, newest first: running ones and the latest finished.
    private(set) var transfers: [Transfer] = []
    /// The last thing that didn't work, until it's shown and put away.
    var lastError: Problem?

    /// These go up when what they're named after changed. A screen reads its list again on
    /// each: `.task(id: model.timelineRevision) { … }`.
    private(set) var queueRevision = 0
    private(set) var timelineRevision = 0
    private(set) var clipboardRevision = 0
    private(set) var chatRevision = 0
    private(set) var deckImageRevision = 0

    /// Every event the core sends, for features that need more than what's kept here.
    @ObservationIgnored private(set) lazy var bridge = EventBridge { [weak self] events in
        self?.apply(events)
    }

    @ObservationIgnored private let defaults: UserDefaults
    /// Starts or wakes the core for `readyNode`. Set by `NodeLifecycle`.
    @ObservationIgnored var bringUp: (@MainActor () async throws -> Void)?
    @ObservationIgnored private var observers: [@MainActor (Event) -> Void] = []
    @ObservationIgnored private var waiting: [UUID: CheckedContinuation<Void, Never>] = [:]
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "model")

    private static let selectedKey = "selectedPC"
    private static let transfersKept = 60

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        selectedID = defaults.string(forKey: Self.selectedKey)
    }

    // MARK: PCs

    /// The PC the screens are about: the one picked last, or the first.
    var pc: PC? {
        pcs.first { $0.id == selectedID } ?? pcs.first
    }

    func pc(_ id: String) -> PC? {
        pcs.first { $0.id == id }
    }

    func select(_ id: String) {
        guard pcs.contains(where: { $0.id == id }) else { return }
        selectedID = id
        defaults.set(id, forKey: Self.selectedKey)
    }

    // MARK: Asking the core

    /// Runs `work` with the core, off the main thread. When it fails, `lastError` says so in
    /// words and the result is nil. `pc` is the ID of the PC it's about, for those words.
    @discardableResult
    func perform<T: Sendable>(
        pc: String? = nil,
        _ work: @escaping @Sendable (NectarlinkNode) async throws -> T
    ) async -> T? {
        do {
            return try await attempt(work)
        } catch is CancellationError {
            return nil
        } catch {
            report(error, pc: pc)
            return nil
        }
    }

    /// Like `perform`, for a caller that shows the error itself.
    func attempt<T: Sendable>(_ work: @escaping @Sendable (NectarlinkNode) async throws -> T) async throws -> T {
        let node = try await runningNode()
        // Detached: many of the core's calls block for a moment, and none may do so here.
        let task = Task.detached { try await work(node) }
        return try await withTaskCancellationHandler {
            try await task.value
        } onCancel: {
            task.cancel()
        }
    }

    func report(_ error: any Error, pc id: String? = nil) {
        Self.log.notice("a call failed: \(String(describing: type(of: error)), privacy: .public)")
        lastError = Problem(error, pc: id.flatMap { pc($0)?.name })
    }

    func message(for error: any Error, pc id: String? = nil) -> String {
        Problem.describe(error, pc: id.flatMap { pc($0)?.name })
    }

    /// The core once it runs. Waits while it starts, and throws `NotRunning` when it won't.
    func runningNode() async throws -> NectarlinkNode {
        if status == .starting { await settled() }
        guard let node else { throw NotRunning(status: status) }
        return node
    }

    /// The core with `pc` (or the selected one) connected, for an action from outside the
    /// app: a Control, a Shortcut, Siri. Starts or wakes the core when it has to. Returns
    /// once connected or when waiting longer is no use, and the call itself then says why.
    func readyNode(pc id: String? = nil, within limit: Duration = .seconds(8)) async throws -> NectarlinkNode {
        try await bringUp?()
        let node = try await runningNode()
        guard let wanted = id ?? pc?.id else { throw NotRunning(status: .idle) }
        let clock = ContinuousClock()
        let end = clock.now + limit
        while clock.now < end, let pc = pc(wanted), !pc.isConnected, pc.reconnect, !pc.removedByPeer {
            try await Task.sleep(for: .milliseconds(50))
        }
        return node
    }

    /// Wakes a PC that's asleep or off (Wake-on-LAN).
    func wake(_ id: String) async {
        await perform(pc: id) { try await $0.wake(id: id, network: nil) }
    }

    /// Returns once `status` is anything but `.starting`.
    private func settled() async {
        let id = UUID()
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                if status == .starting, !Task.isCancelled {
                    waiting[id] = continuation
                } else {
                    continuation.resume()
                }
            }
        } onCancel: {
            Task { @MainActor in self.waiting.removeValue(forKey: id)?.resume() }
        }
    }

    // MARK: The core's life (called by NodeLifecycle)

    func setStatus(_ new: Status) {
        status = new
        guard new != .starting else { return }
        let waiting = waiting
        self.waiting = [:]
        for continuation in waiting.values { continuation.resume() }
    }

    /// Takes a core that just started. Its events wait meanwhile, so none is lost and none
    /// is overwritten by what's read here.
    func attach(_ node: NectarlinkNode) async throws {
        let start = try await Task.detached { try CoreSnapshot(reading: node) }.value
        self.node = node
        show(start)
        setStatus(.running)
        bridge.release()
    }

    /// The core is going away. What's known of the PCs stays on screen, as offline.
    func detach(_ status: Status) {
        node = nil
        for index in pcs.indices {
            if case .offline = pcs[index].connection { continue }
            pcs[index].connection = .offline(lastSeen: .now)
            pcs[index].players = []
            pcs[index].isRinging = false
        }
        setStatus(status)
    }

    func show(_ start: CoreSnapshot) {
        pcs = start.pcs
        queueRevision += 1
        timelineRevision += 1
        clipboardRevision += 1
        chatRevision += 1
        deckImageRevision += 1
    }

    #if DEBUG
    func setPreviewNode(_ node: NectarlinkNode) {
        self.node = node
    }
    #endif

    /// Calls `observer` with each event after it was folded in. For the parts of the app
    /// that live as long as the app does; a screen uses `bridge.events()`.
    func observe(_ observer: @escaping @MainActor (Event) -> Void) {
        observers.append(observer)
    }

    // MARK: Events

    func apply(_ events: [Event]) {
        var pcs = pcs
        var stale: Set<String> = []
        for event in events {
            pcs.apply(event)
            switch event {
            case .transfer(let transfer): note(transfer)
            case .queueChanged, .queueDroppedOnUnpair: queueRevision += 1
            case .timelineChanged: timelineRevision += 1
            case .clipboardHistoryChanged: clipboardRevision += 1
            case .chatReceived: chatRevision += 1
            case .deckLayout: deckImageRevision += 1
            case .capabilities(let id, _): stale.insert(id)
            case .deviceAdded(let device): stale.insert(device.id)
            case .deviceRemoved(let id): forgot(id)
            default: break
            }
        }
        // One change for the whole batch, so the screens redraw once.
        if pcs != self.pcs { self.pcs = pcs }
        for id in stale { readCapabilities(of: id) }
        for event in events {
            for observer in observers { observer(event) }
        }
    }

    private func note(_ transfer: Transfer) {
        if let index = transfers.firstIndex(where: { $0.id == transfer.id }) {
            transfers[index] = transfer
        } else {
            transfers.insert(transfer, at: 0)
        }
        while transfers.count > Self.transfersKept, let last = transfers.lastIndex(where: \.isOver) {
            transfers.remove(at: last)
        }
    }

    /// Takes finished transfers off the list.
    func clearFinishedTransfers() {
        transfers.removeAll(where: \.isOver)
    }

    /// What a PC announces is known once it has connected, and changes when its app is updated.
    private func readCapabilities(of id: String) {
        guard let node else { return }
        Task {
            let offered = await Task.detached { CoreSnapshot.capabilities(of: id, from: node) }.value
            guard let index = pcs.firstIndex(where: { $0.id == id }), pcs[index].capabilities != offered else { return }
            pcs[index].capabilities = offered
        }
    }

    /// The PC in use is gone. If it was only installed again and has a new ID, it stays in use.
    private func forgot(_ id: String) {
        transfers.removeAll { $0.deviceId == id }
        guard selectedID == id, let node else { return }
        Task {
            let replaced = await Task.detached { (try? node.replacedDevices()) ?? [] }.value
            if let new = replaced.first(where: { $0.oldId == id }) { select(new.newId) }
        }
    }
}

extension Transfer {
    /// Nothing more will happen to it.
    var isOver: Bool {
        switch status {
        case .done, .failed, .cancelled: true
        case .requested, .waiting, .running, .paused: false
        }
    }
}

/// What the app shows first, read from a core that just started.
struct CoreSnapshot: Sendable {
    var pcs: [PC] = []

    init(pcs: [PC] = []) {
        self.pcs = pcs
    }

    /// Blocks: it reads the database.
    init(reading node: NectarlinkNode) throws {
        pcs = try node.pairedDevices().map { device in
            var pc = PC(device)
            pc.features = (try? node.capabilities(id: device.id)) ?? []
            pc.deck = try? node.deckLayout(id: device.id)
            pc.deckState = try? node.deckState(id: device.id)
            pc.capabilities = Self.capabilities(of: device.id, from: node)
            return pc
        }
        .sorted { $0.pairedAt < $1.pairedAt }
    }

    static func capabilities(of id: String, from node: NectarlinkNode) -> Set<String> {
        Set(asked.filter { (try? node.peerOffers(id: id, capability: $0)) == true })
    }

    /// The capabilities a screen asks about.
    static let asked: [String] = [
        "chat.messages",
        "clip.image",
        "clip.no_history",
        "clip.write",
        "core.ping",
        "deck.actions",
        "device.battery",
        "device.ring",
        "diag.link",
        "diag.report",
        "files.transfer",
        "input.gestures",
        "input.inject",
        "link.open",
        "media.control",
        "media.remote",
        "mirror.displays",
        "pc.audio",
        "pc.power",
        "pc.power.hibernate",
        "pc.power.restart",
        "pc.power.screen-off",
        "pc.power.shutdown",
        "pc.radios",
        "pc.wake",
        "photos.show",
        "presence.knows-sleep",
        "storage.read",
        "task.notify",
    ]
}
