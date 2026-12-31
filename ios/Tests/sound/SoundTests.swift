// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

@MainActor
private func until(_ what: String, _ done: @MainActor () -> Bool) async throws {
    for _ in 0..<300 {
        if done() { return }
        try await Task.sleep(for: .milliseconds(10))
    }
    Issue.record("timed out: \(what)")
}

@Suite("Sound, the numbers")
struct SoundPlanTests {
    @Test func theSetupFitsEverybodyAtOnce() throws {
        #expect(SoundPlan([]) == nil)
        let playing = try #require(SoundPlan([.play]))
        #expect(!playing.records && !playing.isVoice)
        let talking = try #require(SoundPlan([.play, .talk]))
        #expect(talking.records && talking.isVoice)
        // The room as it sounds, although somebody listens.
        let both = try #require(SoundPlan([.talk, .record]))
        #expect(both.records && !both.isVoice)
    }

    @Test func theMicrophoneComesInPiecesOfTenMilliseconds() {
        var packets = MicPackets()
        #expect(packets.add([Float](repeating: 0, count: 479)).isEmpty)
        let first = packets.add([0.5])
        #expect(first.map(\.timeUs) == [0] && first.map(\.data.count) == [960])
        #expect(Array(first[0].data.suffix(2)) == [0x00, 0x40])
        let more = packets.add([Float](repeating: -1, count: 1000))
        #expect(more.map(\.timeUs) == [10_000, 20_000])
        #expect(Array(more[0].data.prefix(2)) == [0x01, 0x80])
        // Forty samples wait, so the next piece needs forty fewer.
        #expect(packets.add([Float](repeating: 0, count: 440)).map(\.timeUs) == [30_000])
        #expect(packets.add([Float]()).isEmpty)
    }

    @Test func tooLoudIsCutAndNonsenseIsSilence() {
        #expect([2, 1, -2, 0, .nan, .infinity].map(MicPackets.pcm) == [32767, 32767, -32767, 0, 0, 0])
    }

    @Test func theMeterFollowsTheEar() {
        #expect(SoundLevel.shown([Float]()) == 0 && SoundLevel.shown([0, 0]) == 0)
        #expect(SoundLevel.shown([1, -1]) == 1)
        let quiet = SoundLevel.shown([0.01, -0.01]), loud = SoundLevel.shown([0.1, -0.1])
        #expect(abs(quiet - 0.2) < 0.01 && abs(loud - 0.6) < 0.01)
        #expect(SoundLevel.shown(decibels: -160) == 0 && SoundLevel.shown(decibels: .nan) == 0 && SoundLevel.shown(decibels: 3) == 1)
        let half = Data((0..<400).flatMap { _ in [UInt8(0x00), 0x40] })
        #expect(abs(SoundLevel.shown(pcm: half) - 0.88) < 0.01)
        #expect(SoundLevel.shown(pcm: Data([1])) == 0)
    }
}

/// A core that writes down what's asked of it.
final class SoundNode: NectarlinkNode, @unchecked Sendable {
    final class Stream: MirrorStream, @unchecked Sendable {
        let packets = Mutex<[(kind: VideoPacketKind, timeUs: UInt64, size: Int)]>([])
        let reasons = Mutex<[MirrorEndReason]>([])
        let answer = Mutex<MirrorSendResult>(.queued)
        convenience init() { self.init(noHandle: .init()) }
        override func send(kind: VideoPacketKind, timeUs: UInt64, data: Data) -> MirrorSendResult {
            packets.withLock { $0.append((kind, timeUs, data.count)) }
            return answer.withLock { $0 }
        }
        override func end() { reasons.withLock { $0.append(.stopped) } }
        override func endBecause(reason: MirrorEndReason) { reasons.withLock { $0.append(reason) } }
    }

    let stream = Stream()
    let calls = Mutex<[String]>([])
    let refusal = Mutex<NectarlinkError?>(nil)
    let queue = Mutex<[FfiQueueItem]>([])
    let markers = Mutex<[RecordingMarker]>([])

    convenience init() { self.init(noHandle: .init()) }
    var noted: [String] { calls.withLock { $0 } }
    private func note(_ call: String) throws {
        calls.withLock { $0.append(call) }
        if let refusal = refusal.withLock({ $0 }) { throw refusal }
    }

    override func micOpen(pcId: String) async throws -> MirrorStream {
        try note("open")
        return stream
    }
    override func micStop(pcId: String) async throws { try note("stop \(pcId)") }
    override func setPcAudio(id: String, volume: UInt8?, muted: Bool?) async throws { try note("audio \(volume ?? 0)") }
    override func sendQueue(peerId: String?) throws -> [FfiQueueItem] { queue.withLock { $0 } }
    override func sendRecording(id: String, file: FileToSend, markers: [RecordingMarker]) async throws -> String {
        self.markers.withLock { $0 = markers }
        guard case let .uri(name, uri, _) = file else { return "" }
        try note("send \(name) \(uri)")
        return "t\(noted.count)"
    }
}

@MainActor
private func soundModel(_ node: SoundNode) -> AppModel {
    let model = AppModel(defaults: UserDefaults(suiteName: "test-\(UUID().uuidString)") ?? .standard)
    model.preview(node, pcs: [PreviewModel.pc()])
    return model
}

@MainActor
@Suite("Microphone")
struct MicCenterTests {
    @MainActor final class Mic: MicSource {
        var fails = false
        private(set) var stops = 0
        private(set) var take: (@Sendable ([Float]) -> Void)?
        private var told: (@MainActor (SoundNews) -> Void)?
        func start(take: @escaping @Sendable ([Float]) -> Void, told: @escaping @MainActor (SoundNews) -> Void) throws {
            if fails { throw CocoaError(.featureUnsupported) }
            self.take = take
            self.told = told
        }
        func goOn() -> Bool { true }
        func stop() { stops += 1 }
        func say(_ news: SoundNews) { told?(news) }
    }

    @MainActor final class World {
        var asked: [String] = [], over: [String] = [], stopped: [String] = []
        var workEnded = 0
        var allows = true
    }

    let mic = Mic(), node = SoundNode(), world = World()
    let model: AppModel
    let center: MicCenter
    let pc = PreviewModel.studio

    init() {
        let world = world
        model = soundModel(node)
        center = MicCenter(mic: mic, access: { world.allows })
        center.attach(
            model, ask: { world.asked.append($0) }, askIsOver: { world.over.append($0) }, stopped: { _, why in world.stopped.append(why) },
            workEnded: { world.workEnded += 1 }
        )
    }

    @Test func nothingIsHeardBeforeAYes() async throws {
        center.requested(by: pc)
        #expect(world.asked == [pc] && node.noted.isEmpty && mic.take == nil && !center.holdsNodeAwake)
        await center.start(on: pc)
        #expect(center.phase == .live(pc: pc) && world.over.contains(pc) && center.holdsNodeAwake)
        mic.take?([Float](repeating: 0.1, count: 960))
        let packets = node.stream.packets.withLock { $0 }
        #expect(packets.map(\.kind) == [.config, .frame, .frame])
        #expect(packets.dropFirst().map(\.size) == [960, 960] && center.level > 0)
    }

    @Test func aNoIsToldToThePC() async throws {
        center.requested(by: pc)
        await center.decline("another")
        #expect(center.phase == .asked(pc: pc))
        await center.decline(pc)
        #expect(center.phase == .idle)
        try await until("told") { node.noted == ["stop \(pc)"] }
    }

    @Test func stoppedHereNotASampleMoreGoes() async {
        await center.start(on: pc)
        await center.stop()
        #expect(center.phase == .idle && node.noted == ["open", "stop \(pc)"] && mic.stops == 1 && world.workEnded == 1)
        #expect(node.stream.reasons.withLock { $0 } == [.stoppedHere])
        mic.take?([Float](repeating: 0.1, count: 960))
        #expect(node.stream.packets.withLock { $0.count } == 1, "only the format went")
    }

    @Test func oneListenerAtATime() async throws {
        await center.start(on: pc)
        center.requested(by: "another")
        #expect(center.phase == .live(pc: pc) && world.asked.isEmpty)
        try await until("told") { node.noted.last == "stop another" }
        center.stopRequested(by: "another")
        #expect(center.phase == .live(pc: pc))
        center.stopRequested(by: pc)
        #expect(center.phase == .idle)
    }

    @Test func aLostConnectionIsSaidAloud() async throws {
        await center.start(on: pc)
        model.apply([.linkChanged(id: pc, link: .offline(lastSeen: nil))])
        node.stream.answer.withLock { $0 = .closed }
        mic.take?([Float](repeating: 0.1, count: 480))
        try await until("ended") { center.pc == nil }
        #expect(center.phase == .ended(pc: pc, "The connection to Studio PC was lost."))
        #expect(world.stopped == ["The microphone is off: the connection was lost."])
    }

    @Test func aCallPausesItAndTheUserMayGoOn() async {
        await center.start(on: pc)
        mic.say(.interrupted)
        #expect(center.phase == .interrupted(pc: pc) && center.holdsNodeAwake)
        mic.say(.over(goesOn: false))
        #expect(center.phase == .interrupted(pc: pc))
        center.goOn()
        #expect(center.phase == .live(pc: pc))
        mic.say(.interrupted)
        mic.say(.over(goesOn: true))
        #expect(center.phase == .live(pc: pc))
    }

    @Test func withoutTheMicrophoneThePCStopsWaiting() async throws {
        world.allows = false
        await center.start(on: pc)
        #expect(center.phase == .ended(pc: pc, "Allow the microphone to use it on Studio PC."))
        try await until("told") { node.noted == ["stop \(pc)"] }
        world.allows = true
        mic.fails = true
        await center.start(on: pc)
        #expect(center.phase == .ended(pc: pc, "The microphone didn't start. Another app may be using it."))
        #expect(node.stream.reasons.withLock { $0 } == [.captureFailed])
    }
}

@MainActor
@Suite("PC sound here")
struct PCSpeakerTests {
    @MainActor final class Output: SpeakerOutput {
        final class Taken: Sendable { let sizes = Mutex<[Int]>([]) }
        var mayPlay = true
        private(set) var isMuted = false, isOn = false
        let taken = Taken()
        private var heard: @MainActor (SoundNews) -> Void = { _ in }
        func begin() -> Bool {
            isOn = mayPlay
            return mayPlay
        }
        func goOn() -> Bool { mayPlay }
        func mute(_ on: Bool) { isMuted = on }
        func stop() { isOn = false }
        func onNews(_ heard: @escaping @MainActor (SoundNews) -> Void) { self.heard = heard }
        var taker: @Sendable (UInt32, UInt8, Data) -> Void { { [taken] _, _, pcm in taken.sizes.withLock { $0.append(pcm.count) } } }
        let level = 0.5
        func say(_ news: SoundNews) { heard(news) }
    }

    let output = Output(), node = SoundNode()
    let model: AppModel
    let speaker: PCSpeaker
    let pc = PreviewModel.studio

    init() {
        model = soundModel(node)
        speaker = PCSpeaker(output: output)
        speaker.attach(model) {}
    }

    private func sound(from id: String, _ size: Int = 960) {
        model.bridge.onEvent(event: .pcAudioFrame(device: id, sampleRate: 48_000, channels: 2, pcm: Data(count: size)))
    }

    private func state(here: Bool) {
        let outputs = [AudioOutputDevice(id: "speakers", name: "Speakers", isDefault: true)]
            + (here ? [AudioOutputDevice(id: PCSpeaker.outputID, name: "iPhone", isDefault: false)] : [])
        guard var state = model.pc(pc)?.deckState else {
            Issue.record("no state")
            return
        }
        state.outputDevices = outputs
        model.apply([.deckState(id: pc, state: state)])
    }

    @Test func thePCIsAskedAndOnlyItsSoundPlays() async {
        sound(from: pc)
        await speaker.start(on: pc)
        #expect(speaker.phase == .playing(pc: pc) && node.noted == ["audio 201"] && output.isOn && speaker.holdsNodeAwake)
        sound(from: "another", 4)
        sound(from: pc)
        #expect(output.taken.sizes.withLock { $0 } == [960])
        await speaker.stop()
        sound(from: pc)
        #expect(speaker.phase == .idle && node.noted == ["audio 201", "audio 200"] && !output.isOn)
        #expect(output.taken.sizes.withLock { $0.count } == 1)
    }

    @Test func turnedOffAtThePCItEndsHere() async {
        await speaker.start(on: pc)
        // An old state from before it began says nothing.
        state(here: false)
        #expect(speaker.pc == pc)
        state(here: true)
        #expect(speaker.pc == pc)
        state(here: false)
        #expect(speaker.phase == .idle && !output.isOn)
    }

    @Test func withoutTheHeadphonesItWaitsForAWord() async {
        await speaker.start(on: pc)
        output.say(.unplugged)
        #expect(speaker.phase == .quiet(pc: pc) && output.isMuted && speaker.level == 0)
        speaker.quiet(false)
        #expect(speaker.phase == .playing(pc: pc) && !output.isMuted)
    }

    @Test func aCallAndAfter() async {
        await speaker.start(on: pc)
        output.say(.interrupted)
        #expect(speaker.phase == .interrupted(pc: pc))
        output.say(.over(goesOn: false))
        #expect(speaker.phase == .interrupted(pc: pc))
        speaker.quiet(false)
        #expect(speaker.phase == .playing(pc: pc))
    }

    @Test func aShortGapInTheConnectionDoesntEndIt() async throws {
        await speaker.start(on: pc)
        model.apply([.linkChanged(id: pc, link: .offline(lastSeen: nil))])
        #expect(speaker.phase == .waiting(pc: pc) && output.isOn, "iOS lets nothing begin in the background")
        model.apply([.linkChanged(id: pc, link: .online(relayed: false, usb: false, bluetooth: false, usbNetwork: false, rttMs: 4))])
        try await until("asked again") { speaker.phase == .playing(pc: pc) }
        #expect(node.noted == ["audio 201", "audio 201"])
    }

    @Test func whatStandsInTheWayIsSaid() async {
        output.mayPlay = false
        await speaker.start(on: pc)
        #expect(speaker.phase == .ended(pc: pc, "Your iPhone can't play sound now. Try again after your call.") && node.noted.isEmpty)
        output.mayPlay = true
        node.refusal.withLock { $0 = .Denied }
        await speaker.start(on: pc)
        guard case .ended(pc, let why) = speaker.phase else {
            Issue.record("it should have ended")
            return
        }
        #expect(!why.isEmpty && !output.isOn)
    }
}

@MainActor
@Suite("Recordings")
struct RecorderTests {
    @MainActor final class Source: RecorderSource {
        var fails = false
        var seconds = 0.0
        let level = 0.4
        private(set) var isOn = false
        private var told: (@MainActor (SoundNews) -> Void)?
        func start(to file: URL, told: @escaping @MainActor (SoundNews) -> Void) throws {
            if fails { throw CocoaError(.featureUnsupported) }
            try Data("part".utf8).write(to: file)
            self.told = told
            isOn = true
        }
        func pause() { isOn = false }
        func goOn() -> Bool {
            isOn = true
            return true
        }
        func stop() { isOn = false }
        func say(_ news: SoundNews) { told?(news) }
    }

    /// What `wrap` finds: "part" has sound for 12 seconds, "empty" has none, "full" can't be written.
    private static func store(_ folder: URL) -> RecordingStore {
        RecordingStore(folder: folder, wrap: { part, whole in
            switch String(decoding: try Data(contentsOf: part), as: UTF8.self) {
            case "empty": return nil
            case "full": throw CocoaError(.fileWriteOutOfSpace)
            default:
                try Data("whole".utf8).write(to: whole)
                return 12
            }
        }, measure: { _ in 7 })
    }

    let folder = FileManager.default.temporaryDirectory.appending(path: "recordings-\(UUID().uuidString)")
    let source = Source(), node = SoundNode()
    let model: AppModel
    let store: RecordingStore
    let recorder: Recorder
    let pc = PreviewModel.studio

    init() {
        model = soundModel(node)
        store = Self.store(folder)
        recorder = Recorder(source: source, store: store, access: { true })
        recorder.attach(model) {}
    }

    private var files: Set<String> { Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []) }

    @Test func namesAreTheSameInEveryLanguage() throws {
        var calendar = Calendar(identifier: .buddhist)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let date = Date(timeIntervalSince1970: 1_791_383_520)
        #expect(RecordingStore.name(at: date, calendar: calendar) { _ in false } == "Recording 2026-10-07 14.32.m4a")
        let taken: Set = ["Recording 2026-10-07 14.32.m4a", "Recording 2026-10-07 14.32 (2).m4a"]
        #expect(RecordingStore.name(at: date, calendar: calendar, isTaken: taken.contains) == "Recording 2026-10-07 14.32 (3).m4a")
    }

    @Test func fromStartToThePC() async throws {
        await recorder.start(for: pc)
        #expect(recorder.phase == .recording && source.isOn)
        source.seconds = 4.2
        recorder.mark()
        recorder.pause()
        #expect(recorder.phase == .paused && recorder.level == 0)
        source.seconds = 9
        recorder.mark("  Prices\n  ")
        recorder.goOn()
        await recorder.stop()
        #expect(recorder.phase == .idle && recorder.problem == nil)
        let item = try #require(store.items?.first)
        #expect(item.seconds == 12 && item.bytes == 5 && item.pc == pc && item.delivery == .sending)
        #expect(item.markers == [.init(atMs: 4200, label: nil), .init(atMs: 9000, label: "Prices")])
        #expect(node.markers.withLock { $0.map(\.atMs) } == [4200, 9000])
        #expect(node.noted.count == 1 && node.noted[0].hasPrefix("send \(item.file) nectarlink-rec:"))
        #expect(files == [item.file, "recordings.json"])
    }

    @Test func aRecordingFollowsItsTransfer() async throws {
        await recorder.start(for: pc)
        await recorder.stop()
        var transfer = try #require(PreviewModel.transfers.first)
        transfer.id = try #require(store.items?.first?.transfer)
        for (status, delivery) in [
            (TransferStatus.running, Recording.Delivery.sending), (.waiting, .waiting), (.failed(reason: "denied"), .denied),
            (.failed(reason: "other"), .failed), (.done(saved: []), .sent),
        ] {
            transfer.status = status
            model.apply([.transfer(transfer: transfer)])
            #expect(store.items?.first?.delivery == delivery)
        }
    }

    @Test func whatThePCMissedGoesWhenItsBackAndOnlyOnce() async throws {
        node.refusal.withLock { $0 = .Offline }
        model.apply([.linkChanged(id: pc, link: .offline(lastSeen: nil))])
        await recorder.start(for: pc)
        await recorder.stop()
        #expect(store.items?.first?.delivery == .waiting && store.items?.first?.transfer == nil)
        node.refusal.withLock { $0 = nil }
        model.apply([.linkChanged(id: pc, link: .online(relayed: false, usb: false, bluetooth: false, usbNetwork: false, rttMs: 4))])
        try await until("sent") { store.items?.first?.transfer != nil }
        #expect(node.noted.count == 2)
        // It's in the core's own queue now, and goes from there.
        var item = try #require(PreviewScreens.waiting.first)
        item.id = try #require(store.items?.first?.transfer)
        node.queue.withLock { [item] in $0 = [item] }
        await recorder.sendWaiting(to: pc)
        await recorder.sendWaiting(to: "another")
        #expect(node.noted.count == 2)
    }

    @Test func aCallPausesIt() async {
        await recorder.start(for: pc)
        source.say(.interrupted)
        #expect(recorder.phase == .interrupted)
        source.say(.over(goesOn: false))
        #expect(recorder.phase == .interrupted)
        recorder.goOn()
        #expect(recorder.phase == .recording)
    }

    @Test func whatGoesWrongIsSaidAndLeavesNothingBehind() async {
        source.fails = true
        await recorder.start(for: pc)
        #expect(recorder.problem == "The microphone isn't available. Another app may be using it." && files.subtracting(["recordings.json"]).isEmpty)
        let refused = Recorder(source: Source(), store: store, access: { false })
        await refused.start(for: pc)
        #expect(refused.problem == "Allow the microphone to record." && refused.phase == .idle)
    }

    /// iOS closed the app in the middle, or the iPhone was full: nothing recorded is lost.
    @Test func whatWasCutOffIsFinishedAtTheNextStart() async throws {
        let (cut, part) = try store.begin(for: pc)
        try Data("part".utf8).write(to: part)
        store.note(cut, pc: pc, markers: [.init(atMs: 1, label: "Here")])
        let (none, empty) = try store.begin(at: .distantPast, for: nil)
        try Data("empty".utf8).write(to: empty)
        let (full, big) = try store.begin(at: .now.addingTimeInterval(7200), for: nil)
        try Data("full".utf8).write(to: big)
        try Data("whole".utf8).write(to: folder.appending(path: "Recording 2020-01-01 10.00.m4a"))

        let next = Self.store(folder)
        await next.open()
        let items = try #require(next.items)
        #expect(Set(items.map(\.file)) == [cut, "Recording 2020-01-01 10.00.m4a"])
        let saved = try #require(items.first { $0.file == cut })
        #expect(saved.pc == pc && saved.seconds == 12 && saved.markers == [.init(atMs: 1, label: "Here")])
        #expect(files.contains(full + ".part.aac") && !files.contains(none + ".part.aac"))
        // The room is there again.
        try Data("part".utf8).write(to: big)
        let later = Self.store(folder)
        await later.open()
        #expect(later.items?.count == 3)
    }

    @Test func deletedCanComeBackForAMoment() async throws {
        await recorder.start(for: pc)
        await recorder.stop()
        let item = try #require(store.items?.first)
        let gone = try #require(store.delete(item.id))
        #expect(store.items?.isEmpty == true && !files.contains(item.file))
        store.restore(gone)
        #expect(store.items == [item] && files.contains(item.file))
        _ = store.delete(item.id)
        store.purge(gone)
        #expect(files == ["recordings.json"])
        // Closed before the moment was over: gone all the same.
        try Data("whole".utf8).write(to: folder.appending(path: "x.m4a.gone"))
        let next = Self.store(folder)
        await next.open()
        #expect(next.items?.isEmpty == true && files == ["recordings.json"])
    }
}
