// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Observation

/// A PC's volume, outputs, Wi-Fi and Bluetooth as the screen shows them: what was just asked for
/// shows at once, until the PC says how it is. One change is on its way at a time, and of the
/// volumes a finger passes only the newest goes after it, so the PC never lags behind a slider.
struct PendingSwitches: Equatable, Sendable {
    var volume: UInt8?
    var muted: Bool?
    var output: String?
    var wifi: Bool?
    var bluetooth: Bool?
    /// What one output alone gets, by its ID.
    var levels: [String: OutputLevel] = [:]

    var isEmpty: Bool { self == PendingSwitches() }

    func applied(to state: DeckState) -> DeckState {
        var shown = state
        if let volume { shown.volume = volume }
        if let muted { shown.muted = muted }
        if let wifi, state.wifi != nil { shown.wifi = wifi }
        if let bluetooth, state.bluetooth != nil { shown.bluetooth = bluetooth }
        if let output {
            for index in shown.outputDevices.indices {
                shown.outputDevices[index].isDefault = shown.outputDevices[index].id == output
            }
        }
        return shown
    }

    func applied(to outputs: [PcOutput]) -> [PcOutput] {
        outputs.map { output in
            guard let level = levels[output.id] else { return output }
            var shown = output
            // What it can't set stays away.
            if let volume = level.volume, output.volume != nil { shown.volume = volume }
            if let muted = level.muted, output.muted != nil { shown.muted = muted }
            return shown
        }
    }

    /// The PC is as asked: nothing is pending there any more.
    mutating func settle(with state: DeckState) {
        if volume == state.volume { volume = nil }
        if muted == state.muted { muted = nil }
        if wifi == state.wifi { wifi = nil }
        if bluetooth == state.bluetooth { bluetooth = nil }
        if let output, state.outputDevices.first(where: \.isDefault)?.id == output { self.output = nil }
    }

    mutating func settle(with outputs: [PcOutput]) {
        for output in outputs {
            guard var level = levels[output.id] else { continue }
            if level.volume == output.volume { level.volume = nil }
            if level.muted == output.muted { level.muted = nil }
            levels[output.id] = level == OutputLevel() ? nil : level
        }
    }

    /// `other` on top of this one.
    func merged(with other: PendingSwitches) -> PendingSwitches {
        PendingSwitches(
            volume: other.volume ?? volume,
            muted: other.muted ?? muted,
            output: other.output ?? output,
            wifi: other.wifi ?? wifi,
            bluetooth: other.bluetooth ?? bluetooth,
            levels: levels.merging(other.levels) { OutputLevel(volume: $1.volume ?? $0.volume, muted: $1.muted ?? $0.muted) }
        )
    }

    /// What the PC is asked one after the other, so it's known which of it didn't work.
    var parts: [PendingSwitches] {
        let own = [
            PendingSwitches(volume: volume, muted: muted), PendingSwitches(output: output),
            PendingSwitches(wifi: wifi, bluetooth: bluetooth),
        ]
        let single = levels.sorted { $0.key < $1.key }.map { PendingSwitches(levels: [$0.key: $0.value]) }
        return (own + single).filter { !$0.isEmpty }
    }

    fileprivate func send(to node: NectarlinkNode, pc: String) async throws {
        if volume != nil || muted != nil { try await node.setPcAudio(id: pc, volume: volume, muted: muted) }
        if let output { try await node.setPcAudioOutput(id: pc, output: output) }
        if wifi != nil || bluetooth != nil { try await node.setPcRadio(id: pc, wifi: wifi, bluetooth: bluetooth) }
        for (output, level) in levels {
            try await node.setPcOutput(id: pc, output: output, volume: level.volume, muted: level.muted)
        }
    }
}

/// The volume and mute of one of the PC's outputs. Nil: as it is.
struct OutputLevel: Equatable, Sendable {
    var volume: UInt8?
    var muted: Bool?
}

@MainActor
@Observable
final class PCSwitches {
    typealias Send = @MainActor (PendingSwitches) async -> Bool

    private var pending = PendingSwitches()
    @ObservationIgnored private var next = PendingSwitches()
    @ObservationIgnored private var isSending = false
    @ObservationIgnored private var givingUp: Task<Void, Never>?
    @ObservationIgnored private let send: Send

    /// `send` answers whether the PC took it.
    init(send: @escaping Send) { self.send = send }

    /// - Parameter failed: Shows what didn't work itself. Without it, the app says so.
    convenience init(model: AppModel, pc: String, failed: (@MainActor (any Error, PendingSwitches) -> Void)? = nil) {
        self.init { change in
            for part in change.parts {
                do {
                    try await model.attempt { try await part.send(to: $0, pc: pc) }
                } catch {
                    if error is CancellationError { return false }
                    if let failed { failed(error, part) } else { model.report(error, pc: pc) }
                    return false
                }
            }
            return true
        }
    }

    func shown(_ state: DeckState) -> DeckState { pending.applied(to: state) }
    func shown(_ outputs: [PcOutput]) -> [PcOutput] { pending.applied(to: outputs) }

    /// The PC's state changed.
    func reported(_ state: DeckState?) {
        guard let state, !pending.isEmpty else { return }
        pending.settle(with: state)
    }

    func reported(_ outputs: [PcOutput]?) {
        guard let outputs, !pending.isEmpty else { return }
        pending.settle(with: outputs)
    }

    func set(_ change: PendingSwitches) {
        pending = pending.merged(with: change)
        next = next.merged(with: change)
        giveUpLater()
        guard !isSending else { return }
        isSending = true
        Task {
            while !next.isEmpty {
                let change = next
                next = PendingSwitches()
                if await !send(change) {
                    // It wasn't done, so the screen goes back to how the PC is.
                    pending = next
                }
            }
            isSending = false
        }
    }

    /// A PC that never says so (it rounds the volume, say) is shown as it is after a moment.
    private func giveUpLater() {
        givingUp?.cancel()
        givingUp = Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            self?.pending = PendingSwitches()
        }
    }
}
