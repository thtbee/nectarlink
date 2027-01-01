// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkDesign
import NectarlinkShared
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
    /// The PC that makes this iPhone ring, by its ID.
    private(set) var ringingID: String?
    /// PCs that Bonjour sees on this network right now.
    private(set) var nearbyIDs: Set<String> = []
    /// Links, ended tasks and questions from PCs that the user hasn't looked at yet.
    let arrivals = Arrivals()
    let notifier = Notifier()
    /// Asks before a PC is unlocked.
    let unlockDesk = UnlockDesk()
    /// What of this iPhone its PCs may look at.
    let access: PCAccess
    /// How the PCs' backups of this iPhone's photos are going.
    let backup: BackupCenter
    /// The keys the share sheet sends with by itself. Set by `AppServices`.
    var shareKeys: ShareKeyKeeper?
    /// File transfers, newest first: running ones and the latest finished.
    private(set) var transfers: [Transfer] = []
    @ObservationIgnored private var outputsAsked: Task<Void, Never>?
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

    @ObservationIgnored let defaults: UserDefaults
    /// Called when a PC, its state or the choice of one changed.
    @ObservationIgnored var pcsChanged: (@MainActor () -> Void)?
    /// Called when the user chose another look.
    @ObservationIgnored var appearanceChanged: (@MainActor () -> Void)?
    /// Starts or wakes the core for `readyNode`. Set by `NodeLifecycle`.
    @ObservationIgnored var bringUp: (@MainActor () async throws -> Void)?
    /// Lets the core sleep again after `readyNode`. Set by `NodeLifecycle`.
    @ObservationIgnored var letGo: (@MainActor () -> Void)?
    @ObservationIgnored private var observers: [@MainActor (Event) -> Void] = []
    @ObservationIgnored private var waiting: [UUID: CheckedContinuation<Void, Never>] = [:]
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "model")

    private static let selectedKey = "selectedPC"
    private static let nameKey = "deviceName"
    private static let mobileDataKey = "usesMobileData"
    private static let welcomeKey = "welcomeSeen"
    private static let transfersKept = 60

    /// - Parameter shared: Where the extensions can read the look: the App Group.
    init(defaults: UserDefaults = .standard, shared: UserDefaults? = UserDefaults(suiteName: AppGroup.identifier)) {
        let shared = shared ?? defaults
        self.defaults = defaults
        self.shared = shared
        access = PCAccess(defaults: defaults)
        backup = BackupCenter(defaults: defaults)
        selectedID = defaults.string(forKey: Self.selectedKey)
        deviceName = defaults.string(forKey: Self.nameKey) ?? ThisDevice.defaultName
        usesMobileData = defaults.bool(forKey: Self.mobileDataKey)
        welcomeSeen = defaults.bool(forKey: Self.welcomeKey)
        appearance = shared.data(forKey: AppGroup.appearanceKey)
            .flatMap { try? JSONDecoder().decode(NLAppearance.self, from: $0) } ?? NLAppearance()
    }

    // MARK: Settings

    @ObservationIgnored private let shared: UserDefaults

    /// What PCs call this iPhone.
    private(set) var deviceName: String
    /// Whether PCs are reached over mobile data too, through a relay when it has to be.
    private(set) var usesMobileData: Bool
    /// The welcome pages were gone through or skipped.
    var welcomeSeen: Bool {
        didSet { defaults.set(welcomeSeen, forKey: Self.welcomeKey) }
    }
    /// The look the user chose. Extensions read it from the App Group.
    var appearance: NLAppearance {
        didSet {
            guard appearance != oldValue else { return }
            shared.set(try? JSONEncoder().encode(appearance), forKey: AppGroup.appearanceKey)
            appearanceChanged?()
        }
    }

    /// Gives this iPhone another name on its PCs. An empty one goes back to "iPhone 16 Pro".
    func rename(_ name: String) async {
        let name = String(name.trimmingCharacters(in: .whitespacesAndNewlines).prefix(64))
        if name.isEmpty { defaults.removeObject(forKey: Self.nameKey) } else { defaults.set(name, forKey: Self.nameKey) }
        deviceName = name.isEmpty ? ThisDevice.defaultName : name
        guard node != nil else { return }
        let info = ThisDevice.info(name: deviceName, installID: nil)
        await perform { await $0.updateDeviceInfo(info: info) }
    }

    func setUsesMobileData(_ on: Bool) async {
        usesMobileData = on
        defaults.set(on, forKey: Self.mobileDataKey)
        guard node != nil else { return }
        await perform { $0.setAwayMode(enabled: on) }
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
        pcsChanged?()
    }

    /// The PC that makes this iPhone ring.
    var ringing: PC? { ringingID.flatMap(pc) }

    /// Whether the PC answers on this network, connected or not.
    func isNearby(_ id: String) -> Bool { nearbyIDs.contains(id) }

    /// Unlocks a PC with Face ID: asks it, and it asks back for the key.
    func unlock(_ id: String) async {
        unlockDesk.expect(id)
        let taken: Void? = await perform(pc: id) { try await $0.unlockFromPhone(id: id) }
        if taken == nil { unlockDesk.expectNothing(id) }
    }

    /// Stops ringing, here and on the PC that asked for it.
    func stopRinging() async {
        ringingID = nil
        await perform { try await $0.stopRinging() }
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

    /// Asks a PC for its audio outputs with their volumes, now and after every change, or to stop.
    /// One after the other: a list that's closed and opened again stays followed.
    func followOutputs(of pc: String, _ on: Bool) {
        let before = outputsAsked
        outputsAsked = Task {
            await before?.value
            // An older PC, or one that doesn't let this iPhone, has its list without volumes.
            try? await attempt { try await $0.watchPcOutputs(id: pc, on: on) }
            if !on, let index = pcs.firstIndex(where: { $0.id == pc }) { pcs[index].outputs = nil }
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

    /// The action from outside is done: the core may sleep now, not only when its time is up.
    func outsideEnded() {
        letGo?()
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
            pcs[index].outputs = nil
        }
        ringingID = nil
        nearbyIDs = []
        pcsChanged?()
        setStatus(status)
    }

    func show(_ start: CoreSnapshot) {
        pcs = start.pcs
        pcsChanged?()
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
            case .chatReceived, .chatChanged: chatRevision += 1
            case .deckLayout: deckImageRevision += 1
            case .capabilities(let id, _): stale.insert(id)
            case .deviceAdded(let device): stale.insert(device.id)
            case .deviceRemoved(let id): forgot(id)
            case .ring(let id, let on): ringingID = on ? id : (ringingID == id ? nil : ringingID)
            default: break
            }
        }
        // One change for the whole batch, so the screens redraw once.
        if pcs != self.pcs {
            self.pcs = pcs
            pcsChanged?()
        }
        for id in stale { readCapabilities(of: id) }
        for event in events {
            for observer in observers { observer(event) }
        }
    }

    func setNearby(_ ids: Set<String>) {
        if ids != nearbyIDs { nearbyIDs = ids }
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
        arrivals.forget(pc: id)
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

    /// Every ID there is: a screen can ask for any of them.
    static let asked = CapabilityID.all
}
