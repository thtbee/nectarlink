// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFAudio
import Foundation
import NectarlinkCore
import Observation
import Synchronization
import os

/// This iPhone's microphone on a PC (docs/protocol/mic.md). Nothing is sent before the user
/// said yes here, one PC at a time, and it goes on with the app closed until somebody stops it.
@MainActor
@Observable
final class MicCenter {
    enum Phase: Equatable, Sendable {
        case idle
        /// A PC would like to hear the microphone.
        case asked(pc: String)
        case starting(pc: String)
        case live(pc: String)
        /// A call has the microphone, or another app took it.
        case interrupted(pc: String)
        case ended(pc: String, String)
    }

    private(set) var phase: Phase = .idle
    private(set) var since: Date?
    /// The user said no to the microphone, now or once: only Settings can change it.
    private(set) var isRefused = false

    /// The PC that hears it now.
    var pc: String? {
        switch phase {
        case .starting(let pc), .live(let pc), .interrupted(let pc): pc
        case .idle, .asked, .ended: nil
        }
    }

    var holdsNodeAwake: Bool { pc != nil }
    var level: Double { if case .live = phase { line?.level ?? 0 } else { 0 } }

    static let answerTime = Duration.seconds(120)

    @ObservationIgnored private let mic: any MicSource
    @ObservationIgnored private let access: @MainActor () async -> Bool
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var ask: @MainActor (String) -> Void = { _ in }
    @ObservationIgnored private var askIsOver: @MainActor (String) -> Void = { _ in }
    /// It ended by itself: whoever isn't looking has to hear of it.
    @ObservationIgnored private var stopped: @MainActor (_ pc: String, _ why: String) -> Void = { _, _ in }
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var line: MicLine?
    @ObservationIgnored private var waiting: Task<Void, Never>?
    @ObservationIgnored private var round = 0
    @ObservationIgnored private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    init(mic: any MicSource, access: @escaping @MainActor () async -> Bool = MicCenter.askForMicrophone) {
        self.mic = mic
        self.access = access
    }

    static func askForMicrophone() async -> Bool { await AVAudioApplication.requestRecordPermission() }

    func attach(
        _ model: AppModel, ask: @escaping @MainActor (String) -> Void, askIsOver: @escaping @MainActor (String) -> Void,
        stopped: @escaping @MainActor (_ pc: String, _ why: String) -> Void, workEnded: @escaping @MainActor () -> Void
    ) {
        self.model = model
        self.ask = ask
        self.askIsOver = askIsOver
        self.stopped = stopped
        self.workEnded = workEnded
    }

    // MARK: From here

    func start(on pc: String) async {
        switch phase {
        case .starting, .live, .interrupted: return
        case .asked(let other):
            closeQuestion(other)
            // The other PC goes without. It isn't left waiting.
            if other != pc { tell(other) }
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
            return end(pc, String(localized: "mic.no_access", defaultValue: "Allow the microphone to use it on \(name(pc))."))
        }
        guard round == self.round else { return }
        do {
            guard let model else { throw AppModel.NotRunning(status: .idle) }
            let stream = try await model.attempt { try await $0.micOpen(pcId: pc) }
            guard round == self.round else { return stream.end() }
            let line = MicLine(stream) { [weak self] in Task { @MainActor in self?.closed(round) } }
            self.line = line
            line.begin()
            try mic.start(take: { line.send($0) }) { [weak self] in self?.heard($0, round) }
            since = .now
            phase = .live(pc: pc)
        } catch {
            guard round == self.round else { return }
            Self.log.error("the microphone didn't start: \((error as NSError).code, privacy: .public)")
            tell(pc)
            finish(.captureFailed)
            end(pc, words(for: error, pc))
        }
    }

    /// The user stopped it, or said no.
    func stop() async {
        switch phase {
        case .idle, .ended: phase = .idle
        case .asked(let pc):
            tell(pc)
            end(pc, nil)
        case .starting(let pc), .live(let pc), .interrupted(let pc):
            // Not a sample more. The core may only sleep after the PC was told.
            finish(.stoppedHere)
            let round = round
            _ = try? await model?.attempt { try await $0.micStop(pcId: pc) }
            if round == self.round { end(pc, nil) }
        }
    }

    func decline(_ pc: String) async {
        if phase == .asked(pc: pc) { await stop() }
    }

    /// After a call, when iOS left the choice to the user.
    func goOn() {
        guard case .interrupted(let pc) = phase, mic.goOn() else { return }
        phase = .live(pc: pc)
    }

    // MARK: From the PC

    func requested(by pc: String) {
        switch phase {
        case .starting(let now) where now == pc, .live(let now) where now == pc, .interrupted(let now) where now == pc: break
        case .starting, .live, .interrupted: tell(pc)
        case .asked(let old):
            if old != pc {
                tell(old)
                closeQuestion(old)
            }
            question(pc)
        case .idle, .ended: question(pc)
        }
    }

    func stopRequested(by pc: String) {
        switch phase {
        case .asked(let now) where now == pc: end(pc, nil)
        case .starting(let now) where now == pc, .live(let now) where now == pc, .interrupted(let now) where now == pc:
            finish(.stoppedByViewer)
            end(pc, nil)
        default: break
        }
    }

    /// The PC keeps the phone that's its microphone already. Its stop can come before this.
    func otherPhoneIsOn(_ pc: String) {
        let why = String(localized: "mic.other_phone", defaultValue: "Another phone is the microphone on \(name(pc)). You can switch there.")
        switch phase {
        case .starting(let now) where now == pc, .live(let now) where now == pc, .interrupted(let now) where now == pc:
            finish(.stoppedByViewer)
            end(pc, why)
        case .idle: phase = .ended(pc: pc, why)
        case .ended(let now, _) where now == pc: phase = .ended(pc: pc, why)
        default: break
        }
    }

    // MARK: Inside

    private func question(_ pc: String) {
        waiting?.cancel()
        phase = .asked(pc: pc)
        ask(pc)
        waiting = Task { [weak self] in
            guard (try? await Task.sleep(for: Self.answerTime)) != nil, let self, self.phase == .asked(pc: pc) else { return }
            self.tell(pc)
            self.end(pc, nil)
        }
    }

    private func closeQuestion(_ pc: String) {
        waiting?.cancel()
        waiting = nil
        askIsOver(pc)
    }

    private func heard(_ news: SoundNews, _ round: Int) {
        guard round == self.round, let pc else { return }
        switch news {
        case .interrupted: phase = .interrupted(pc: pc)
        case .over(goesOn: true): phase = .live(pc: pc)
        // Without the headphones the iPhone's own microphone goes on.
        case .over, .unplugged, .reset: break
        }
    }

    /// The PC doesn't take any more, or the connection is gone.
    private func closed(_ round: Int) {
        guard round == self.round, let pc else { return }
        finish(.stoppedByViewer)
        guard model?.pc(pc)?.isConnected != true else { return end(pc, nil) }
        let why = String(localized: "webcam.lost", defaultValue: "The connection to \(name(pc)) was lost.")
        end(pc, why)
        stopped(pc, String(localized: "mic.lost", defaultValue: "The microphone is off: the connection was lost."))
    }

    private func words(for error: any Error, _ pc: String) -> String {
        if error is NectarlinkError || error is AppModel.NotRunning { return model?.message(for: error, pc: pc) ?? "" }
        return String(localized: "mic.failed", defaultValue: "The microphone didn't start. Another app may be using it.")
    }

    private func finish(_ reason: MirrorEndReason) {
        round += 1
        mic.stop()
        line?.end(reason)
        line = nil
    }

    private func end(_ pc: String, _ why: String?) {
        closeQuestion(pc)
        since = nil
        phase = if let why, !why.isEmpty { .ended(pc: pc, why) } else { .idle }
        workEnded()
    }

    private func tell(_ pc: String) {
        Task { _ = try? await model?.attempt { try await $0.micStop(pcId: pc) } }
    }

    private func name(_ pc: String) -> String {
        model?.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
    }
}

/// The stream to the PC, fed from the microphone's thread.
final class MicLine: Sendable {
    private struct State {
        var packets = MicPackets()
        var isOver = false
    }

    private let stream: MirrorStream
    private let state = Mutex(State())
    private let closed: @Sendable () -> Void

    init(_ stream: MirrorStream, closed: @escaping @Sendable () -> Void) {
        self.stream = stream
        self.closed = closed
    }

    var level: Double { state.withLock { $0.packets.level } }

    func begin() {
        note(stream.send(kind: .config, timeUs: 0, data: mirrorAudioConfig(rate: UInt32(MicPackets.rate), channels: 1)))
    }

    func send(_ samples: [Float]) {
        let packets = state.withLock { $0.isOver ? [] : $0.packets.add(samples) }
        for packet in packets {
            // What doesn't fit on a slow connection is left out. The sound stays with what's said.
            if !note(stream.send(kind: .frame, timeUs: packet.timeUs, data: packet.data)) { return }
        }
    }

    func end(_ reason: MirrorEndReason) {
        state.withLock { $0.isOver = true }
        stream.endBecause(reason: reason)
    }

    @discardableResult
    private func note(_ result: MirrorSendResult) -> Bool {
        guard result == .closed else { return true }
        let isFirst = state.withLock { state in
            defer { state.isOver = true }
            return !state.isOver
        }
        if isFirst { closed() }
        return false
    }
}
