// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// What a PC shows of this iPhone over Bluetooth, and what's left to do for it. Setting it up is
/// started on the PC; the switches are iOS's own.
struct BluetoothScreen: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @State private var bridge: PhoneBridge?

    private struct Key: Hashable {
        var features: [Feature]
        var isConnected: Bool
        var phase: ScenePhase
    }

    var body: some View {
        NLScreen(Self.title) {
            if let pc = model.pc(pcID) {
                NLText(
                    String(localized: "bluetooth.what", defaultValue: "\(pc.name) can show this iPhone's notifications, calls, music and battery, also while NectarLink is closed."), .body
                )
                if let bridge {
                    status(bridge, pc)
                    steps(bridge, pc)
                    if bridge.step != .setUp { parts(bridge) }
                }
                NLSection(String(localized: "bluetooth.limits", defaultValue: "What Bluetooth can't do")) {
                    NLRow(
                        String(localized: "bluetooth.limits_what", defaultValue: "No replies, no pictures, and a call's sound stays here"),
                        subtitle: String(localized: "bluetooth.limits_range", defaultValue: "It reaches about a room or two. Anyone who sees the PC's screen can read what comes."), icon: .about
                    )
                }
            }
        }
        .nlAnimation(.fade, value: bridge)
        .task(id: Key(features: model.pc(pcID)?.features ?? [], isConnected: model.pc(pcID)?.isConnected == true, phase: phase)) { await read() }
    }

    static var title: String { String(localized: "bluetooth.title", defaultValue: "iPhone over Bluetooth") }

    private func read() async {
        let id = pcID
        guard let state = try? await model.attempt({ try $0.bridgeState(id: id) }), !Task.isCancelled else {
            if bridge == nil { bridge = PhoneBridge() }
            return
        }
        bridge = PhoneBridge(notifications: state.notifications, media: state.media, battery: state.battery)
    }

    @ViewBuilder
    private func status(_ bridge: PhoneBridge, _ pc: PC) -> some View {
        switch bridge.step {
        case .setUp: EmptyView()
        case .wait:
            NLNotice(String(localized: "bluetooth.wait", defaultValue: "It's set up, and nothing has come yet. Keep this iPhone near \(pc.name) with Bluetooth on."), kind: .info)
                .accessibilityIdentifier("bluetooth.wait")
        case .allow:
            NLNotice(String(localized: "bluetooth.blocked", defaultValue: "This iPhone doesn't give \(pc.name) its notifications yet."), kind: .warning)
                .accessibilityIdentifier("bluetooth.blocked")
        case .nothing:
            NLNotice(String(localized: "bluetooth.works", defaultValue: "\(pc.name) shows this iPhone's notifications."), kind: .done)
                .accessibilityIdentifier("bluetooth.works")
        }
    }

    @ViewBuilder
    private func steps(_ bridge: PhoneBridge, _ pc: PC) -> some View {
        switch bridge.step {
        case .setUp:
            list(String(localized: "bluetooth.steps", defaultValue: "Set it up"), [
                String(localized: "bluetooth.step_open", defaultValue: "Here, open Settings › Bluetooth and leave that page open."),
                String(localized: "bluetooth.step_find", defaultValue: "On \(pc.name), open NectarLink's Settings › Devices, press Set up under this iPhone, then Find the iPhone."),
                String(localized: "bluetooth.step_number", defaultValue: "Check that both show the same number, and tap Pair."),
                Self.share(pc),
                Self.previews,
            ])
            .accessibilityIdentifier("bluetooth.steps")
        case .allow:
            list(String(localized: "bluetooth.fix", defaultValue: "What to do"), [
                Self.share(pc),
                String(localized: "bluetooth.step_again", defaultValue: "Is it on already? Then tap Forget This Device there, and pair again on \(pc.name)."),
            ])
            .accessibilityIdentifier("bluetooth.steps")
        case .wait: list(String(localized: "bluetooth.check", defaultValue: "Check this"), [Self.share(pc), Self.previews])
        case .nothing: list(String(localized: "bluetooth.words", defaultValue: "If the words are missing"), [Self.previews])
        }
    }

    private static func share(_ pc: PC) -> String {
        String(localized: "bluetooth.step_share", defaultValue: "In Settings › Bluetooth, tap ⓘ next to \(pc.name) and turn on Share System Notifications.")
    }

    private static var previews: String {
        String(localized: "bluetooth.step_previews", defaultValue: "In Settings › Notifications, set Show Previews to Always. Otherwise a locked iPhone keeps the words to itself.")
    }

    private func list(_ title: String, _ steps: [String]) -> some View {
        NLSection(title) {
            ForEach(Array(steps.enumerated()), id: \.offset) { index, text in NumberedStep(number: index + 1, text: text) }
        }
    }

    private func parts(_ bridge: PhoneBridge) -> some View {
        NLSection(String(localized: "bluetooth.parts", defaultValue: "What comes over")) {
            part(String(localized: "bluetooth.notifications", defaultValue: "Notifications and calls"), .notifications, bridge.notifications)
            part(String(localized: "bluetooth.music", defaultValue: "Music"), .music, bridge.media)
            part(String(localized: "bluetooth.battery", defaultValue: "Battery"), .battery, bridge.battery)
        }
    }

    private func part(_ title: String, _ icon: NLIcon, _ part: PhoneBridge.Part) -> some View {
        let word = switch part {
        case .on: String(localized: "settings.on", defaultValue: "On")
        case .off: String(localized: "settings.off", defaultValue: "Off")
        case .setup: String(localized: "bluetooth.not_yet", defaultValue: "Not yet")
        case .blocked: String(localized: "bluetooth.not_allowed", defaultValue: "Not allowed")
        }
        return NLRow(title, icon: icon, value: word)
    }
}
