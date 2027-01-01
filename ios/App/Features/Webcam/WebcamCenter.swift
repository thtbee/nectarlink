// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import NectarlinkCore
import Observation
import os

/// What a PC asked for: this iPhone's camera, and how.
struct WebcamRequest: Equatable, Sendable {
    var pc: String
    var choice = WebcamChoice()

    init(pc: String, choice: WebcamChoice = WebcamChoice()) {
        self.pc = pc
        self.choice = choice
    }

    init(pc: String, _ options: WebcamOptions) {
        self.init(pc: pc, choice: WebcamChoice(
            camera: options.camera, width: Int(options.width), height: Int(options.height), fps: Int(options.fps)
        ))
    }
}

/// This iPhone's camera as a PC's webcam. Nothing is sent before the user said yes here, one
/// PC at a time, and iOS lets it go on only while NectarLink is open.
@MainActor
@Observable
final class WebcamCenter {
    static let shared: WebcamCenter = {
        #if DEBUG
        if let made = WebcamPreview.center() { return made }
        #endif
        return WebcamCenter(camera: SystemWebcamCamera())
    }()

    enum Phase: Equatable, Sendable {
        case idle
        /// A PC would like to have the camera.
        case asked(WebcamRequest)
        case starting(pc: String)
        case live(pc: String)
        /// On its way still, but no picture comes just now.
        case paused(pc: String, WebcamNews.Pause)
        /// It ended or didn't start, and why, when that's worth a word.
        case ended(pc: String, String)
    }

    private(set) var phase: Phase = .idle
    /// What the user would like. What's sent can be less: `ability`, `heat`.
    private(set) var choice: WebcamChoice
    private(set) var ability: WebcamAbility?
    private(set) var zoom = 1.0
    private(set) var torchIsOn = false
    private(set) var heat = WebcamHeat.cool

    /// The PC whose webcam this is now.
    var pc: String? {
        switch phase {
        case .starting(let pc), .live(let pc), .paused(let pc, _): pc
        case .idle, .asked, .ended: nil
        }
    }

    var session: AVCaptureSession? { camera.session }
    /// Whether the core has to stay awake although the app isn't on screen.
    var holdsNodeAwake: Bool { pc != nil }

    /// How long the user has to answer a PC. It waits a little longer itself.
    static let answerTime = Duration.seconds(120)
    /// Looking something up in another app doesn't end a call's picture. iOS stops an app that
    /// left the screen after half a minute, so it's over in time before that.
    static let awayTime = Duration.seconds(12)

    @ObservationIgnored private let camera: any WebcamCamera
    @ObservationIgnored private let access: @MainActor () async -> Bool
    @ObservationIgnored private let warmth: @MainActor () -> WebcamHeat
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let time = BackgroundTime()
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var ask: @MainActor (WebcamRequest) -> Void = { _ in }
    @ObservationIgnored private var askIsOver: @MainActor (String) -> Void = { _ in }
    @ObservationIgnored private var stream: MirrorStream?
    @ObservationIgnored private var pipeline: WebcamPipeline?
    @ObservationIgnored private var waiting: Task<Void, Never>?
    @ObservationIgnored private var leaving: Task<Void, Never>?
    @ObservationIgnored private var feeling: Task<Void, Never>?
    @ObservationIgnored private var changing: Task<Void, Never>?
    @ObservationIgnored private var cooling = WebcamCooling()
    @ObservationIgnored private var cameraHeat = WebcamHeat.cool
    /// Goes up with every start, so what an earlier one still says isn't taken for this one.
    @ObservationIgnored private var round = 0
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "webcam")

    private static let sideKey = "webcam.side", sizeKey = "webcam.size"

    init(
        camera: any WebcamCamera, defaults: UserDefaults = .standard,
        access: @escaping @MainActor () async -> Bool = WebcamCenter.askForCamera,
        warmth: @escaping @MainActor () -> WebcamHeat = { WebcamHeat(ProcessInfo.processInfo.thermalState) }
    ) {
        self.camera = camera
        self.access = access
        self.warmth = warmth
        self.defaults = defaults
        choice = WebcamChoice(
            side: defaults.string(forKey: Self.sideKey).flatMap(WebcamChoice.Side.init(rawValue:)) ?? .back,
            size: WebcamChoice.Size(rawValue: defaults.integer(forKey: Self.sizeKey)) ?? .p1080
        )
    }

    static func askForCamera() async -> Bool {
        let access = CameraAccess()
        await access.ask()
        return access.state == .allowed
    }

    /// The user said no to the camera, now or once: only Settings can change it.
    private(set) var isRefused = false

    /// `ask` puts a PC's question where the user sees it and `askIsOver` takes it away again;
    /// `workEnded` lets the core sleep.
    func attach(
        _ model: AppModel, ask: @escaping @MainActor (WebcamRequest) -> Void, askIsOver: @escaping @MainActor (String) -> Void,
        workEnded: @escaping @MainActor () -> Void
    ) {
        self.model = model
        self.ask = ask
        self.askIsOver = askIsOver
        self.workEnded = workEnded
    }

    // MARK: From here

    /// Starts for a PC: from this screen, or as the answer to what it asked.
    func start(on pc: String) async {
        switch phase {
        case .starting, .live, .paused: return
        case .asked(let request):
            closeQuestion(request.pc)
            if request.pc == pc {
                choice = request.choice
                remember()
            } else {
                // The other PC goes without. It isn't left waiting.
                tell(request.pc)
            }
        case .idle, .ended: break
        }
        round += 1
        let round = round
        phase = .starting(pc: pc)
        isRefused = false
        guard await access() else {
            guard round == self.round else { return }
            isRefused = true
            tell(pc)
            return end(pc, String(localized: "webcam.no_access", defaultValue: "Allow the camera to use this iPhone as a webcam."))
        }
        // Stopped while iOS asked.
        guard round == self.round else { return }
        do {
            guard let model else { throw AppModel.NotRunning(status: .idle) }
            let stream = try await model.attempt { try await $0.webcamOpen(pcId: pc) }
            guard round == self.round else { return stream.end() }
            self.stream = stream
            let codecs = (try? await model.attempt { try $0.webcamCodecs(pcId: pc) }) ?? []
            cooling = WebcamCooling(heat: warmth())
            heat = cooling.heat
            cameraHeat = .cool
            let eased = heat.eased(choice)
            let pipeline = WebcamPipeline(
                stream: stream, codec: codecs.contains("h265") ? .h265 : .h264, setting: .init(choice: eased, largest: .p1080),
                began: { [weak self] in Task { @MainActor in self?.began(round) } },
                over: { [weak self] how in Task { @MainActor in await self?.broke(how, round) } }
            )
            self.pipeline = pipeline
            let ability = try await camera.start(eased, into: pipeline) { [weak self] in self?.heard($0, round) }
            guard round == self.round else { return }
            took(ability, isNew: true)
            keepFeeling(round)
        } catch {
            guard round == self.round else { return }
            Self.log.error("the webcam didn't start: \((error as NSError).code, privacy: .public)")
            tell(pc)
            await finish(.captureFailed)
            end(pc, words(for: error, pc))
        }
    }

    /// The user stopped it, or said no.
    func stop() async {
        switch phase {
        case .idle, .ended: phase = .idle
        case .asked(let request):
            tell(request.pc)
            end(request.pc, nil)
        case .starting(let pc), .live(let pc), .paused(let pc, _):
            tell(pc)
            await finish(.stoppedHere)
            end(pc, nil)
        }
    }

    /// No, from the banner over another screen.
    func decline(_ pc: String) async {
        if case .asked(let request) = phase, request.pc == pc { await stop() }
    }

    func turn(to side: WebcamChoice.Side) {
        guard side != choice.side else { return }
        choice.side = side
        remember()
        apply()
    }

    func resize(to size: WebcamChoice.Size) {
        guard size != choice.size else { return }
        choice.size = size
        remember()
        apply()
    }

    func zoom(to new: Double) {
        guard let ability else { return }
        zoom = ability.zoom.within(new)
        camera.zoom(to: zoom)
    }

    func torch(_ on: Bool) {
        guard ability?.hasTorch == true else { return }
        camera.torch(on)
    }

    // MARK: From the PC

    func requested(_ request: WebcamRequest) {
        switch phase {
        case .starting(let pc) where pc == request.pc, .live(let pc) where pc == request.pc, .paused(let pc, _) where pc == request.pc:
            // It was allowed already: another camera or size of the same.
            guard choice != request.choice else { return }
            choice = request.choice
            remember()
            apply()
        case .starting, .live, .paused:
            // Whoever has the camera keeps it.
            tell(request.pc)
        case .asked(let old) where old.pc != request.pc:
            tell(old.pc)
            closeQuestion(old.pc)
            question(request)
        case .idle, .asked, .ended:
            question(request)
        }
    }

    /// The PC doesn't want it any more.
    func stopRequested(by pc: String) async {
        switch phase {
        case .asked(let request) where request.pc == pc: end(pc, nil)
        case .starting(let now) where now == pc, .live(let now) where now == pc, .paused(let now, _) where now == pc:
            await finish(.stoppedByViewer)
            end(pc, nil)
        default: break
        }
    }

    /// The PC keeps the phone that's its webcam already. Its stop can come before this.
    func otherPhoneIsOn(_ pc: String) async {
        let why = String(localized: "webcam.other_phone", defaultValue: "Another phone is the webcam on \(name(pc)). You can switch there.")
        switch phase {
        case .starting(let now) where now == pc, .live(let now) where now == pc, .paused(let now, _) where now == pc:
            phase = .ended(pc: pc, why)
            await finish(.stoppedByViewer)
            end(pc, why)
        case .idle: phase = .ended(pc: pc, why)
        case .ended(let now, _) where now == pc: phase = .ended(pc: pc, why)
        default: break
        }
    }

    func wholePictureRequested(by pc: String) {
        guard pc == self.pc else { return }
        pipeline?.requestWhole()
    }

    // MARK: From iOS

    /// The app left the screen: iOS turns the camera off then.
    func left() {
        guard let pc, leaving == nil else { return }
        time.begin()
        leaving = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.awayTime)) != nil, let self, self.pc == pc else { return }
            await self.tellAndWait(pc)
            await self.finish(.captureEnded)
            self.end(pc, String(localized: "webcam.was_away", defaultValue: "The webcam stopped because NectarLink wasn't open. Start it again to go on."))
        }
    }

    func cameBack() {
        leaving?.cancel()
        leaving = nil
        time.end()
    }

    private func heard(_ news: WebcamNews, _ round: Int) {
        guard round == self.round, let pc else { return }
        switch news {
        case .paused(let why):
            torchIsOn = false
            phase = .paused(pc: pc, why)
        case .resumed:
            guard case .paused = phase else { return }
            phase = .live(pc: pc)
            pipeline?.requestWhole()
        case .torch(let isOn): torchIsOn = isOn
        case .heat(let new):
            cameraHeat = new
            feel()
        case .failed: Task { await broke(.failed, round) }
        }
    }

    // MARK: Heat

    /// iOS says when it gets warmer. That it stayed cooler for a while, only time tells.
    private func keepFeeling(_ round: Int) {
        feeling?.cancel()
        feeling = Task { [weak self] in
            while (try? await Task.sleep(for: .seconds(10))) != nil {
                guard let self, round == self.round, self.pc != nil else { return }
                self.feel()
            }
        }
    }

    func feel(at now: ContinuousClock.Instant = .now) {
        guard pc != nil, cooling.felt(max(warmth(), cameraHeat), at: now) else { return }
        heat = cooling.heat
        Self.log.notice("heat \(self.heat.rawValue, privacy: .public): what's sent changes")
        apply()
    }

    // MARK: Inside

    private func question(_ request: WebcamRequest) {
        waiting?.cancel()
        phase = .asked(request)
        ask(request)
        waiting = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.answerTime)) != nil, let self, self.phase == .asked(request) else { return }
            self.tell(request.pc)
            self.end(request.pc, nil)
        }
    }

    private func closeQuestion(_ pc: String) {
        waiting?.cancel()
        waiting = nil
        askIsOver(pc)
    }

    /// What's chosen, on the running camera: one change after the other, the last one counts.
    private func apply() {
        guard pc != nil, pipeline != nil else { return }
        let round = round, before = changing
        changing = Task { [weak self] in
            await before?.value
            guard let self, round == self.round, let pipeline = self.pipeline else { return }
            let eased = self.heat.eased(self.choice)
            do {
                let side = self.ability?.choice.side
                let ability = try await self.camera.change(eased)
                guard round == self.round else { return }
                pipeline.change(.init(choice: ability.choice, largest: ability.largest))
                self.took(ability, isNew: side != ability.choice.side)
            } catch {
                guard round == self.round else { return }
                Self.log.error("the camera doesn't change: \((error as NSError).code, privacy: .public)")
                // The old picture goes on, so what's shown as chosen goes back to it.
                if let ability = self.ability { self.choice.side = ability.choice.side }
            }
        }
    }

    private func took(_ ability: WebcamAbility, isNew: Bool) {
        self.ability = ability
        if isNew { zoom = ability.zoom.within(1) }
        choice.side = ability.choice.side
        pipeline?.change(.init(choice: ability.choice, largest: ability.largest))
    }

    private func began(_ round: Int) {
        guard round == self.round, case .starting(let pc) = phase else { return }
        phase = .live(pc: pc)
    }

    private func broke(_ how: WebcamPipeline.End, _ round: Int) async {
        guard round == self.round, let pc else { return }
        switch how {
        case .closed:
            await finish(.stoppedByViewer)
            // Closed on the PC there's nothing to say. A lost connection is another matter.
            let isThere = model?.pc(pc)?.isConnected == true
            end(pc, isThere ? nil : String(localized: "webcam.lost", defaultValue: "The connection to \(name(pc)) was lost."))
        case .failed:
            tell(pc)
            await finish(.captureFailed)
            end(pc, Self.failed)
        }
    }

    private static var failed: String { String(localized: "webcam.failed", defaultValue: "The camera didn't start. Try again.") }

    private func words(for error: any Error, _ pc: String) -> String {
        if error is NectarlinkError || error is AppModel.NotRunning { return model?.message(for: error, pc: pc) ?? "" }
        return Self.failed
    }

    /// Ends the camera and closes the stream, with the reason for the log.
    private func finish(_ reason: MirrorEndReason) async {
        round += 1
        let pipeline = pipeline, stream = stream
        self.pipeline = nil
        self.stream = nil
        feeling?.cancel()
        await camera.stop()
        pipeline?.stop()
        stream?.endBecause(reason: reason)
    }

    private func end(_ pc: String, _ why: String?) {
        closeQuestion(pc)
        ability = nil
        torchIsOn = false
        heat = .cool
        zoom = 1
        phase = if let why, !why.isEmpty { .ended(pc: pc, why) } else { .idle }
        leaving?.cancel()
        leaving = nil
        workEnded()
        // The core asks iOS for its own time to say goodbye, a moment after this.
        Task { [time] in
            try? await Task.sleep(for: .seconds(1))
            time.end()
        }
    }

    /// Tells the PC that there's no picture coming, or no more of it.
    private func tell(_ pc: String) {
        Task { await tellAndWait(pc) }
    }

    private func tellAndWait(_ pc: String) async {
        _ = try? await model?.attempt { try await $0.webcamStop(pcId: pc) }
    }

    private func name(_ pc: String) -> String {
        model?.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
    }

    private func remember() {
        defaults.set(choice.side.rawValue, forKey: Self.sideKey)
        defaults.set(choice.size.rawValue, forKey: Self.sizeKey)
    }
}
