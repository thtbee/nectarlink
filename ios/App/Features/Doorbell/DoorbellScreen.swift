// SPDX-License-Identifier: GPL-3.0-or-later

import NectarlinkDesign
import SwiftUI

/// Lets a PC wake this app over Bluetooth, and says what that does and doesn't do.
struct DoorbellScreen: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(Doorbell.self) private var doorbell
    @State private var trouble: String?
    @State private var asksToTurnOff = false

    static var title: String { String(localized: "doorbell.title", defaultValue: "Wake NectarLink") }

    var body: some View {
        NLScreen(Self.title) {
            if let pc = model.pc(pcID) {
                NLText(
                    String(localized: "doorbell.what", defaultValue: "iOS stops NectarLink soon after you leave it. With this on, \(pc.name) wakes it over Bluetooth when something waits. Links, texts and small files then arrive by themselves, and you hear of bigger ones."), .body
                )
                switch doorbell.state(pc.id) {
                case .off, .settingUp: setUp(pc)
                case .on: isOn(pc)
                }
                NLSection(String(localized: "doorbell.limits", defaultValue: "Good to know")) {
                    NLRow(
                        String(localized: "doorbell.limits_swipe", defaultValue: "Not after you close the app"),
                        subtitle: String(localized: "doorbell.limits_swipe_why", defaultValue: "If you swipe NectarLink away in the app switcher, iOS wakes it for nobody until you open it again."), icon: .about
                    )
                    NLRow(
                        String(localized: "doorbell.limits_range", defaultValue: "Bluetooth on, and the PC near"),
                        subtitle: String(localized: "doorbell.limits_range_why", defaultValue: "It reaches about a room or two. Turn Bluetooth off in Settings and it stops; the button in Control Center doesn't stop it."), icon: .bluetooth
                    )
                    NLRow(
                        String(localized: "doorbell.limits_private", defaultValue: "Nothing you send goes over Bluetooth"),
                        subtitle: String(localized: "doorbell.limits_private_why", defaultValue: "It only says that something waits. The rest comes over your network, encrypted."), icon: .wifi
                    )
                }
            }
        }
        .nlAnimation(.fade, value: doorbell.state(pcID))
    }

    @ViewBuilder
    private func setUp(_ pc: PC) -> some View {
        if let trouble {
            NLNotice(trouble, kind: .error).accessibilityIdentifier("doorbell.trouble")
        }
        NLSection(footer: pc.isConnected
            ? String(localized: "doorbell.set_up_why", defaultValue: "iOS shows \(pc.name) when it finds it. Tap it there, and confirm on the PC if it asks.")
            : String(localized: "doorbell.connect_first", defaultValue: "Connect to \(pc.name) first.")) {
            NLRow(
                String(localized: "doorbell.set_up", defaultValue: "Set it up"), icon: .bluetooth, accessory: .forward,
                isLoading: doorbell.state(pc.id) == .settingUp
            ) { start(pc) }
                .disabled(!pc.isConnected)
                .accessibilityIdentifier("doorbell.set_up")
        }
    }

    @ViewBuilder
    private func isOn(_ pc: PC) -> some View {
        NLNotice(String(localized: "doorbell.is_on", defaultValue: "\(pc.name) can wake NectarLink on this iPhone."), kind: .done)
            .accessibilityIdentifier("doorbell.on")
        if model.notifier.permission != .allowed {
            NLNotice(
                String(localized: "doorbell.needs_notifications", defaultValue: "Allow notifications, so you hear of what's too big to arrive by itself."), kind: .warning,
                button: model.notifier.permission == .undecided ? String(localized: "doorbell.allow", defaultValue: "Allow") : nil
            ) { Task { await model.notifier.ask() } }
                .accessibilityIdentifier("doorbell.notifications")
        }
        NLSection {
            NLRow(String(localized: "doorbell.turn_off", defaultValue: "Turn it off"), icon: .unpair, isDanger: true) { asksToTurnOff = true }
                .accessibilityIdentifier("doorbell.turn_off")
        }
        .nlConfirm(
            String(localized: "doorbell.turn_off_ask", defaultValue: "Stop \(pc.name) from waking NectarLink?"),
            message: String(localized: "doorbell.turn_off_why", defaultValue: "What it sends then waits until you open the app."),
            button: String(localized: "doorbell.turn_off", defaultValue: "Turn it off"),
            isPresented: $asksToTurnOff
        ) {
            let id = pc.id
            Task { await doorbell.turnOff(id) }
        }
    }

    private func start(_ pc: PC) {
        trouble = nil
        let (id, name) = (pc.id, pc.name)
        Task {
            do {
                try await doorbell.setUp(id, name: name)
                await model.notifier.ask()
            } catch {
                trouble = Self.text(error, name)
            }
        }
    }

    /// Nil when there's nothing to say: the user closed iOS's list.
    static func text(_ trouble: DoorbellTrouble, _ pc: String) -> String? {
        switch trouble {
        case .cancelled: nil
        case .bluetoothOff: String(localized: "doorbell.pc_bluetooth_off", defaultValue: "Turn on Bluetooth on \(pc), then try again.")
        case .notFound: String(localized: "doorbell.not_found", defaultValue: "\(pc) wasn't found over Bluetooth. Turn on Bluetooth on both, bring them close together, and try again.")
        case .refused: String(localized: "doorbell.refused", defaultValue: "\(pc) can't do this now. Check that NectarLink there is up to date and has Bluetooth.")
        case .notKept: String(localized: "doorbell.not_kept", defaultValue: "This iPhone couldn't save it. Restart the iPhone and try again.")
        }
    }
}
