// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Observation
import UIKit
import os

/// This iPhone's screen on a PC. Either side can ask, and every time the user picks the
/// screen in Apple's own window before anything is sent. Nothing starts again by itself.
@MainActor
@Observable
final class MirrorCenter {
    static let shared: MirrorCenter = {
        #if DEBUG
        if let made = MirrorPreview.center() { return made }
        #endif
        return MirrorCenter()
    }()

    enum Phase: Equatable, Sendable {
        case idle
        /// "Show my screen" was tapped here, and the PC hasn't answered yet.
        case asking(pc: String)
        /// A PC would like to see the screen.
        case asked(MirrorRequest)
        /// Apple's window is open, or the first picture is on its way.
        case starting(MirrorRequest)
        case showing(pc: String, since: Date)
        /// It ended or didn't start, and why, when that's worth a word.
        case ended(pc: String, String)
    }

    private(set) var phase: Phase = .idle

    /// Whether the core has to stay awake although the app isn't on screen.
    var holdsNodeAwake: Bool {
        switch phase {
        case .starting, .showing: true
        case .idle, .asking, .asked, .ended: false
        }
    }

    /// Whether this iPhone can show its screen: iOS 27 and later, where it's allowed.
    var isAvailable: Bool { source.isAvailable }

    /// How long a tap here counts as the user's yes, once the PC answers.
    static let answerTime = Duration.seconds(15)

    @ObservationIgnored private let source: any ScreenSource
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var openScreen: @MainActor (String) -> Void = { _ in }
    @ObservationIgnored private var notify: @MainActor (_ pc: String, _ title: String, _ text: String) -> Void = { _, _, _ in }
    @ObservationIgnored private let isOnScreen: @MainActor () -> Bool
    @ObservationIgnored private var pipeline: MirrorPipeline?
    @ObservationIgnored private var streams: [MirrorStream] = []
    @ObservationIgnored private var waiting: Task<Void, Never>?
    /// Goes up with every start, so what an earlier one still says isn't taken for this one.
    @ObservationIgnored private var round = 0
    /// The number of what's shown, where its PC gives one.
    @ObservationIgnored private var shownRun: UInt64?
    /// iOS takes a moment to end a capture. What its PC asks for meanwhile waits in `next`.
    @ObservationIgnored private var isEnding = false
    @ObservationIgnored private var next: MirrorRequest?
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "mirror")

    init(source: (any ScreenSource)? = nil, isOnScreen: @escaping @MainActor () -> Bool = { UIApplication.shared.applicationState == .active }) {
        self.source = source ?? Self.system()
        self.isOnScreen = isOnScreen
    }

    private static func system() -> any ScreenSource {
        // The simulator comes without ScreenCaptureKit.
        #if canImport(ScreenCaptureKit)
        if #available(iOS 27, *) { return SystemScreenSource() }
        #endif
        return NoScreenSource()
    }

    /// `openScreen` shows this iPhone's page about it for a PC, `notify` says that one asked
    /// while the app isn't on screen, and `workEnded` lets the core sleep.
    func attach(
        _ model: AppModel, openScreen: @escaping @MainActor (String) -> Void,
        notify: @escaping @MainActor (_ pc: String, _ title: String, _ text: String) -> Void, workEnded: @escaping @MainActor () -> Void
    ) {
        self.model = model
        self.notify = notify
        self.openScreen = openScreen
        self.workEnded = workEnded
    }

    // MARK: From here

    /// "Show my screen": asks the PC to ask for it, which is how every mirroring begins.
    func show(on pc: String) async {
        guard canBegin else { return }
        phase = .asking(pc: pc)
        waiting?.cancel()
        waiting = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.answerTime)) != nil else { return }
            self?.gaveUp(pc)
        }
        do {
            guard let model else { throw AppModel.NotRunning(status: .idle) }
            try await model.attempt { try await $0.askPcToShowScreen(id: pc) }
        } catch {
            guard phase == .asking(pc: pc) else { return }
            end(pc, model?.message(for: error, pc: pc) ?? "")
        }
    }

    /// The user said yes to a PC that asked.
    func accept() async {
        guard case .asked(let request) = phase else { return }
        await start(request)
    }

    /// The user said no, or stopped it here.
    func stop() async {
        switch phase {
        case .idle, .ended: phase = .idle
        case .asking: end(nil, nil)
        case .asked(let request):
            tell(request.pc)
            end(nil, nil)
        case .starting(let request):
            tell(request.pc)
            await finishAndEnd(.stoppedHere, nil, nil)
        case .showing(let pc, _):
            tell(pc)
            await finishAndEnd(.stoppedHere, nil, nil)
        }
    }

    // MARK: From the PC (called by the platform)

    /// Whether the PC can be told yes at once. On a core thread: the answer can't wait for the user.
    nonisolated static func canTake(_ options: MirrorOptions) -> Bool {
        MirrorRequest.canTake(options)
    }

    func requested(_ request: MirrorRequest) {
        guard isAvailable else { return tell(request.pc) }
        switch phase {
        case .starting(let now) where now.pc == request.pc && isEnding: next = request
        case .showing(let pc, _) where pc == request.pc && isEnding: next = request
        case .asking(let pc) where pc == request.pc:
            // The PC's answer to a tap here: that was the yes.
            Task { await start(request) }
        // Asked again before there was a picture: it waits for that one now.
        case .starting(let now) where now.pc == request.pc: phase = .starting(request)
        case .starting, .showing:
            // One PC at a time. Whoever is watching isn't thrown out by another.
            if case .showing(let pc, _) = phase, pc == request.pc { return }
            tell(request.pc)
        case .idle, .asking, .asked, .ended:
            waiting?.cancel()
            phase = .asked(request)
            notifyOrOpen(request.pc)
        }
    }

    /// The PC stopped watching, or the connection is gone. With `run` it stopped what it asked for
    /// with that number and before, and not what it has asked for since.
    func stopRequested(by pc: String, run: UInt64? = nil) async {
        func ends(_ own: UInt64?) -> Bool {
            guard let run, let own else { return true }
            return own <= run
        }
        if let waits = next, waits.pc == pc, ends(waits.run) { next = nil }
        guard !isEnding else { return }
        switch phase {
        case .asked(let request) where request.pc == pc && ends(request.run): end(nil, nil)
        case .starting(let request) where request.pc == pc && ends(request.run):
            await finishAndEnd(.stoppedByViewer, nil, nil)
        case .showing(let now, _) where now == pc && ends(shownRun):
            await finishAndEnd(.stoppedByViewer, nil, nil)
        default: break
        }
    }

    nonisolated func wholePictureRequested(by pc: String) {
        Task { @MainActor in
            guard case .showing(let now, _) = phase, now == pc else { return }
            pipeline?.requestWhole()
        }
    }

    // MARK: Inside

    private var canBegin: Bool {
        switch phase {
        case .idle, .ended, .asked: isAvailable
        case .asking, .starting, .showing: false
        }
    }

    private func start(_ request: MirrorRequest) async {
        waiting?.cancel()
        round += 1
        let round = round
        phase = .starting(request)
        do {
            guard try await source.choose() else {
                // Closed without choosing: the user's own doing, so there's nothing to say.
                guard round == self.round, case .starting = phase else { return }
                tell(request.pc)
                return end(nil, nil)
            }
            guard round == self.round, case .starting = phase else { return await source.stop() }
            guard let model else { throw AppModel.NotRunning(status: .idle) }
            let run = if case .starting(let newest) = phase { newest.run } else { request.run }
            let video = try await model.attempt { try await $0.mirrorOpenRun(pcId: request.pc, session: 0, audio: false, run: run) }
            streams = [video]
            var sound: MirrorStream?
            if request.sound {
                // Without it the picture still goes.
                sound = try? await model.attempt { try await $0.mirrorOpenRun(pcId: request.pc, session: 0, audio: true, run: run) }
                if let sound { streams.append(sound) }
            }
            guard round == self.round, case .starting = phase else { return await finish(.stoppedHere) }
            let pipeline = MirrorPipeline(
                video: video, sound: sound, maxSize: request.maxSize, fps: request.fps, bitrate: request.bitrate
            ) { [weak self] reason in
                Task { @MainActor in await self?.broke(reason, round) }
            }
            self.pipeline = pipeline
            try await source.start(request, into: pipeline) { [weak self] end in
                Task { @MainActor in await self?.sourceEnded(end, round) }
            }
            guard round == self.round, case .starting = phase else { return await finish(.stoppedHere) }
            shownRun = run
            phase = .showing(pc: request.pc, since: .now)
        } catch {
            guard round == self.round else { return }
            Self.log.error("the screen can't be shown: \((error as NSError).code, privacy: .public)")
            tell(request.pc)
            await finishAndEnd(.captureFailed, request.pc, words(for: error, request.pc))
        }
    }

    private func words(for error: any Error, _ pc: String) -> String {
        if error is NectarlinkError || error is AppModel.NotRunning { return model?.message(for: error, pc: pc) ?? "" }
        return String(localized: "mirror.failed", defaultValue: "iPhone couldn't share its screen. Try again.")
    }

    /// The PC doesn't take any more, or a picture couldn't be made.
    private func broke(_ reason: MirrorEndReason, _ round: Int) async {
        guard round == self.round, case .showing(let pc, _) = phase else { return }
        if reason != .stoppedByViewer { tell(pc) }
        await finishAndEnd(reason, pc, reason == .stoppedByViewer ? nil : String(localized: "mirror.failed", defaultValue: "iPhone couldn't share its screen. Try again."))
    }

    private func sourceEnded(_ end: ScreenEnd, _ round: Int) async {
        guard round == self.round, holdsNodeAwake else { return }
        let pc: String
        switch phase {
        case .showing(let now, _): pc = now
        case .starting(let request): pc = request.pc
        default: return
        }
        tell(pc)
        switch end {
        case .byUser:
            await finishAndEnd(.stoppedHere, nil, nil)
        case .bySystem:
            await finishAndEnd(.captureEnded, pc, String(localized: "mirror.stopped_by_ios", defaultValue: "iPhone stopped sharing its screen. Start it again to go on."))
        case .failed:
            await finishAndEnd(.captureFailed, pc, String(localized: "mirror.failed", defaultValue: "iPhone couldn't share its screen. Try again."))
        }
    }

    /// Ends the capture and closes the streams, with the reason for the log.
    private func finish(_ reason: MirrorEndReason) async {
        round += 1
        let pipeline = pipeline, streams = streams
        self.pipeline = nil
        self.streams = []
        await source.stop()
        pipeline?.stop()
        for stream in streams { stream.endBecause(reason: reason) }
    }

    /// Ends it, and then takes up what its PC has asked for meanwhile. After a stop here that gets
    /// the same answer.
    private func finishAndEnd(_ reason: MirrorEndReason, _ pc: String?, _ why: String?) async {
        isEnding = true
        await finish(reason)
        isEnding = false
        end(pc, why)
        guard let request = next else { return }
        next = nil
        if reason == .stoppedHere { tell(request.pc) } else { requested(request) }
    }

    /// Back to nothing, or to a line that says why it ended.
    private func end(_ pc: String?, _ why: String?) {
        waiting?.cancel()
        waiting = nil
        phase = if let pc, let why, !why.isEmpty { .ended(pc: pc, why) } else { .idle }
        workEnded()
    }

    private func gaveUp(_ pc: String) {
        guard phase == .asking(pc: pc) else { return }
        let name = model?.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
        end(pc, String(localized: "problem.timeout", defaultValue: "\(name) didn't answer."))
    }

    /// Tells the PC that there won't be a picture, or no more of it.
    private func tell(_ pc: String) {
        Task { _ = try? await model?.attempt { try await $0.mirrorRefused(pcId: pc) } }
    }

    private func notifyOrOpen(_ pc: String) {
        if !isOnScreen() {
            let name = model?.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
            notify(pc, name, String(localized: "mirror.asked", defaultValue: "\(name) would like to see your iPhone's screen."))
        }
        openScreen(pc)
    }
}
