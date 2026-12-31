// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

@Suite("Webcam choices")
struct WebcamChoiceTests {
    @Test func aPCsRequestBecomesSomethingACameraHas() {
        #expect(WebcamChoice(camera: "front", width: 1920, height: 1080, fps: 30) == WebcamChoice(side: .front, size: .p1080, fps: 30))
        // Either side first, and never more than was asked for.
        #expect(WebcamChoice(camera: "back", width: 1080, height: 1920, fps: 60) == WebcamChoice(side: .back, size: .p1080, fps: 60))
        #expect(WebcamChoice(camera: "other", width: 2560, height: 1440, fps: 30) == WebcamChoice(side: .back, size: .p1080, fps: 30))
        // From a newer PC, or a broken one.
        #expect(WebcamChoice(camera: "back", width: 7680, height: 4320, fps: 240) == WebcamChoice(side: .back, size: .p2160, fps: 60))
        #expect(WebcamChoice(camera: "back", width: 0, height: 0, fps: 0) == WebcamChoice(side: .back, size: .p720, fps: 15))
        #expect(WebcamChoice.Size.allCases.map(\.width) == [1280, 1920, 3840])
    }

    @Test func aWarmIPhoneSendsLessAndNeverMore() {
        let most = WebcamChoice(size: .p2160, fps: 60), least = WebcamChoice(size: .p720, fps: 15)
        #expect(WebcamHeat.cool.eased(most) == most)
        #expect(WebcamHeat.warm.eased(most) == WebcamChoice(size: .p1080, fps: 24))
        #expect(WebcamHeat.hot.eased(most) == least)
        for heat in [WebcamHeat.cool, .warm, .hot] { #expect(heat.eased(least) == least) }
    }

    @Test func itEasesAtOnceAndGoesBackSlowly() {
        var cooling = WebcamCooling()
        let now = ContinuousClock.now
        func feel(_ heat: WebcamHeat, _ seconds: Int) -> Bool { cooling.felt(heat, at: now + .seconds(seconds)) }
        // Warm again in between: the wait for cooler starts over.
        let steps: [(WebcamHeat, Int, changes: Bool)] = [
            (.warm, 0, true), (.warm, 5, false), (.cool, 10, false), (.warm, 100, false), (.cool, 110, false), (.cool, 280, false),
            (.cool, 291, true), (.hot, 292, true),
        ]
        for (heat, second, changes) in steps {
            let changed = feel(heat, second)
            #expect(changed == changes, "\(heat) after \(second) s")
            #expect(cooling.heat == (second < 291 ? .warm : heat))
        }
    }

    @Test func thePictureSitsWholeInTheFrame() {
        #expect(WebcamFrame(size: .p1080, sourceWidth: 1920, sourceHeight: 1080).isFilled)
        #expect(WebcamFrame(size: .p1080, sourceWidth: 1280, sourceHeight: 720).isFilled)
        for size in WebcamChoice.Size.allCases {
            let upright = WebcamFrame(size: size, sourceWidth: size.height, sourceHeight: size.width)
            let box = upright.picture
            #expect(!upright.isFilled)
            #expect(Int(box.height) == size.height && box.minY == 0)
            for edge in [box.minX, box.width] { #expect(Int(edge) % 2 == 0) }
            #expect(box.maxX <= Double(size.width) && abs(box.midX - Double(size.width) / 2) <= 2)
            #expect(abs(box.width / box.height - 9 / 16) < 0.01)
        }
        #expect(WebcamFrame(size: .p720, sourceWidth: 0, sourceHeight: 0).isFilled)
    }

    @Test func zoomCountsFromTheMainCamera() {
        // Three lenses: iOS counts from the widest, people from the main one.
        let three = WebcamZoom(least: 1, most: 123, multiplier: 0.5)
        #expect(three.least == 0.5 && three.most == 10)
        #expect(three.factor(for: 1) == 2 && three.factor(for: 0.5) == 1 && three.factor(for: 99) == 20)
        #expect(three.steps == [0.5, 1, 2, 4])
        let one = WebcamZoom(least: 1, most: 3, multiplier: 1)
        #expect(one.steps == [1, 2] && one.factor(for: 2) == 2)
        #expect(!WebcamZoom().canZoom)
        #expect(WebcamZoom(least: 1, most: 5, multiplier: 0).factor(for: 1) == 1)
    }

    @Test func theCoolestFormatThatFits() throws {
        func format(_ index: Int, _ height: Int, _ fps: Double, plain: Bool = true, binned: Bool = false) -> WebcamFormat {
            WebcamFormat(index: index, width: height * 16 / 9, height: height, mostFPS: fps, isPlain: plain, isBinned: binned)
        }
        let formats = [
            format(0, 720, 60), format(1, 1080, 30, plain: false), format(2, 1080, 30, binned: true), format(3, 1080, 30), format(4, 1080, 60),
            format(5, 1080, 240), WebcamFormat(index: 6, width: 1440, height: 1080, mostFPS: 60, isPlain: true, isBinned: false),
        ]
        #expect(WebcamFormat.best(for: WebcamChoice(size: .p1080, fps: 30), from: formats)?.index == 3)
        #expect(WebcamFormat.best(for: WebcamChoice(size: .p1080, fps: 60), from: formats)?.index == 4)
        // Too slow is better than nothing. The size isn't given up for the rate.
        #expect(WebcamFormat.best(for: WebcamChoice(size: .p720, fps: 90), from: formats)?.index == 0)
        #expect(WebcamFormat.best(for: WebcamChoice(size: .p2160), from: formats) == nil)
        #expect(WebcamFormat.largest(of: formats) == .p1080)
        #expect(WebcamFormat.largest(of: []) == .p720)
    }
}

/// A camera that isn't one: it starts or not, and says what a test wants it to.
@MainActor
final class FakeCamera: WebcamCamera {
    enum Failure: Error { case broken }

    let session: AVCaptureSession? = nil
    var fails = false
    var largestInFront = WebcamChoice.Size.p1080
    private(set) var started: [WebcamChoice] = []
    private(set) var changed: [WebcamChoice] = []
    private(set) var zooms: [Double] = []
    private(set) var stops = 0
    private(set) var pipeline: WebcamPipeline?
    private var told: (@MainActor (WebcamNews) -> Void)?

    private func ability(_ choice: WebcamChoice) -> WebcamAbility {
        var given = choice
        let largest = choice.side == .front ? largestInFront : .p2160
        given.size = min(choice.size, largest)
        return WebcamAbility(choice: given, largest: largest, zoom: WebcamZoom(least: 1, most: 20, multiplier: 0.5), hasTorch: choice.side == .back)
    }

    func start(_ choice: WebcamChoice, into pipeline: WebcamPipeline, told: @escaping @MainActor (WebcamNews) -> Void) async throws -> WebcamAbility {
        if fails { throw Failure.broken }
        started.append(choice)
        self.pipeline = pipeline
        self.told = told
        return ability(choice)
    }

    func change(_ choice: WebcamChoice) async throws -> WebcamAbility {
        changed.append(choice)
        return ability(choice)
    }

    func zoom(to zoom: Double) { zooms.append(zoom) }
    func torch(_ on: Bool) { told?(.torch(on)) }
    func stop() async { stops += 1 }
    func say(_ news: WebcamNews) { told?(news) }
}

/// The core's stream of a webcam, writing down why it was closed.
final class WebcamStream: MirrorStream, @unchecked Sendable {
    let reasons = Mutex<[MirrorEndReason]>([])
    let kinds = Mutex<[VideoPacketKind]>([])
    let answer = Mutex<MirrorSendResult>(.queued)

    convenience init() { self.init(noHandle: .init()) }
    override func send(kind: VideoPacketKind, timeUs: UInt64, data: Data) -> MirrorSendResult {
        kinds.withLock { $0.append(kind) }
        return answer.withLock { $0 }
    }
    override func end() { reasons.withLock { $0.append(.stopped) } }
    override func endBecause(reason: MirrorEndReason) { reasons.withLock { $0.append(reason) } }
}

final class WebcamNode: NectarlinkNode, @unchecked Sendable {
    let stream = WebcamStream()
    let calls = Mutex<[String]>([])
    let refusal = Mutex<NectarlinkError?>(nil)

    convenience init() { self.init(noHandle: .init()) }
    var noted: [String] { calls.withLock { $0 } }

    override func webcamOpen(pcId: String) async throws -> MirrorStream {
        calls.withLock { $0.append("open \(pcId)") }
        if let refusal = refusal.withLock({ $0 }) { throw refusal }
        return stream
    }
    override func webcamCodecs(pcId: String) throws -> [String] { ["h264"] }
    override func webcamStop(pcId: String) async throws { calls.withLock { $0.append("stop \(pcId)") } }
}

@MainActor
@Suite("Webcam")
struct WebcamCenterTests {
    @MainActor final class World {
        var asked: [String] = []
        var over: [String] = []
        var workEnded = 0
        var allows = true
        var heat = WebcamHeat.cool
    }

    let camera = FakeCamera()
    let node = WebcamNode()
    let model: AppModel
    let world = World()
    let center: WebcamCenter
    let pc = PreviewModel.studio

    init() {
        let world = world
        let model = AppModel(defaults: UserDefaults(suiteName: "test-\(UUID().uuidString)") ?? .standard)
        self.model = model
        center = WebcamCenter(camera: camera, defaults: model.defaults, access: { world.allows }, warmth: { world.heat })
        model.preview(node, pcs: [PreviewModel.pc()])
        center.attach(model, ask: { world.asked.append($0.pc) }, askIsOver: { world.over.append($0) }, workEnded: { world.workEnded += 1 })
    }

    func until(_ what: String, _ done: @MainActor () -> Bool) async throws {
        for _ in 0..<300 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out: \(what)")
    }

    @Test func nothingIsSentBeforeAYes() async throws {
        center.requested(WebcamRequest(pc: pc, choice: WebcamChoice(side: .front, size: .p720)))
        #expect(world.asked == [pc])
        #expect(camera.started.isEmpty && node.noted.isEmpty && !center.holdsNodeAwake)
        await center.start(on: pc)
        #expect(camera.started == [WebcamChoice(side: .front, size: .p720)])
        #expect(node.noted == ["open \(pc)"])
        #expect(world.over.contains(pc), "the question is taken away")
        #expect(center.pc == pc && center.holdsNodeAwake)
    }

    @Test func aNoIsToldToThePC() async throws {
        center.requested(WebcamRequest(pc: pc))
        await center.decline("another")
        #expect(center.phase == .asked(WebcamRequest(pc: pc)))
        await center.decline(pc)
        #expect(center.phase == .idle)
        try await until("told") { node.noted == ["stop \(pc)"] }
        #expect(camera.started.isEmpty)
    }

    @Test func thePCGaveUpAsking() async {
        center.requested(WebcamRequest(pc: pc))
        await center.stopRequested(by: "another")
        #expect(center.phase != .idle)
        await center.stopRequested(by: pc)
        #expect(center.phase == .idle && world.over == [pc] && node.noted.isEmpty)
    }

    @Test func whoeverHasTheCameraKeepsIt() async throws {
        await center.start(on: pc)
        center.requested(WebcamRequest(pc: "another"))
        try await until("told") { node.noted == ["open \(pc)", "stop another"] }
        #expect(center.pc == pc && world.asked.isEmpty)
        await center.start(on: "another")
        #expect(center.pc == pc && camera.started.count == 1)
    }

    @Test func aSecondQuestionReplacesTheFirst() async throws {
        center.requested(WebcamRequest(pc: "another"))
        center.requested(WebcamRequest(pc: pc))
        #expect(center.phase == .asked(WebcamRequest(pc: pc)))
        try await until("told") { node.noted == ["stop another"] }
    }

    @Test func aRunningOneChangesWithoutAsking() async throws {
        await center.start(on: pc)
        center.requested(WebcamRequest(pc: pc, choice: WebcamChoice(side: .front, size: .p2160)))
        try await until("changed") { center.ability?.choice.side == .front }
        #expect(world.asked.isEmpty)
        #expect(camera.changed == [WebcamChoice(side: .front, size: .p2160)])
        #expect(center.ability?.choice.size == .p1080, "as large as this camera goes")
        #expect(center.choice.size == .p2160, "what was chosen stays chosen")
        // The same again is nothing new.
        center.requested(WebcamRequest(pc: pc, choice: WebcamChoice(side: .front, size: .p2160)))
        try await Task.sleep(for: .milliseconds(30))
        #expect(camera.changed.count == 1)
    }

    @Test func whatWasChosenIsKept() async {
        center.turn(to: .front)
        center.resize(to: .p720)
        let next = WebcamCenter(camera: camera, defaults: model.defaults, access: { true })
        #expect(next.choice == WebcamChoice(side: .front, size: .p720))
    }

    @Test func stoppedHereEndsItOnce() async throws {
        await center.start(on: pc)
        await center.stop()
        #expect(center.phase == .idle && center.ability == nil && !center.holdsNodeAwake)
        #expect(camera.stops == 1 && world.workEnded == 1)
        #expect(node.stream.reasons.withLock { $0 } == [.stoppedHere])
        try await until("told") { node.noted.last == "stop \(pc)" }
        // What the old one still says is no news.
        camera.say(.failed)
        camera.say(.paused(.taken))
        try await Task.sleep(for: .milliseconds(30))
        #expect(center.phase == .idle)
    }

    @Test func stoppedOnThePCEndsItWithoutAWordBack() async {
        await center.start(on: pc)
        await center.stopRequested(by: pc)
        #expect(center.phase == .idle && node.noted == ["open \(pc)"])
        #expect(node.stream.reasons.withLock { $0 } == [.stoppedByViewer])
    }

    @Test func anotherPhoneIsTheWebcamAlready() async {
        let why = "Another phone is the webcam on Studio PC. You can switch there."
        await center.start(on: pc)
        await center.otherPhoneIsOn("another")
        #expect(center.pc == pc)
        await center.otherPhoneIsOn(pc)
        #expect(center.phase == .ended(pc: pc, why) && center.pc == nil)
        // The PC's stop comes as well, before or after.
        await center.stopRequested(by: pc)
        #expect(center.phase == .ended(pc: pc, why))
        await center.start(on: pc)
        await center.stopRequested(by: pc)
        await center.otherPhoneIsOn(pc)
        #expect(center.phase == .ended(pc: pc, why))
    }

    @Test func withoutTheCameraItSaysSoAndThePCStopsWaiting() async throws {
        world.allows = false
        await center.start(on: pc)
        #expect(center.phase == .ended(pc: pc, "Allow the camera to use this iPhone as a webcam.") && center.isRefused)
        try await until("told") { node.noted == ["stop \(pc)"] }
    }

    @Test func aCameraThatDoesntStartSaysSo() async throws {
        camera.fails = true
        await center.start(on: pc)
        #expect(center.phase == .ended(pc: pc, "The camera didn't start. Try again."))
        #expect(node.stream.reasons.withLock { $0 } == [.captureFailed])
        try await until("told") { node.noted.last == "stop \(pc)" }
    }

    @Test func aPCThatRefusesSaysSo() async {
        node.refusal.withLock { $0 = .Denied }
        await center.start(on: pc)
        guard case .ended(pc, let why) = center.phase else {
            Issue.record("it should have ended")
            return
        }
        #expect(!why.isEmpty && camera.started.isEmpty)
    }

    @Test func aCallInAnotherAppPausesIt() async {
        await center.start(on: pc)
        camera.say(.paused(.taken))
        #expect(center.phase == .paused(pc: pc, .taken) && center.holdsNodeAwake)
        camera.say(.resumed)
        #expect(center.phase == .live(pc: pc))
    }

    @Test func comingBackInTimeGoesOn() async throws {
        await center.start(on: pc)
        center.left()
        camera.say(.paused(.away))
        center.cameBack()
        camera.say(.resumed)
        #expect(center.phase == .live(pc: pc) && camera.stops == 0)
    }

    @Test func heatMakesThePictureSimplerAndCoolingBringsItBack() async throws {
        await center.start(on: pc)
        let now = ContinuousClock.now
        world.heat = .hot
        center.feel(at: now)
        try await until("eased") { camera.changed.last == WebcamChoice(size: .p720, fps: 15) }
        world.heat = .cool
        center.feel(at: now + .seconds(10))
        #expect(center.heat == .hot)
        center.feel(at: now + .seconds(200))
        try await until("back") { camera.changed.last == WebcamChoice(size: .p1080, fps: 30) }
        // The camera itself can be the warm part.
        camera.say(.heat(.warm))
        #expect(center.heat == .warm)
    }

    @Test func zoomAndLightBelongToTheCameraInUse() async throws {
        center.zoom(to: 3)
        center.torch(true)
        #expect(camera.zooms.isEmpty && !center.torchIsOn)
        await center.start(on: pc)
        center.zoom(to: 99)
        center.torch(true)
        #expect(camera.zooms == [10] && center.zoom == 10 && center.torchIsOn)
        center.turn(to: .front)
        try await until("turned") { center.ability?.choice.side == .front }
        #expect(center.zoom == 1)
        center.torch(false)
        #expect(center.torchIsOn, "the front camera has no light to turn")
    }
}
