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

    /// The PC is as asked: nothing is pending there any more.
    mutating func settle(with state: DeckState) {
        if volume == state.volume { volume = nil }
        if muted == state.muted { muted = nil }
        if wifi == state.wifi { wifi = nil }
        if bluetooth == state.bluetooth { bluetooth = nil }
        if let output, state.outputDevices.first(where: \.isDefault)?.id == output { self.output = nil }
    }

    /// `other` on top of this one.
    func merged(with other: PendingSwitches) -> PendingSwitches {
        PendingSwitches(
            volume: other.volume ?? volume,
            muted: other.muted ?? muted,
            output: other.output ?? output,
            wifi: other.wifi ?? wifi,
            bluetooth: other.bluetooth ?? bluetooth
        )
    }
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

    convenience init(model: AppModel, pc: String) {
        self.init { change in
            await model.perform(pc: pc) { node in
                if change.volume != nil || change.muted != nil {
                    try await node.setPcAudio(id: pc, volume: change.volume, muted: change.muted)
                }
                if let output = change.output { try await node.setPcAudioOutput(id: pc, output: output) }
                if change.wifi != nil || change.bluetooth != nil {
                    try await node.setPcRadio(id: pc, wifi: change.wifi, bluetooth: change.bluetooth)
                }
                return true
            } ?? false
        }
    }

    func shown(_ state: DeckState) -> DeckState { pending.applied(to: state) }

    /// The PC's state changed.
    func reported(_ state: DeckState?) {
        guard let state, !pending.isEmpty else { return }
        pending.settle(with: state)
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
