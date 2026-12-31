// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// A screen that isn't one: it's chosen or not, starts or not, and ends when a test says so.
@MainActor
final class FakeScreen: ScreenSource {
    var isAvailable = true
    var picks = true
    var startFails = false
    private(set) var asked = 0
    private(set) var started: [MirrorRequest] = []
    private(set) var stops = 0
    private var ended: (@MainActor (ScreenEnd) -> Void)?

    func choose() async throws -> Bool {
        asked += 1
        await Task.yield()
        return picks
    }

    func start(_ request: MirrorRequest, into pipeline: MirrorPipeline, ended: @escaping @MainActor (ScreenEnd) -> Void) async throws {
        if startFails { throw CocoaError(.featureUnsupported) }
        started.append(request)
        self.ended = ended
    }

    /// While set, ending takes until a test clears it, as iOS takes a moment.
    var endsSlowly = false

    func stop() async {
        stops += 1
        while endsSlowly { try? await Task.sleep(for: .milliseconds(5)) }
    }
    func end(_ how: ScreenEnd) { ended?(how) }
}

/// The core's stream, writing down what it's given.
final class FakeStream: MirrorStream, @unchecked Sendable {
    struct Packet: Equatable, Sendable {
        var kind: VideoPacketKind
        var timeUs: UInt64
        var data: Data
    }

    let packets = Mutex<[Packet]>([])
    let reasons = Mutex<[MirrorEndReason]>([])
    let answer = Mutex<MirrorSendResult>(.queued)

    convenience init() { self.init(noHandle: .init()) }

    override func send(kind: VideoPacketKind, timeUs: UInt64, data: Data) -> MirrorSendResult {
        packets.withLock { $0.append(Packet(kind: kind, timeUs: timeUs, data: data)) }
        return answer.withLock { $0 }
    }

    override func end() {}
    override func endBecause(reason: MirrorEndReason) { reasons.withLock { $0.append(reason) } }
}

/// A PC that asks for the screen when it's asked to.
final class MirrorNode: NectarlinkNode, @unchecked Sendable {
    let video = FakeStream()
    let sound = FakeStream()
    let calls = Mutex<[String]>([])
    let refusal = Mutex<NectarlinkError?>(nil)

    convenience init() { self.init(noHandle: .init()) }
    private func note(_ call: String) { calls.withLock { $0.append(call) } }
    var noted: [String] { calls.withLock { $0 } }

    override func askPcToShowScreen(id: String) async throws {
        note("ask")
        if let refusal = refusal.withLock({ $0 }) { throw refusal }
    }

    let numbers = Mutex<[UInt64?]>([])
    override func mirrorOpenRun(pcId: String, session: UInt32, audio: Bool, run: UInt64?) async throws -> MirrorStream {
        numbers.withLock { $0.append(run) }
        note(audio ? "sound" : "open")
        return audio ? sound : video
    }
    override func mirrorRefused(pcId: String) async throws { note("stop \(pcId)") }
    override func peerOffers(id: String, capability: String) throws -> Bool { true }
}

@MainActor
@Suite("Showing the screen")
struct MirrorCenterTests {
    let screen = FakeScreen()
    let node = MirrorNode()
    let model = makeModel()
    let world = World()
    let center: MirrorCenter
    let pc = PreviewModel.studio

    @MainActor final class World {
        var opened: [String] = []
        var notices: [String] = []
        var workEnded = 0
        var isOnScreen = true
    }

    init() {
        let world = world
        center = MirrorCenter(source: screen, isOnScreen: { world.isOnScreen })
        model.preview(node, pcs: [PreviewModel.pc()])
        center.attach(
            model, openScreen: { world.opened.append($0) }, notify: { _, _, text in world.notices.append(text) },
            workEnded: { world.workEnded += 1 }
        )
    }

    func until(_ what: String, _ done: @MainActor () -> Bool) async throws {
        for _ in 0..<300 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out: \(what)")
    }

    var isShowing: Bool { if case .showing = center.phase { true } else { false } }

    func share(sound: Bool = false) async throws {
        await center.show(on: pc)
        center.requested(MirrorRequest(pc: pc, sound: sound))
        try await until("showing") { isShowing }
    }

    @Test func aTapHereGoesThroughThePCAndApplesWindow() async throws {
        await center.show(on: pc)
        #expect(center.phase == .asking(pc: pc))
        #expect(screen.asked == 0, "the PC answers first")
        center.requested(MirrorRequest(pc: pc))
        try await until("showing") { isShowing }
        #expect(screen.asked == 1)
        #expect(node.noted == ["ask", "open"])
        #expect(world.opened.isEmpty, "nobody is asked twice")
        #expect(center.holdsNodeAwake)
    }

    @Test func aPCThatAsksGetsNothingBeforeTheUserSaysYes() async throws {
        center.requested(MirrorRequest(pc: pc))
        #expect(center.phase == .asked(MirrorRequest(pc: pc)))
        #expect(world.opened == [pc])
        #expect(screen.asked == 0 && node.noted.isEmpty && !center.holdsNodeAwake)
        await center.accept()
        #expect(isShowing)
        #expect(node.noted == ["open"])
    }

    @Test func aNoIsToldToThePC() async throws {
        center.requested(MirrorRequest(pc: pc))
        await center.stop()
        #expect(center.phase == .idle)
        try await until("told") { node.noted == ["stop \(pc)"] }
        #expect(screen.asked == 0)
    }

    @Test func closingApplesWindowIsANoWithoutAWord() async throws {
        screen.picks = false
        center.requested(MirrorRequest(pc: pc))
        await center.accept()
        #expect(center.phase == .idle)
        #expect(world.workEnded == 1)
        try await until("told") { node.noted == ["stop \(pc)"] }
    }

    @Test func offScreenItsSaidInANotification() {
        world.isOnScreen = false
        center.requested(MirrorRequest(pc: pc))
        #expect(world.notices == ["Studio PC would like to see your iPhone's screen."])
    }

    @Test func soundComesOnlyWhenThePCAskedForIt() async throws {
        try await share(sound: true)
        #expect(node.noted == ["ask", "open", "sound"])
        #expect(screen.started.map(\.sound) == [true])
    }

    /// The PC takes only the stream of what it asked for last.
    @Test func itAnswersWhatThePCAskedForLast() async throws {
        center.requested(MirrorRequest(pc: pc, sound: true, run: 5))
        center.requested(MirrorRequest(pc: pc, sound: true, run: 6))
        await center.accept()
        #expect(isShowing)
        #expect(node.numbers.withLock { $0 } == [6, 6])
    }

    @Test func stoppedHereEndsEverythingOnce() async throws {
        try await share()
        await center.stop()
        #expect(center.phase == .idle)
        #expect(!center.holdsNodeAwake)
        #expect(node.video.reasons.withLock { $0 } == [.stoppedHere])
        #expect(screen.stops == 1)
        #expect(world.workEnded == 1)
        // What the old one still says is no news.
        screen.end(.failed)
        try await Task.sleep(for: .milliseconds(50))
        #expect(center.phase == .idle)
    }

    @Test func stoppedOnThePCEndsItWithoutAWordBack() async throws {
        try await share()
        await center.stopRequested(by: "another")
        #expect(isShowing)
        await center.stopRequested(by: pc)
        #expect(center.phase == .idle)
        #expect(node.video.reasons.withLock { $0 } == [.stoppedByViewer])
        #expect(!node.noted.contains("stop \(pc)"))
    }

    @Test func aStopWithANumberLeavesWhatThePCAskedForSince() async throws {
        center.requested(MirrorRequest(pc: pc, run: 6))
        await center.stopRequested(by: pc, run: 5)
        #expect(center.phase == .asked(MirrorRequest(pc: pc, run: 6)))
        await center.accept()
        #expect(isShowing)
        await center.stopRequested(by: pc, run: 5)
        #expect(isShowing)
        await center.stopRequested(by: pc, run: 6)
        #expect(center.phase == .idle)
        // A lost connection has no number and ends whatever is on.
        center.requested(MirrorRequest(pc: pc, run: 7))
        await center.stopRequested(by: pc)
        #expect(center.phase == .idle)
    }

    @Test func aRequestWhileTheLastOneEndsIsntLost() async throws {
        center.requested(MirrorRequest(pc: pc, run: 5))
        await center.accept()
        screen.endsSlowly = true
        let stopping = Task { await center.stopRequested(by: pc, run: 5) }
        try await until("it ends") { screen.stops == 1 }
        center.requested(MirrorRequest(pc: pc, run: 6))
        screen.endsSlowly = false
        await stopping.value
        #expect(center.phase == .asked(MirrorRequest(pc: pc, run: 6)))
        await center.stopRequested(by: pc, run: 6)

        // Stopped here meanwhile, it gets that answer.
        center.requested(MirrorRequest(pc: pc, run: 7))
        await center.accept()
        screen.endsSlowly = true
        let ending = Task { await center.stop() }
        try await until("it ends") { screen.stops == 2 }
        center.requested(MirrorRequest(pc: pc, run: 8))
        screen.endsSlowly = false
        await ending.value
        #expect(center.phase == .idle)
        try await until("told of both") { node.noted.filter { $0 == "stop \(pc)" }.count == 2 }
    }

    @Test func whenIOSStopsItItSaysSoAndNothingStartsAgain() async throws {
        try await share()
        screen.end(.bySystem)
        try await until("ended") { !center.holdsNodeAwake }
        #expect(center.phase == .ended(pc: pc, "iPhone stopped sharing its screen. Start it again to go on."))
        #expect(screen.asked == 1)
        // The user stopping it in iOS's own display needs no explanation.
        try await share()
        screen.end(.byUser)
        try await until("ended") { !center.holdsNodeAwake }
        #expect(center.phase == .idle)
    }

    @Test func aCaptureThatDoesntStartIsSaidOnBothSides() async throws {
        screen.startFails = true
        center.requested(MirrorRequest(pc: pc))
        await center.accept()
        #expect(center.phase == .ended(pc: pc, "iPhone couldn't share its screen. Try again."))
        #expect(node.video.reasons.withLock { $0 } == [.captureFailed])
        try await until("told") { node.noted.contains("stop \(pc)") }
        #expect(!center.holdsNodeAwake)
    }

    @Test func aPCThatRefusesIsNamed() async {
        node.refusal.withLock { $0 = .Offline }
        await center.show(on: pc)
        #expect(center.phase == .ended(pc: pc, "Studio PC is offline."))
    }

    @Test func anotherPCDoesntThrowOutTheFirst() async throws {
        try await share()
        center.requested(MirrorRequest(pc: "other"))
        #expect(isShowing)
        try await until("told") { node.noted.contains("stop other") }
        #expect(node.video.reasons.withLock { $0 }.isEmpty)
    }

    @Test func anIPhoneThatCantSaysNo() async throws {
        screen.isAvailable = false
        center.requested(MirrorRequest(pc: pc))
        #expect(center.phase == .idle)
        try await until("told") { node.noted == ["stop \(pc)"] }
        await center.show(on: pc)
        #expect(center.phase == .idle)
    }

    @Test func onlyTheWholeScreenCanBeAskedFor() {
        func options(session: UInt32 = 0, app: String? = nil, soundOnly: Bool = false) -> MirrorOptions {
            MirrorOptions(
                maxSize: 1600, fps: 60, bitrate: 8_000_000, audio: false, session: session, app: app, stayAwake: true, screenOff: true,
                soundOnly: soundOnly, appUser: nil, noPrompt: false, notificationKey: nil, continueOpen: false
            )
        }
        #expect(MirrorCenter.canTake(options()))
        #expect(!MirrorCenter.canTake(options(session: 3)))
        #expect(!MirrorCenter.canTake(options(app: "com.example")))
        #expect(!MirrorCenter.canTake(options(soundOnly: true)))
    }

    @Test func whatAPCAsksForStaysWithinReason() {
        let wild = MirrorRequest(pc: "x", maxSize: 0, fps: 1000, bitrate: 0)
        #expect(wild.maxSize == 320 && wild.fps == 60 && wild.bitrate == 500_000)
    }
}
