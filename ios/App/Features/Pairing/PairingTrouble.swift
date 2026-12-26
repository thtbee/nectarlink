// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// Why pairing didn't work, in words, and what may help.
struct PairingTrouble: Equatable, Sendable {
    enum Fix: Equatable, Sendable {
        /// The same PC again: the code scanned before is still good for five minutes.
        case tryAgain
        /// Back to the camera and the list.
        case startOver
        /// NectarLink's page in Settings.
        case settings
    }

    let text: String
    /// The likeliest first.
    let fixes: [Fix]

    static func from(
        _ failure: PairingFailure, unreached: PairingUnreached?, network: AppModel.LocalNetwork
    ) -> PairingTrouble {
        switch failure {
        case .unreachable:
            return unreachable(unreached, network)
        case .expired:
            return .init(text: String(localized: "pair.failed_expired", defaultValue: "That code is too old. Show a new one on your PC."), fixes: [.startOver])
        case .rejected:
            return .init(text: String(localized: "pair.failed_rejected", defaultValue: "Your PC didn't accept that code. Show a new one and scan it."), fixes: [.startOver])
        case .declined:
            return .init(text: String(localized: "pair.failed_declined", defaultValue: "It was declined on your PC, so nothing was paired."), fixes: [.startOver])
        case .cancelled:
            return .init(text: String(localized: "pair.failed_cancelled", defaultValue: "Pairing was closed on your PC."), fixes: [.startOver])
        case .notPairing:
            return .init(
                text: String(localized: "pair.failed_not_pairing", defaultValue: "Your PC isn't ready to pair. On your PC, open NectarLink and choose Pair a phone."),
                fixes: [.tryAgain, .startOver]
            )
        case .tooOld:
            return .init(text: String(localized: "pair.failed_too_old", defaultValue: "Update NectarLink on your PC, then scan again."), fixes: [.startOver])
        case .other:
            return .init(text: String(localized: "pair.failed_other", defaultValue: "Pairing didn't work. Try again."), fixes: [.startOver])
        }
    }

    private static func unreachable(_ why: PairingUnreached?, _ network: AppModel.LocalNetwork) -> PairingTrouble {
        // Refused, every PC looks unreachable: that's what to say, whatever else it looks like.
        if network == .refused { return networkRefused }
        if network == .noWifi || why == .noNetwork {
            return .init(
                text: String(localized: "pair.failed_no_network", defaultValue: "Your iPhone isn't on Wi-Fi. Connect it to the same network as your PC."),
                fixes: [.tryAgain, .startOver]
            )
        }
        let text = switch why {
        case .otherNetwork?:
            String(localized: "pair.failed_other_network", defaultValue: "Your PC is on another network. Put both on the same Wi-Fi.")
        case .shutOut?:
            String(localized: "pair.failed_shut_out", defaultValue: "Your PC is here but doesn't let the iPhone in. Allow NectarLink in its firewall.")
        case .noAnswer?, .noNetwork?, nil:
            String(localized: "pair.failed_no_answer", defaultValue: "No answer from your PC. Its firewall may block NectarLink, or this Wi-Fi keeps devices apart, as guest networks do.")
        }
        return .init(text: text, fixes: [.tryAgain, .startOver])
    }

    static var networkRefused: PairingTrouble {
        .init(
            text: String(localized: "pair.network_refused", defaultValue: "NectarLink can't see your network. In Settings, turn on Local Network for NectarLink."),
            fixes: [.settings, .tryAgain]
        )
    }

    static var codesDiffered: PairingTrouble {
        .init(text: String(localized: "pair.failed_codes_differ", defaultValue: "The codes didn't match, so nothing was paired."), fixes: [.startOver])
    }

    static var notOurCode: PairingTrouble {
        .init(text: String(localized: "problem.not_our_code", defaultValue: "That isn't a NectarLink code."), fixes: [.startOver])
    }

    /// The core itself didn't start.
    static func notRunning(_ error: AppModel.NotRunning) -> PairingTrouble {
        .init(text: error.text, fixes: [.tryAgain])
    }

    /// What a failed call says about it. The core's event may say more, and comes first then.
    static func failure(_ error: NectarlinkError) -> PairingFailure {
        switch error {
        case .InvalidPairingLink: .other(message: "not a NectarLink code")
        case .Denied: .rejected
        case .Declined: .declined
        case .NotPairing: .notPairing
        default: .unreachable
        }
    }
}
