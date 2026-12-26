// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import BackgroundTasks
import Foundation
import NectarlinkCore
import NectarlinkShared
import Testing
@testable import NectarLink

@Suite("A round of photo backup")
struct BackupRoundTests {
    private let start = ContinuousClock.now
    private func at(_ seconds: Double) -> ContinuousClock.Instant { start + .seconds(seconds) }

    private func round(_ pcs: [(id: String, isConnected: Bool)] = [("a", true)]) -> BackupRound {
        BackupRound(pcs: pcs, now: start)
    }

    @Test func goesFromTheQuestionToTheLastPhoto() {
        var round = round()
        #expect(round.toAsk == ["a"])
        round.asked("a", now: at(0))
        #expect(round.toAsk.isEmpty)
        round.heard("a", BackupStatus(step: .waiting), now: at(1))
        round.heard("a", BackupStatus(step: .looking), now: at(1))
        #expect(round.fraction == nil)
        round.heard("a", BackupStatus(step: .copying, left: 4), now: at(2))
        #expect(round.left == 4 && round.fraction == 0)
        round.moved("a", 0.5, now: at(3))
        #expect(round.completed == 500 && round.total == 4000)
        round.heard("a", BackupStatus(step: .copying, left: 3), now: at(4))
        #expect(round.copied == 1 && round.completed == 1000)
        round.heard("a", BackupStatus(step: .done), now: at(5))
        #expect(round.isOver && round.result == .finished && round.completed == round.total)
    }

    @Test func theBarNeverGoesBack() {
        var round = round()
        round.asked("a", now: at(0))
        round.heard("a", BackupStatus(step: .copying, left: 2), now: at(1))
        round.moved("a", 0.9, now: at(2))
        round.moved("a", 0.2, now: at(2))
        #expect(round.completed == 900)
        // It turned out that it couldn't be sent, and new photos came: more to do, not less done.
        round.heard("a", BackupStatus(step: .looking), now: at(3))
        round.heard("a", BackupStatus(step: .copying, left: 6), now: at(4))
        #expect(round.completed == 900 && round.total == 6000)
        round.moved(nil, 0.4, now: at(5))
        #expect(round.completed == 900)
    }

    /// What the PC says when it connects may be about the pass before.
    @Test func aPCThatSaysDoneWithoutLookingIsDoubted() {
        var round = round()
        round.heard("a", BackupStatus(step: .done), now: at(0))
        round.asked("a", now: at(0))
        round.heard("a", BackupStatus(step: .done), now: at(0.1))
        round.tick(now: at(1))
        #expect(!round.isOver)
        round.heard("a", BackupStatus(step: .looking), now: at(1.5))
        round.tick(now: at(10))
        #expect(!round.isOver)
        round.heard("a", BackupStatus(step: .done), now: at(11))
        #expect(round.isOver)
    }

    @Test func aBackupThatIsOffEndsItSoon() {
        var round = round()
        round.asked("a", now: at(0))
        round.heard("a", BackupStatus(step: .off), now: at(0.1))
        round.tick(now: at(4))
        #expect(round.isOver && round.result == .off)
    }

    @Test func waitsForAPCAndThenGivesUp() {
        var round = round([("a", false), ("b", true)])
        #expect(round.toAsk == ["b"])
        round.asked("b", now: at(0))
        round.tick(now: at(10))
        #expect(!round.isOver)
        round.linked("a", true, now: at(12))
        #expect(round.toAsk == ["a"])
        round.asked("a", now: at(12))
        round.tick(now: at(16))
        round.tick(now: at(30))
        #expect(round.isOver && round.result == .noAnswer)

        var alone = self.round([("a", false)])
        alone.tick(now: at(21))
        #expect(alone.isOver && alone.result == .unreachable)
    }

    @Test func aLostConnectionIsAskedAgainWhenItsBack() {
        var round = round()
        round.asked("a", now: at(0))
        round.heard("a", BackupStatus(step: .copying, left: 3), now: at(1))
        round.linked("a", false, now: at(2))
        round.tick(now: at(10))
        #expect(!round.isOver)
        round.linked("a", true, now: at(11))
        #expect(round.toAsk == ["a"])
        round.asked("a", now: at(11))
        round.heard("a", BackupStatus(step: .copying, left: 3), now: at(12))
        #expect(round.total == 3000)
    }

    @Test func nothingMovingForLongEndsIt() {
        var round = round()
        round.asked("a", now: at(0))
        round.heard("a", BackupStatus(step: .copying, left: 3), now: at(1))
        round.tick(now: at(9 * 60))
        round.moved(nil, 0.1, now: at(9 * 60))
        round.tick(now: at(18 * 60))
        #expect(!round.isOver)
        round.tick(now: at(20 * 60))
        #expect(round.result == .standstill && round.isOver)
    }

    @Test func oneFullDriveDoesntHideTheOtherPCsBackup() {
        var round = round([("a", true), ("b", true)])
        for pc in ["a", "b"] {
            round.asked(pc, now: at(0))
            round.heard(pc, BackupStatus(step: .copying, left: 2), now: at(1))
        }
        round.heard("a", BackupStatus(step: .full), now: at(2))
        #expect(!round.isOver && round.left == 2)
        round.heard("b", BackupStatus(step: .done), now: at(3))
        #expect(round.isOver && round.result == .finished)
        round.stop()
        #expect(round.result == .stopped)
    }
}

@MainActor
@Suite("Photo backup", .serialized)
struct BackupCenterTests {
    final class Run: ContinuedRun {
        var starts = true
        var shown: (subtitle: String, completed: Int64, total: Int64)?
        var finished: Bool?
        var ended: (@MainActor (ContinuedRunEnd) -> Void)?

        func start(title _: String, subtitle _: String, ended: @escaping @MainActor (ContinuedRunEnd) -> Void) -> Bool {
            self.ended = ended
            return starts
        }
        func show(title _: String, subtitle: String, completed: Int64, of total: Int64) { shown = (subtitle, completed, total) }
        func finish(success: Bool) { finished = success }
    }

    private let defaults: UserDefaults
    private let run = Run()

    init() throws {
        let name = "backup-tests"
        defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
    }

    private func pc(_ id: String = "a", connected: Bool = true) -> PC {
        var pc = PC(id: id, name: "Studio PC", connection: connected ? .connected(.init()) : .offline(lastSeen: nil))
        pc.capabilities = [CapabilityID.photosBackup]
        return pc
    }

    private func center(_ pcs: [PC], ask: @escaping @Sendable (String) async throws -> Void = { _ in }) -> BackupCenter {
        let center = BackupCenter(defaults: defaults, makeRun: { [run] in run }, beat: .milliseconds(5))
        center.attach(pcs: { pcs }, ask: ask)
        return center
    }

    private func said(_ step: PhotoBackupStep, left: UInt32 = 0, copied: UInt32 = 0, held: UInt32 = 0) -> Event {
        .photoBackup(id: "a", backup: PhotoBackup(step: step, videos: false, left: left, copied: copied, held: held, finished: 1_790_000_000))
    }

    private func eventually(_ what: () -> Bool) async throws {
        for _ in 0..<600 where !what() { try await Task.sleep(for: .milliseconds(5)) }
        #expect(what())
    }

    @Test func aTapGoesOnInTheBackgroundUntilThePCIsThrough() async throws {
        let asked = AsyncStream<String>.makeStream()
        let center = center([pc()]) { asked.continuation.yield($0) }
        var ends = 0
        center.attach(pcs: { [self.pc()] }, ask: { asked.continuation.yield($0) }, workEnded: { ends += 1 })
        center.backUpNow()
        var questions = asked.stream.makeAsyncIterator()
        #expect(await questions.next() == "a")
        #expect(center.holdsNodeAwake && center.isActive)
        center.note(said(.waiting))
        center.note(said(.copying, left: 2, copied: 5))
        try await eventually { run.shown?.total == 2000 }
        center.note(.photoBackupSending(id: "a", sent: 50, total: 100, over: false))
        try await eventually { run.shown?.completed == 700 }
        center.note(said(.done, copied: 7))
        try await eventually { center.round == nil }
        #expect(run.finished == true && center.lastResult == .finished)
        #expect(!center.holdsNodeAwake && ends == 1)
        #expect(center.statuses["a"]?.copied == 7)
    }

    /// Without iOS's leave it still runs, but only with the app open.
    @Test func aRefusalLeavesItToTheOpenApp() async throws {
        let center = center([pc()])
        center.backUpNow()
        try await eventually { center.round != nil }
        run.ended?(.refused)
        #expect(center.round != nil && !center.isContinuing && !center.holdsNodeAwake)
        center.stop()
        try await eventually { center.round == nil }
        #expect(center.lastResult == .stopped)
    }

    @Test func theUserStopsItInIOSsOwnView() async throws {
        let center = center([pc()])
        center.backUpNow()
        try await eventually { center.round != nil }
        run.ended?(.stopped)
        try await eventually { center.round == nil }
        #expect(center.lastResult == .stopped)
    }

    @Test func timeWhileChargingWakesTheCoreAndLetsItGo() async throws {
        let center = center([pc(connected: false)])
        var calls: [String] = []
        center.attach(pcs: { [self.pc(connected: false)] }, ask: { _ in }, workBegan: { calls.append("began") }, workEnded: { calls.append("ended") })
        let work = Task { await center.backUpWhileCharging() }
        try await eventually { center.round != nil }
        #expect(center.holdsNodeAwake && calls == ["began"])
        center.note(.linkChanged(id: "a", link: .online(relayed: false, rttMs: 4)))
        try await eventually { center.round?.toAsk.isEmpty == true }
        center.note(said(.looking))
        center.note(said(.done))
        #expect(await work.value)
        #expect(calls == ["began", "ended"] && center.lastCharge != nil && run.finished == nil)
        #expect(BackupCenter(defaults: defaults).lastCharge != nil)
    }

    /// iOS starts the app for this alone: no PC is known until the core runs.
    @Test func timeWhileChargingWaitsForTheCoreToKnowThePCs() async throws {
        let center = center([])
        var known: [PC] = []
        center.attach(pcs: { known }, ask: { _ in }, workBegan: {
            #expect(center.holdsNodeAwake)
            try? await Task.sleep(for: .milliseconds(20))
            known = [self.pc()]
        })
        let work = Task { await center.backUpWhileCharging() }
        try await eventually { center.round?.toAsk.isEmpty == true }
        center.note(said(.looking))
        center.note(said(.done))
        #expect(await work.value && !center.holdsNodeAwake)
    }

    @Test func timeThatIsTakenBackBeforeTheCoreRunsEndsIt() async {
        let center = center([pc()])
        var ends = 0
        center.attach(pcs: { [self.pc()] }, ask: { _ in }, workBegan: { center.stop() }, workEnded: { ends += 1 })
        #expect(await !center.backUpWhileCharging())
        #expect(ends == 1 && center.round == nil && !center.holdsNodeAwake)
    }

    @Test func whatThePCSaidIsKeptAndNeverLooksAliveWhenItIsnt() {
        let center = center([pc()])
        center.note(said(.copying, left: 9, copied: 3))
        #expect(center.isActive)
        #expect(BackupCenter(defaults: defaults).statuses["a"] == BackupStatus(step: .waiting, left: 9, copied: 3, finished: Date(timeIntervalSince1970: 1_790_000_000)))
        center.note(.linkChanged(id: "a", link: .offline(lastSeen: nil)))
        #expect(!center.isActive && center.statuses["a"]?.left == 9)
        center.note(.deviceRemoved(id: "a"))
        #expect(center.statuses.isEmpty && BackupCenter(defaults: defaults).statuses.isEmpty)
    }

    @Test func iOSIsAskedOnlyWhenAPCBacksUp() {
        let center = center([pc()])
        var plans = 0
        center.planChanged = { plans += 1 }
        #expect(!center.isUsed && center.runsWhileCharging)
        center.note(said(.off))
        #expect(!center.isUsed && center.candidates.isEmpty)
        center.note(said(.done))
        #expect(center.isUsed && plans == 1)
        #expect(center.restAfter == .seconds(4 * 3600))
        center.note(said(.done, held: 2))
        #expect(center.restAfter == .seconds(15 * 60))
        center.runsWhileCharging = false
        #expect(plans == 2 && !BackupCenter(defaults: defaults).runsWhileCharging)
    }

    @Test func aPCThatCantBeAskedEndsIt() async throws {
        let center = center([pc()]) { _ in throw NectarlinkError.Unsupported }
        center.backUpNow()
        try await eventually { center.lastResult == .noAnswer }
        #expect(BackupWords.end(.noAnswer) != nil && BackupWords.end(.full) == nil)
    }
}

@MainActor
@Suite("Time while charging")
struct BackupTaskTests {
    @Test func iOSKnowsTheTask() {
        let info = Bundle.main.infoDictionary
        #expect((info?["BGTaskSchedulerPermittedIdentifiers"] as? [String])?.contains(BackupTask.identifier) == true)
        #expect((info?["UIBackgroundModes"] as? [String])?.contains("processing") == true)
    }

    @Test func asksForPowerAndANetwork() {
        let now = Date(timeIntervalSince1970: 1_790_000_000)
        let request = BackupTask.request(after: .seconds(900), now: now)
        #expect(request.requiresExternalPower && request.requiresNetworkConnectivity)
        #expect(request.earliestBeginDate == now.addingTimeInterval(900))
        #expect(request.identifier == "app.nectarlink.backup")
    }
}
