// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// One PC: how it's connected, what it may use on this iPhone, and leaving it.
struct PCPage: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(Doorbell.self) private var doorbell
    @Environment(\.dismiss) private var dismiss
    @State private var toggles: [String: Bool] = [:]
    @State private var asksUnpair = false
    @State private var isUnpairing = false
    @State private var isTrying = false

    /// What an iPhone can offer a PC, by the core's names for the switches.
    private struct Access: Identifiable {
        let id: String
        let title: String
        let subtitle: String
        let icon: NLIcon
    }

    private static var access: [Access] {
        [
            Access(id: "clipboard_receive", title: String(localized: "pc_page.clipboard", defaultValue: "Copied text and pictures"), subtitle: String(localized: "pc_page.clipboard_why", defaultValue: "What's copied there lands on this iPhone's clipboard"), icon: .clipboard),
            Access(id: "files", title: String(localized: "pc_page.files", defaultValue: "Files"), subtitle: String(localized: "pc_page.files_why", defaultValue: "It can send files to this iPhone"), icon: .files),
            Access(id: "storage", title: String(localized: "pc_page.folders", defaultValue: "Folders on this iPhone"), subtitle: String(localized: "pc_page.folders_why", defaultValue: "It can open, change and delete what's in them. Which ones: Settings, Files and history"), icon: .folder),
            Access(id: "links", title: String(localized: "pc_page.links", defaultValue: "Links"), subtitle: String(localized: "pc_page.links_why", defaultValue: "It can send web links to open here"), icon: .link),
        ]
    }

    private static var webcam: Access {
        Access(id: "webcam", title: WebcamScreen.title, subtitle: String(localized: "pc_page.webcam_why", defaultValue: "It can ask for this iPhone's camera"), icon: .webcam)
    }

    private static var microphone: Access {
        Access(id: "mic", title: String(localized: "mic.title", defaultValue: "Microphone"), subtitle: String(localized: "pc_page.mic_why", defaultValue: "It can ask for this iPhone's microphone"), icon: .mic)
    }

    private static var unlock: Access {
        Access(id: "unlock", title: String(localized: "pc_page.unlock", defaultValue: "Unlock it with Face ID"), subtitle: String(localized: "pc_page.unlock_why", defaultValue: "Turn it on in NectarLink on the PC too. The key stays on this iPhone"), icon: .unlock)
    }

    /// The PC can be unlocked by a phone, whether or not that's turned on yet.
    static func offersUnlock(_ pc: PC) -> Bool {
        switch pc.status(of: "device.unlock") {
        case .available?, .partial?, .locked?: true
        case .unsupported?, nil: false
        }
    }

    var body: some View {
        NLScreen(model.pc(pcID)?.name ?? "") {
            if let pc = model.pc(pcID) {
                MirrorNotice()
                WebcamNotice()
                SoundNotice()
                state(pc)
                shows(pc)
                NLSection(
                    String(localized: "pc_page.may_use", defaultValue: "What this PC may use"),
                    footer: String(localized: "pc_page.may_use_why", defaultValue: "What this iPhone may do there is set in NectarLink on the PC.")
                ) {
                    ForEach(Self.access) { item in toggle(item) }
                    if pc.offers("camera.virtual") { toggle(Self.webcam) }
                    if pc.offers("mic.listen") { toggle(Self.microphone) }
                    if Self.offersUnlock(pc) { toggle(Self.unlock) }
                }
                .disabled(toggles.isEmpty)
                NLSection(footer: String(localized: "pc_page.reconnect_why", defaultValue: "Off, this iPhone stays paired but doesn't connect to it by itself.")) {
                    NLToggleRow(String(localized: "pc_page.reconnect", defaultValue: "Connect by itself"), icon: .retry, isOn: Binding(get: { pc.reconnect }, set: { isOn in
                        let id = pc.id
                        Task { await model.perform(pc: id) { try $0.setReconnect(id: id, on: isOn) } }
                    }))
                    .disabled(pc.needsUpdate)
                    .accessibilityIdentifier("pc_page.reconnect")
                }
                NLSection {
                    NLRow(String(localized: "pc_page.unpair", defaultValue: "Unpair"), icon: .unpair, isLoading: isUnpairing, isDanger: true) { asksUnpair = true }
                        .accessibilityIdentifier("pc_page.unpair")
                }
                .nlConfirm(
                    String(localized: "pc_page.unpair_ask", defaultValue: "Unpair \(pc.name)?"),
                    message: String(localized: "pc_page.unpair_why", defaultValue: "You'll need to scan its code again."),
                    button: String(localized: "pc_page.unpair", defaultValue: "Unpair"),
                    isPresented: $asksUnpair
                ) { unpair(pc) }
            }
        }
        .task(id: pcID) {
            let id = pcID
            let read = try? await model.attempt { try $0.deviceToggles(id: id) }
            toggles = Dictionary((read ?? []).map { ($0.name, $0.enabled) }) { $1 }
        }
    }

    // MARK: How it's connected

    @ViewBuilder
    private func state(_ pc: PC) -> some View {
        if pc.needsUpdate {
            NLNotice(
                String(localized: "pc.too_old", defaultValue: "Update NectarLink on \(pc.name), then try again."), kind: .warning,
                button: String(localized: "pc.try_again", defaultValue: "Try again")
            ) { reconnect(pc) }
            .accessibilityIdentifier("pc_page.too_old")
        } else if pc.removedByPeer {
            NLNotice(
                String(localized: "home.removed", defaultValue: "\(pc.name) removed this iPhone. Pair it again to use it."), kind: .warning,
                button: String(localized: "home.pair_it_again", defaultValue: "Pair again")
            ) { router.sheet = .pair }
        }
        NLSection {
            NLRow(String(localized: "pc_page.state", defaultValue: "State"), icon: pc.kind == .laptop ? .laptop : .pc, value: Self.state(pc))
            if let route = pc.route {
                NLRow(String(localized: "pc_page.path", defaultValue: "Connected over"), icon: route.relayed ? .mobileData : .wifi, value: Self.path(route))
                    .accessibilityIdentifier("pc_page.path")
            } else if case let .offline(seen?) = pc.connection {
                NLRow(String(localized: "pc_page.seen", defaultValue: "Last seen"), icon: .waiting, value: seen.formatted(.relative(presentation: .named)))
                    .accessibilityIdentifier("pc_page.seen")
            }
            NLRow(String(localized: "pc_page.system", defaultValue: "System"), icon: .about, value: [pc.systemName, pc.osVersion].filter { !$0.isEmpty }.joined(separator: " "))
            if !pc.isConnected, !pc.removedByPeer, !pc.needsUpdate {
                NLRow(String(localized: "pc.reconnect", defaultValue: "Reconnect"), icon: .retry, isLoading: isTrying || pc.connection == .connecting) { reconnect(pc) }
                    .accessibilityIdentifier("pc_page.try")
            }
        }
    }

    /// What this PC can show of the iPhone: its screen, and over Bluetooth its notifications.
    @ViewBuilder
    private func shows(_ pc: PC) -> some View {
        let hasScreen = MirrorCenter.shared.isAvailable && pc.canUse("mirroring.view_from_phone")
        let hasBluetooth = pc.offers("bridge.ios")
        let hasDoorbell = pc.offers("doorbell") || doorbell.state(pc.id) != .off
        if hasScreen || hasBluetooth || hasDoorbell {
            NLSection {
                if hasScreen {
                    NLRow(String(localized: "mirror.title", defaultValue: "Show my screen"), icon: .phone, accessory: .forward) { router.sheet = .showScreen(pc.id) }
                        .disabled(!pc.isConnected)
                        .accessibilityIdentifier("pc_page.show_screen")
                }
                if hasBluetooth {
                    NLRow(
                        BluetoothScreen.title, subtitle: String(localized: "bluetooth.what_short", defaultValue: "Notifications, calls and music on the PC"),
                        icon: .bluetooth, accessory: .forward
                    ) { router.open(.bluetooth(pc.id)) }
                        .accessibilityIdentifier("pc_page.bluetooth")
                }
                if hasDoorbell {
                    NLRow(
                        DoorbellScreen.title, subtitle: String(localized: "doorbell.what_short", defaultValue: "Things arrive while NectarLink is closed"),
                        icon: .notifications,
                        value: doorbell.state(pc.id) == .on ? String(localized: "settings.on", defaultValue: "On") : String(localized: "settings.off", defaultValue: "Off"),
                        accessory: .forward
                    ) { router.open(.doorbell(pc.id)) }
                        .accessibilityIdentifier("pc_page.doorbell")
                }
            }
        }
    }

    static func path(_ route: PC.Route) -> String {
        route.relayed
            ? String(localized: "pc_page.internet", defaultValue: "Internet")
            : String(localized: "pc_page.network", defaultValue: "Your network")
    }

    /// "Connected · 4 ms": how long a word there and back takes.
    static func state(_ pc: PC) -> String {
        guard let route = pc.route, route.roundTrip > 0 else { return pc.stateText }
        let time = Duration.milliseconds(route.roundTrip).formatted(.units(allowed: [.milliseconds], width: .abbreviated))
        return "\(pc.stateText) · \(time)"
    }

    private func reconnect(_ pc: PC) {
        isTrying = true
        Task {
            await model.reconnect(pc)
            isTrying = false
        }
    }

    // MARK: What it may use

    private func toggle(_ item: Access) -> some View {
        NLToggleRow(item.title, subtitle: item.subtitle, icon: item.icon, isOn: Binding(
            get: { toggles[item.id] ?? false },
            set: { isOn in
                toggles[item.id] = isOn
                let (id, name) = (pcID, item.id)
                Task {
                    // It wasn't saved, so the switch goes back.
                    if await model.perform(pc: id, { try $0.setDeviceToggle(id: id, name: name, enabled: isOn) }) == nil {
                        toggles[item.id] = !isOn
                    }
                }
            }
        ))
        .accessibilityIdentifier("pc_page.toggle.\(item.id)")
    }

    private func unpair(_ pc: PC) {
        isUnpairing = true
        let id = pc.id
        Task {
            let done: Void? = await model.perform(pc: id) { try await $0.unpair(id: id) }
            isUnpairing = false
            if done != nil { dismiss() }
        }
    }
}
