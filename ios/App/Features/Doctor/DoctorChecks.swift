// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// What the Connection Doctor looks at, in the order things depend on each other.
enum DoctorCheck: String, CaseIterable, Identifiable, Sendable {
    case wifi, permission, found, answers, version, refresh

    var id: Self { self }
}

/// What can be done about a check that failed: one thing, with one button.
enum DoctorFix: Equatable, Sendable {
    case openSettings
    case wake
    case tryAgain
    case pairAgain
    case pair
}

enum DoctorResult: Equatable, Sendable {
    /// Being looked at.
    case checking
    case fine
    /// Works, but something could be better.
    case hint(String, DoctorFix?)
    case problem(String, DoctorFix?)
    /// Can't be told while an earlier check fails.
    case unknown

    var isTrouble: Bool {
        if case .problem = self { true } else { false }
    }
}

/// What the checks go by. Everything is read before, so what comes out can be tested.
struct DoctorFacts: Equatable, Sendable {
    struct PC: Equatable, Sendable {
        var name: String
        var isConnected: Bool
        /// Bonjour sees it on this network.
        var isNearby: Bool
        var needsUpdate = false
        var wasRemoved = false
        var canWake = false
        var reconnects = true
        /// Connected through the internet, so nothing can be told about this network.
        var isRelayed = false
    }

    enum Network: Equatable, Sendable { case ok, noWifi, refused }

    var network: Network
    var pc: PC?
    var usesMobileData = false
    var refreshesInBackground = true
    /// The PC still has time to answer.
    var isWaiting = false
}

extension DoctorCheck {
    static func results(_ facts: DoctorFacts) -> [DoctorCheck: DoctorResult] {
        var out: [DoctorCheck: DoctorResult] = [:]
        for check in allCases { out[check] = check.result(facts) }
        return out
    }

    static func isAllFine(_ results: [DoctorCheck: DoctorResult]) -> Bool {
        results.values.allSatisfy { result in
            switch result {
            case .fine, .hint: true
            case .checking, .problem, .unknown: false
            }
        }
    }

    private func result(_ facts: DoctorFacts) -> DoctorResult {
        let pc = facts.pc
        let isConnected = pc?.isConnected == true
        switch self {
        case .wifi:
            guard facts.network == .noWifi else { return .fine }
            if isConnected {
                return .hint(String(localized: "doctor.mobile", defaultValue: "You're connected over mobile data."), nil)
            }
            return .problem(String(localized: "home.no_wifi", defaultValue: "Your iPhone isn't on Wi-Fi. Connect it to the same network as your PC."), nil)

        case .permission:
            if isConnected, pc?.isRelayed == false { return .fine }
            switch facts.network {
            case .refused:
                return .problem(String(localized: "home.network_refused", defaultValue: "NectarLink can't see your network. In Settings, turn on Local Network for NectarLink."), .openSettings)
            case .noWifi: return .unknown
            case .ok: return .fine
            }

        case .found:
            guard let pc else {
                return .problem(String(localized: "doctor.no_pc", defaultValue: "No PC is paired yet."), .pair)
            }
            if isConnected || pc.isNearby { return .fine }
            // It was reached last time and says so itself: being on this network doesn't matter then.
            if pc.needsUpdate || pc.wasRemoved { return .fine }
            guard facts.network == .ok else { return .unknown }
            if facts.isWaiting { return .checking }
            return .problem(
                String(localized: "doctor.not_found", defaultValue: "\(pc.name) isn't on this network. It may be off or asleep, or on another Wi-Fi. Guest networks keep devices apart."),
                pc.canWake ? .wake : .tryAgain
            )

        case .answers:
            guard let pc else { return .unknown }
            if isConnected { return .fine }
            if pc.needsUpdate { return .fine }
            if pc.wasRemoved {
                return .problem(String(localized: "home.removed", defaultValue: "\(pc.name) removed this iPhone. Pair it again to use it."), .pairAgain)
            }
            if !pc.reconnects {
                return .problem(String(localized: "doctor.not_connecting", defaultValue: "Connecting by itself is off for \(pc.name)."), .tryAgain)
            }
            guard facts.network == .ok, pc.isNearby else { return .unknown }
            if facts.isWaiting { return .checking }
            return .problem(String(localized: "doctor.no_answer", defaultValue: "\(pc.name) is here but doesn't let the iPhone in. Allow NectarLink in its firewall."), .tryAgain)

        case .version:
            guard let pc else { return .unknown }
            if pc.needsUpdate {
                return .problem(String(localized: "pc.too_old", defaultValue: "Update NectarLink on \(pc.name), then try again."), .tryAgain)
            }
            return isConnected ? .fine : .unknown

        case .refresh:
            return facts.refreshesInBackground
                ? .fine
                : .hint(String(localized: "doctor.refresh_off", defaultValue: "Background App Refresh is off, so large transfers may stop when you leave the app."), .openSettings)
        }
    }
}
