// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import os

/// Starts the core, puts it to sleep when the app leaves the screen and wakes it when the
/// user is back. The only one to call `suspend` and `resume`.
///
/// Whatever happens only changes what's wanted; `settle` then brings the core there one
/// step at a time. So leaving and coming back quickly, or both at once, can't start two
/// cores or leave one asleep on screen.
@MainActor
final class NodeLifecycle {
    /// The parts that differ in tests.
    struct Engine: Sendable {
        /// Starts a core whose events go to the bridge. Blocks: not called on the main thread.
        var start: @Sendable (EventBridge) async throws -> NectarlinkNode
        /// The same for a core that starts asleep: iOS started the app without showing it.
        var startAsleep: (@Sendable (EventBridge) async throws -> NectarlinkNode)?
        /// Puts the core's old keys out of the way. Blocks.
        var setKeyAside: @Sendable () throws -> Void
        /// Between two tries to start.
        var pause: Duration = .milliseconds(500)
    }

    private enum Phase { case stopped, running, suspending, suspended, visiting }

    /// An action from outside the app (a Control, a Shortcut) gets this long.
    static let outsideLimit = Duration.seconds(25)
    /// The longest a small send may hold up going to sleep.
    static let longestGoodbye = Duration.seconds(20)
    /// iOS gives about ten seconds to an app that Bluetooth woke.
    static let longestVisit = Duration.seconds(8)
    static let hadPCsKey = "hadPCs"
    static let connectedOnceKey = "connectedOnce"

    private let model: AppModel
    private let vault: KeyVault
    private let engine: Engine
    private let defaults: UserDefaults
    private let time = BackgroundTime()
    private static let log = Logger(subsystem: "app.nectarlink", category: "lifecycle")

    /// Called when the core just started or woke up, and before it goes to sleep.
    var onAwake: (@MainActor (NectarlinkNode) -> Void)?
    var onAsleep: (@MainActor () -> Void)?
    /// A visit begins or ends: only looking around tells where a PC is that has moved.
    var onVisit: (@MainActor (Bool) -> Void)?
    /// A transfer the user started goes on in the background: the core stays awake for it.
    var holdsNodeAwake: @MainActor () -> Bool = { false }

    private var phase = Phase.stopped
    private var onScreen = false
    private var outsideUntil: ContinuousClock.Instant?
    /// The user read why iOS asks about the network, and went on.
    private var begun = false
    /// The last start ended without a core. It isn't tried again until something changed.
    private var blocked = false
    private var restartWanted = false
    private var lastRestart: ContinuousClock.Instant?
    private var settling: Task<Void, Never>?
    private var outsideTimer: Task<Void, Never>?
    /// The PCs whose doorbell rang, and who waits for what they had.
    private var visits: [(pc: String, done: CheckedContinuation<Result<Visit, any Error>, Never>)] = []

    init(model: AppModel, vault: KeyVault, engine: Engine, defaults: UserDefaults = .standard) {
        self.model = model
        self.vault = vault
        self.engine = engine
        self.defaults = defaults
        model.bringUp = { [weak self] in try await self?.comeUp() }
        model.letGo = { [weak self] in self?.outsideEnded() }
        model.observe { [weak self] event in self?.note(event) }
        if !vault.hasIdentity {
            // No core ran on this iPhone. If PCs were paired, the app came from another one.
            defaults.set(false, forKey: Self.connectedOnceKey)
            model.setStatus(defaults.bool(forKey: Self.hadPCsKey) ? .needsPairingAgain : .idle)
        }
    }

    /// Whether the core may start: iOS asks about the local network when it does, so not
    /// before the user was told why.
    var mayStart: Bool { begun || vault.hasIdentity }

    // MARK: What happens

    /// The app came on screen, or is about to.
    func appeared() {
        guard !onScreen else { return }
        onScreen = true
        blocked = false
        time.end()
        settle()
    }

    /// The app left the screen.
    func disappeared() {
        guard onScreen else { return }
        onScreen = false
        // Before anything else: without it iOS may stop the app in the middle of a goodbye.
        if phase != .stopped || settling != nil { time.begin() }
        settle()
    }

    /// The iPhone was unlocked. After a restart that's when the keychain opens.
    func unlocked() {
        guard model.status == .waitingForUnlock else { return }
        blocked = false
        settle()
    }

    /// The user went on after the explanation, to pair. Returns once the core runs or can't.
    func begin() async throws {
        begun = true
        blocked = false
        settle()
        await settling?.value
        _ = try await model.runningNode()
    }

    /// Something needs the core with the app not on screen: iOS gave it time. Returns once the
    /// core runs or can't.
    func workBegan() async {
        blocked = false
        settle()
        await settling?.value
    }

    /// What held the core awake is over.
    func workEnded() {
        // Whatever time iOS gave for it may be gone the next moment: this is for the goodbye.
        if !onScreen, !holdsNodeAwake(), phase != .stopped || settling != nil { time.begin() }
        settle()
    }

    /// The action from outside is done: the core may sleep again.
    func outsideEnded() {
        outsideUntil = nil
        outsideTimer?.cancel()
        settle()
    }

    /// A PC rang its doorbell: takes what's small from it, with the core asleep. With the app
    /// open, or opened meanwhile, it throws `NectarlinkError.Declined`: the PC is connected
    /// then, or about to be.
    func visit(_ pc: String) async throws -> Visit {
        guard mayStart, !onScreen, !isWanted else { throw NectarlinkError.Declined }
        time.begin()
        blocked = false
        return try await withCheckedContinuation { done in
            visits.append((pc, done))
            settle()
        }.get()
    }

    /// Restarts the core with new settings.
    func restart() {
        restartWanted = true
        settle()
    }

    private func comeUp() async throws {
        guard mayStart else { throw AppModel.NotRunning(status: model.status) }
        outsideUntil = .now + Self.outsideLimit
        outsideTimer?.cancel()
        outsideTimer = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.outsideLimit)) != nil else { return }
            self?.outsideEnded()
        }
        blocked = false
        settle()
        await settling?.value
    }

    private func note(_ event: Event) {
        switch event {
        case .networkStuck:
            // Sockets that went bad while the app slept. Once per ten seconds: with no
            // network at all, a new core wouldn't do better.
            if let lastRestart, lastRestart.duration(to: .now) < .seconds(10) { return }
            Self.log.notice("the network is stuck: starting the core again")
            restart()
        case .linkChanged(_, .online):
            if !defaults.bool(forKey: Self.connectedOnceKey) { defaults.set(true, forKey: Self.connectedOnceKey) }
        case .deviceAdded, .deviceRemoved:
            defaults.set(!model.pcs.isEmpty, forKey: Self.hadPCsKey)
        default: break
        }
    }

    // MARK: Getting there

    private var isWanted: Bool {
        guard mayStart else { return false }
        if onScreen || holdsNodeAwake() { return true }
        return outsideUntil.map { $0 > .now } ?? false
    }

    private func settle() {
        if settling != nil {
            // Back while the core says goodbye: wake it now, not after the goodbye.
            // The same in the middle of a visit, which that ends.
            if phase == .suspending || phase == .visiting, isWanted, let node = model.node {
                Task.detached { await node.resume() }
            }
            return
        }
        settling = Task { [weak self] in
            while let self, await self.step() {}
            self?.settled()
        }
    }

    private func settled() {
        settling = nil
        // The core couldn't start, or the app is open.
        let left = visits
        visits = []
        for visit in left { visit.done.resume(returning: .failure(NectarlinkError.Declined)) }
        if !onScreen { time.end() }
    }

    /// Does the next thing there is to do. False when there's nothing.
    private func step() async -> Bool {
        if restartWanted {
            restartWanted = false
            if let node = model.node {
                lastRestart = .now
                model.setStatus(.starting)
                onAsleep?()
                await node.shutdown()
                model.detach(.starting)
                phase = .stopped
                return true
            }
        }
        switch phase {
        case .stopped:
            guard isWanted || !visits.isEmpty, !blocked else { return false }
            await start(asleep: !isWanted)
        case .running, .suspending:
            guard !isWanted, let node = model.node else { return false }
            await sleep(node)
        case .visiting: return false
        case .suspended:
            guard let node = model.node else { return false }
            guard isWanted else {
                guard !visits.isEmpty else { return false }
                await visit(node, visits.removeFirst())
                return true
            }
            await node.resume()
            phase = .running
            onAwake?(node)
        }
        return true
    }

    private func sleep(_ node: NectarlinkNode) async {
        phase = .suspending
        onAsleep?()
        time.begin()
        let deadline = min(max(time.remaining - .seconds(5), .seconds(1)), Self.longestGoodbye)
        await node.suspend(deadlineMs: UInt32(clamping: deadline.milliseconds))
        if isWanted {
            // `settle` woke it already, if this was in time. Again does no harm.
            await node.resume()
            phase = .running
            onAwake?(node)
        } else {
            phase = .suspended
        }
    }

    private func visit(_ node: NectarlinkNode, _ next: (pc: String, done: CheckedContinuation<Result<Visit, any Error>, Never>)) async {
        phase = .visiting
        onVisit?(true)
        let within = min(max(time.remaining - .seconds(2), .seconds(2)), Self.longestVisit)
        do {
            let found = try await node.visit(id: next.pc, withinMs: UInt32(clamping: within.milliseconds))
            next.done.resume(returning: .success(found))
        } catch {
            next.done.resume(returning: .failure(error))
        }
        onVisit?(false)
        phase = .suspended
    }

    private func start(asleep: Bool) async {
        model.setStatus(.starting)
        for attempt in 1...2 {
            var started: NectarlinkNode?
            do {
                let vault = vault
                switch try await Task.detached(operation: { try vault.open() }).value {
                case .ready: break
                case .locked:
                    end(.waitingForUnlock)
                    return
                case .lost:
                    try await startOver()
                    return
                }
                let engine = engine, bridge = model.bridge
                bridge.hold()
                let node = try await Task.detached {
                    try await asleep ? (engine.startAsleep ?? engine.start)(bridge) : engine.start(bridge)
                }.value
                started = node
                try await model.attach(node)
                phase = asleep ? .suspended : .running
                defaults.set(!model.pcs.isEmpty, forKey: Self.hadPCsKey)
                if !asleep { onAwake?(node) }
                return
            } catch {
                Self.log.error("start \(attempt) failed: \(String(describing: error), privacy: .private)")
                await started?.shutdown()
                if attempt == 1 { try? await Task.sleep(for: engine.pause) }
            }
        }
        end(.failed)
    }

    /// The files are here but the key that opens them isn't: this is another iPhone now.
    private func startOver() async throws {
        Self.log.notice("the key is gone: pairing starts over")
        let vault = vault, engine = engine
        try await Task.detached {
            try engine.setKeyAside()
            try vault.startOver()
        }.value
        begun = false
        defaults.set(false, forKey: Self.connectedOnceKey)
        model.show(CoreSnapshot())
        end(.needsPairingAgain)
    }

    private func end(_ status: AppModel.Status) {
        blocked = true
        model.setStatus(status)
    }
}

extension Duration {
    var milliseconds: Int64 {
        components.seconds * 1000 + components.attoseconds / 1_000_000_000_000_000
    }
}
