// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// The doorbell's Bluetooth (docs/protocol/doorbell.md). iOS in the app, a pretend one in tests.
@MainActor
protocol DoorbellRadio: AnyObject {
    var heard: (@MainActor (DoorbellSignal) -> Void)? { get set }

    /// Starts Bluetooth. At every start of the app while a doorbell is set up, also when iOS
    /// started it: that's how iOS hands over what it was woken for.
    func start()
    /// Has iOS show the PCs nearby that wait to be found, `pcName` for each. The one the user
    /// chose, which stays the same from then on.
    func choose(pcName: String) async throws(DoorbellTrouble) -> UUID
    /// Connects to `pc` whenever it's in reach, from now on.
    func connect(_ pc: UUID)
    /// Tells `pc` who this is. Whether it knew.
    func say(_ hello: Data, to pc: UUID) async -> Bool
    /// Forgets `pc`, and has iOS forget it.
    func forget(_ pc: UUID)
}

enum DoorbellSignal: Equatable, Sendable {
    /// Connected, and iOS hands over its rings from now on: time to say hello.
    case ready(UUID)
    case ring(UUID, Data)
    /// The user took it away in iOS's own settings.
    case takenAway(UUID)
}

enum DoorbellTrouble: Error, Equatable, Sendable {
    /// The user closed iOS's list.
    case cancelled
    case bluetoothOff
    /// It didn't come to an end in time, or iOS couldn't show the list.
    case notFound
    /// The PC can't do it, or not now.
    case refused
    /// iOS can't keep the key.
    case notKept
}

extension DoorbellTrouble {
    /// Nil when there's nothing to say: the user closed iOS's list.
    func text(_ pc: String) -> String? {
        switch self {
        case .cancelled: nil
        case .bluetoothOff: String(localized: "doorbell.pc_bluetooth_off", defaultValue: "Turn on Bluetooth on \(pc), then try again.")
        case .notFound: String(localized: "doorbell.not_found", defaultValue: "\(pc) wasn't found over Bluetooth. Turn on Bluetooth on both, bring them close together, and try again.")
        case .refused: String(localized: "doorbell.refused", defaultValue: "\(pc) can't do this now. Check that NectarLink there is up to date and has Bluetooth.")
        case .notKept: String(localized: "doorbell.not_kept", defaultValue: "This iPhone couldn't save it. Restart the iPhone and try again.")
        }
    }
}
