// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation

/// Where the PC's sound comes out here: iOS's own, or nothing in tests.
@MainActor
protocol SpeakerOutput: AnyObject {
    /// While the app may: false when iOS doesn't let it play now.
    func begin() -> Bool
    func goOn() -> Bool
    func mute(_ on: Bool)
    func stop()
    func onNews(_ heard: @escaping @MainActor (SoundNews) -> Void)
    /// Takes the sound straight from the core's thread.
    var taker: @Sendable (_ sampleRate: UInt32, _ channels: UInt8, _ pcm: Data) -> Void { get }
    var level: Double { get }
}

/// This iPhone as a PC's speaker. It goes on with the app closed and the iPhone locked.
@MainActor
@Observable
final class PCSpeaker {
    enum Phase: Equatable, Sendable {
        case idle
        case starting(pc: String)
        case playing(pc: String)
        /// Silent here for now: the headphones came off, or it was paused on the lock screen.
        case quiet(pc: String)
        /// A call has the sound, or another app took it.
        case interrupted(pc: String)
        /// The connection is gone. It goes on when it's back soon.
        case waiting(pc: String)
        case ended(pc: String, String)
    }

    private(set) var phase: Phase = .idle {
        didSet { if phase != oldValue { changed?() } }
    }
    /// For the lock screen, which shows what plays.
    @ObservationIgnored var changed: (@MainActor () -> Void)?

    var pc: String? {
        switch phase {
        case .starting(let pc), .playing(let pc), .quiet(let pc), .interrupted(let pc), .waiting(let pc): pc
        case .idle, .ended: nil
        }
    }

    var holdsNodeAwake: Bool { pc != nil }
    var level: Double { if case .playing = phase { output.level } else { 0 } }

    /// The PC's own name for a phone that plays its sound, in `DeckState.outputDevices`.
    static let outputID = "nectarlink:phone_speaker"
    /// `pc.audio.set`: volumes that aren't any (docs/protocol/deck.md §2.4).
    static let on: UInt8 = 201, off: UInt8 = 200
    /// Wi-Fi goes for a moment, or the PC restarts NectarLink.
    static let patience = Duration.seconds(60)

    @ObservationIgnored private let output: any SpeakerOutput
    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var workEnded: @MainActor () -> Void = {}
    @ObservationIgnored private var waiting: Task<Void, Never>?
    /// The PC said that it plays here. Before that, a state without it is only an old one.
    @ObservationIgnored private var isConfirmed = false
    @ObservationIgnored private var round = 0

    init(output: any SpeakerOutput) {
        self.output = output
    }

    func attach(_ model: AppModel, workEnded: @escaping @MainActor () -> Void) {
        self.model = model
        self.workEnded = workEnded
        model.observe { [weak self] in self?.note($0) }
        output.onNews { [weak self] in self?.heard($0) }
    }

    // MARK: From here

    func start(on pc: String) async {
        if let old = self.pc {
            guard old != pc else { return }
            await stop()
        }
        round += 1
        let round = round
        phase = .starting(pc: pc)
        isConfirmed = false
        output.mute(false)
        // First, while the app is on screen: later iOS wouldn't let it begin.
        guard output.begin() else {
            return end(pc, String(localized: "speaker.no_sound", defaultValue: "Your iPhone can't play sound now. Try again after your call."))
        }
        let take = output.taker
        model?.bridge.setSpeaker { event in
            if case let .pcAudioFrame(id, sampleRate, channels, pcm) = event, id == pc { take(sampleRate, channels, pcm) }
        }
        do {
            try await ask(pc, Self.on)
            guard round == self.round, case .starting = phase else { return }
            phase = .playing(pc: pc)
        } catch {
            guard round == self.round else { return }
            end(pc, model?.message(for: error, pc: pc) ?? "")
        }
    }

    func stop() async {
        guard let pc else {
            phase = .idle
            return
        }
        // Silent at once. The core may only sleep after the PC was told.
        output.mute(true)
        round += 1
        let round = round
        try? await ask(pc, Self.off)
        if round == self.round { end(pc, nil) }
    }

    /// Plays aloud again, or silently for a while.
    func quiet(_ on: Bool) {
        switch phase {
        case .playing(let pc) where on:
            output.mute(true)
            phase = .quiet(pc: pc)
        case .quiet(let pc) where !on, .interrupted(let pc) where !on:
            output.mute(false)
            phase = output.goOn() ? .playing(pc: pc) : .interrupted(pc: pc)
        default: break
        }
    }

    // MARK: What happens

    private func heard(_ news: SoundNews) {
        guard let pc else { return }
        switch news {
        case .interrupted: phase = .interrupted(pc: pc)
        case .over(goesOn: true):
            if case .interrupted = phase { phase = .playing(pc: pc) }
        case .over, .reset: break
        // What was private isn't played out loud without asking.
        case .unplugged: quiet(true)
        }
    }

    private func note(_ event: Event) {
        guard let pc else { return }
        // Unpaired.
        guard let now = model?.pc(pc) else { return end(pc, nil) }
        if !now.isConnected {
            guard waiting == nil else { return }
            phase = .waiting(pc: pc)
            isConfirmed = false
            waiting = Task { [weak self] in
                guard (try? await Task.sleep(for: Self.patience)) != nil, let self, self.pc == pc else { return }
                self.end(pc, String(localized: "webcam.lost", defaultValue: "The connection to \(now.name) was lost."))
            }
            return
        }
        if waiting != nil {
            // Back: the PC forgot about it with the connection.
            waiting?.cancel()
            waiting = nil
            let round = round
            Task {
                do {
                    try await ask(pc, Self.on)
                    if round == self.round, case .waiting = phase { phase = .playing(pc: pc) }
                } catch {
                    if round == self.round { end(pc, model?.message(for: error, pc: pc) ?? "") }
                }
            }
            return
        }
        guard let state = now.deckState else { return }
        let isThere = state.outputDevices.contains { $0.id == Self.outputID }
        // Turned off at the PC.
        if isConfirmed, !isThere { return end(pc, nil) }
        if isThere { isConfirmed = true }
    }

    // MARK: Inside

    private func ask(_ pc: String, _ volume: UInt8) async throws {
        guard let model else { throw AppModel.NotRunning(status: .idle) }
        try await model.attempt { try await $0.setPcAudio(id: pc, volume: volume, muted: nil) }
    }

    private func end(_ pc: String, _ why: String?) {
        round += 1
        waiting?.cancel()
        waiting = nil
        model?.bridge.setSpeaker(nil)
        output.stop()
        phase = if let why, !why.isEmpty { .ended(pc: pc, why) } else { .idle }
        workEnded()
    }
}
