// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// What this iPhone says about itself in a problem report, its own or one a PC makes:
/// versions, the model and what's allowed. Never a name.
enum PhoneReport {
    /// What only the main actor knows, noted when it changes.
    struct Notes: Equatable, Sendable {
        var system = ""
        var localNetwork = AppModel.LocalNetwork.ok
        var notifications = Notifier.Permission.undecided
        var backgroundRefresh = false
    }

    static func make(_ notes: Notes) -> ReportDevice {
        let process = ProcessInfo.processInfo
        return ReportDevice(
            role: "Phone",
            appVersion: ThisDevice.appVersion,
            channel: "stable",
            install: install,
            os: "iOS \(notes.system)",
            arch: "arm64",
            hardware: ["Apple \(ThisDevice.model())"],
            extra: [
                ReportPair(name: "low power mode", value: process.isLowPowerModeEnabled ? "on" : "off"),
                ReportPair(name: "background refresh", value: notes.backgroundRefresh ? "on" : "off"),
            ],
            checks: [
                ReportPair(name: "local_network", value: notes.localNetwork == .refused ? "denied" : "granted"),
                ReportPair(name: "post_notifications", value: notifications(notes.notifications)),
            ]
        )
    }

    private static func notifications(_ permission: Notifier.Permission) -> String {
        switch permission {
        case .allowed: "granted"
        case .refused: "denied"
        case .undecided: "not asked"
        }
    }

    /// TestFlight builds carry a sandbox receipt.
    private static var install: String {
        #if DEBUG
        "debug"
        #else
        Bundle.main.appStoreReceiptURL?.lastPathComponent == "sandboxReceipt" ? "TestFlight" : "App Store"
        #endif
    }
}
