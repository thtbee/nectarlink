// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation
import os

/// Photo backup, as far as it's this iPhone's: the PC copies, and knows what it has, so no photo
/// comes twice. This shows how that's going and keeps the core awake for it, after a tap or
/// while the iPhone charges. With the app open the PC does it by itself.
@MainActor
@Observable
final class BackupCenter {
    enum Reason: Equatable, Sendable {
        case tap
        /// iOS gave the app some minutes, mostly while the iPhone charges.
        case charging
    }

    /// What each PC said last, by its ID. Kept over a restart.
    private(set) var statuses: [String: BackupStatus]
    /// The round that's going.
    private(set) var round: BackupRound?
    private(set) var reason = Reason.tap
    /// How the last round after a tap ended, until the next one.
    private(set) var lastResult: BackupRound.Result?
    /// iOS lets the round go on after the user left the app.
    private(set) var isContinuing = false
    /// When iOS last gave the app time while charging, so the user sees whether it ever does.
    private(set) var lastCharge: Date?
    /// Whether iOS is asked for time while the iPhone charges.
    var runsWhileCharging: Bool {
        didSet {
            guard runsWhileCharging != oldValue else { return }
            defaults.set(!runsWhileCharging, forKey: Self.notWhileChargingKey)
            planChanged()
        }
    }

    /// Called when what to ask iOS for may be different.
    @ObservationIgnored var planChanged: @MainActor () -> Void = {}

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let makeRun: @MainActor () -> any ContinuedRun
    @ObservationIgnored private let limits: [Reason: BackupRound.Limits]
    @ObservationIgnored private let beat: Duration
    /// Asks a PC to look for new photos now.
    @ObservationIgnored private var ask: @Sendable (String) async throws -> Void = { _ in }
    @ObservationIgnored private var pcs: @MainActor () -> [PC] = { [] }
    @ObservationIgnored private var workBegan: @MainActor () async -> Void = {}
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var run: (any ContinuedRun)?
    @ObservationIgnored private var tapped: Task<Void, Never>?
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "backup")

    private static let statusesKey = "backup.statuses"
    private static let notWhileChargingKey = "backup.notWhileCharging"
    private static let lastChargeKey = "backup.lastCharge"

    /// - Parameter beat: How often a round looks whether it's still worth waiting.
    init(
        defaults: UserDefaults,
        makeRun: @escaping @MainActor () -> any ContinuedRun = { SystemContinuedRun() },
        limits: [Reason: BackupRound.Limits] = [.charging: BackupRound.Limits(reach: .seconds(90))],
        beat: Duration = .milliseconds(500)
    ) {
        self.defaults = defaults
        self.makeRun = makeRun
        self.limits = limits
        self.beat = beat
        let kept = defaults.data(forKey: Self.statusesKey).flatMap { try? JSONDecoder().decode([String: BackupStatus].self, from: $0) }
        statuses = (kept ?? [:]).mapValues(\.whileAway)
        runsWhileCharging = !defaults.bool(forKey: Self.notWhileChargingKey)
        lastCharge = defaults.object(forKey: Self.lastChargeKey) as? Date
    }

    /// - Parameters:
    ///   - workBegan: Something needs the core, also with the app not on screen. Returns once it
    ///     runs or can't: only then are the PCs known, when iOS started the app just for this.
    ///   - workEnded: Nothing here needs it any more.
    func attach(
        pcs: @escaping @MainActor () -> [PC], ask: @escaping @Sendable (String) async throws -> Void,
        workBegan: @escaping @MainActor () async -> Void = {}, workEnded: @escaping @MainActor () -> Void = {}
    ) {
        self.pcs = pcs
        self.ask = ask
        self.workBegan = workBegan
        self.workEnded = workEnded
    }

    // MARK: What there is

    /// Whether the core has to keep running although the app isn't on screen.
    var holdsNodeAwake: Bool { isCharging || (round != nil && isContinuing) }
    /// iOS gave the app time, and it isn't over.
    @ObservationIgnored private var isCharging = false
    @ObservationIgnored private var isStopped = false

    /// Whether a PC is copying photos now, on its own or because it was asked.
    var isActive: Bool { round != nil || statuses.values.contains(where: \.isActive) }

    /// PCs that say how their backup goes and may have something to do.
    var candidates: [PC] {
        pcs().filter { $0.offers(CapabilityID.photosBackup) && $0.reconnect && !$0.removedByPeer && statuses[$0.id]?.step != .off }
    }

    /// Whether a PC is known to back up this iPhone.
    var isUsed: Bool { candidates.contains { statuses[$0.id] != nil } }

    /// How long iOS needn't start a round for. Sooner when something waits.
    var restAfter: Duration {
        let waits = candidates.compactMap { statuses[$0.id] }.contains { $0.step != .done || $0.held > 0 }
        return waits ? .seconds(15 * 60) : .seconds(4 * 3600)
    }

    // MARK: Rounds

    /// The user wants it now. Goes on after they left the app, if iOS lets it.
    func backUpNow() {
        guard round == nil, tapped == nil else { return }
        lastResult = nil
        let run = makeRun()
        let words = Self.words(for: nil)
        // Asked for right at the tap: iOS gives no time later.
        if run.start(title: words.title, subtitle: words.subtitle, ended: { [weak self] in self?.runEnded($0) }) {
            self.run = run
            isContinuing = true
        }
        tapped = Task {
            let result = await go(.tap)
            lastResult = result
            tapped = nil
        }
    }

    /// iOS gave the app time. Returns when the PCs are through, or the time is.
    /// - Returns: Whether it's worth coming back only later.
    func backUpWhileCharging() async -> Bool {
        // A round after a tap goes on: this one only has to wait for it.
        if let tapped {
            await tapped.value
            return lastResult == .finished
        }
        guard round == nil, !isCharging else { return false }
        lastCharge = .now
        defaults.set(lastCharge, forKey: Self.lastChargeKey)
        // Before the core is asked for: this is what keeps it awake.
        isCharging = true
        isStopped = false
        await workBegan()
        // The user may have opened the app meanwhile and started a round.
        if !isStopped, round == nil { return await go(.charging) == .finished }
        isCharging = false
        workEnded()
        return false
    }

    /// Ends the round: the user's wish, or iOS takes the time back. What's copied stays, and the
    /// PC goes on with the rest the next time.
    func stop() {
        isStopped = true
        round?.stop()
    }

    private func go(_ reason: Reason) async -> BackupRound.Result {
        self.reason = reason
        round = BackupRound(pcs: candidates.map { ($0.id, $0.isConnected) }, limits: limits[reason] ?? BackupRound.Limits())
        while var now = round, !now.isOver {
            now.tick()
            let toAsk = now.toAsk
            for pc in toAsk { now.asked(pc) }
            round = now
            for pc in toAsk { request(pc) }
            show()
            try? await Task.sleep(for: beat)
        }
        let result = round?.result ?? .stopped
        Self.log.notice("a round ended: \(String(describing: result), privacy: .public), \(self.round?.copied ?? 0) copied")
        round = nil
        run?.finish(success: result == .finished)
        run = nil
        isContinuing = false
        if reason == .charging { isCharging = false }
        workEnded()
        return result
    }

    private func request(_ pc: String) {
        let ask = ask
        Task {
            do {
                try await ask(pc)
            } catch {
                Self.log.notice("a PC couldn't be asked for a backup: \(String(describing: type(of: error)), privacy: .public)")
                // One that just went offline is waited for.
                if pcs().first(where: { $0.id == pc })?.isConnected == true { round?.cantAsk(pc) }
            }
        }
    }

    private func runEnded(_ end: ContinuedRunEnd) {
        guard run != nil else { return }
        run = nil
        isContinuing = false
        switch end {
        // The round goes on while the app is open.
        case .refused: workEnded()
        case .stopped: stop()
        }
    }

    private func show() {
        guard let run, let round else { return }
        let words = Self.words(for: round)
        run.show(title: words.title, subtitle: words.subtitle, completed: round.completed, of: max(round.total, 1))
    }

    static func words(for round: BackupRound?) -> (title: String, subtitle: String) {
        let left = round?.left ?? 0
        return (
            String(localized: "backup.running", defaultValue: "Backing up photos"),
            left > 0 ? BackupWords.left(left) : String(localized: "backup.looking", defaultValue: "Looking for new photos")
        )
    }

    // MARK: What happens

    func note(_ event: Event) {
        switch event {
        case .photoBackup(let pc, let backup):
            let status = BackupStatus(backup)
            let wasOff = statuses[pc].map { $0.step == .off } ?? true
            set(pc, status)
            round?.heard(pc, status)
            // Turned on or off at the PC.
            if wasOff != (status.step == .off) { planChanged() }
        case .photoBackupSending(let pc, let sent, let total, let over):
            let part = over ? 1 : total == 0 ? 0 : Double(sent) / Double(total)
            round?.moved(pc, Self.fetchShare + (1 - Self.fetchShare) * part)
        case .linkChanged(let pc, let link):
            let isConnected = if case .online = link { true } else { false }
            if !isConnected, let status = statuses[pc], status.isActive { set(pc, status.whileAway) }
            round?.linked(pc, isConnected)
        case .deviceRemoved(let pc):
            guard statuses[pc] != nil else { return }
            statuses[pc] = nil
            keep()
            planChanged()
        default: break
        }
    }

    /// A photo's original is this far on its way from iCloud, 0 to 1.
    func fetched(_ fraction: Double) {
        round?.moved(nil, Self.fetchShare * fraction)
    }

    /// Coming from iCloud is this much of a photo's progress, the way to the PC is the rest.
    private static let fetchShare = 0.4

    private func set(_ pc: String, _ status: BackupStatus) {
        guard statuses[pc] != status else { return }
        statuses[pc] = status
        keep()
    }

    private func keep() {
        defaults.set(try? JSONEncoder().encode(statuses), forKey: Self.statusesKey)
    }
}
