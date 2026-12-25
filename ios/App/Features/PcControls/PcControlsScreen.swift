// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// A PC's sound, music, radios and power. What it can't do isn't shown.
struct PcControlsScreen: View {
    let pcID: String

    @Environment(AppModel.self) private var model

    var body: some View {
        NLScreen(model.pc(pcID)?.name ?? "") {
            if let pc = model.pc(pcID) {
                if !pc.isConnected { PCOfflineNotice(pc: pc) }
                Group {
                    if pc.isConnected, !pc.players.isEmpty {
                        NLSectionTitle(String(localized: "controls.playing", defaultValue: "Playing"))
                        NowPlaying(pc: pc)
                    }
                    SoundSection(pc: pc)
                    RadioSection(pc: pc)
                    PowerSection(pc: pc)
                    if pc.isConnected, isBare(pc) {
                        NLEmpty(
                            String(localized: "controls.none", defaultValue: "\(pc.name) offers nothing to control yet"),
                            message: String(localized: "controls.none_why", defaultValue: "Update NectarLink there, or allow it for this iPhone in NectarLink on the PC."),
                            icon: .settings
                        )
                    }
                }
                .disabled(!pc.isConnected)
            }
        }
    }

    private func isBare(_ pc: PC) -> Bool {
        !pc.canUse("media.pc_audio") && PowerAction.allCases.allSatisfy { !$0.isOffered(by: pc) } && pc.players.isEmpty
            && !pc.offers("device.ring")
    }
}

private struct SoundSection: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @State private var switches: PCSwitches?

    var body: some View {
        if pc.canUse("media.pc_audio"), let state = pc.deckState {
            NLSection(String(localized: "controls.sound", defaultValue: "Sound")) {
                VolumeRow(pc: pc)
                let outputs = (switches?.shown(state) ?? state).realOutputs
                if let current = outputs.first(where: \.isDefault) ?? outputs.first {
                    if outputs.count > 1 {
                        Menu {
                            ForEach(outputs, id: \.id) { output in
                                Button {
                                    switches?.set(PendingSwitches(output: output.id))
                                } label: {
                                    if output.isDefault { Label { Text(verbatim: output.name) } icon: { NLIcon.check.image } } else { Text(verbatim: output.name) }
                                }
                            }
                        } label: {
                            NLRow(Self.outputTitle, subtitle: current.name, icon: .output, accessory: .choose)
                        }
                        .buttonStyle(NLRowStyle())
                        .accessibilityIdentifier("controls.output")
                    } else {
                        NLRow(Self.outputTitle, subtitle: current.name, icon: .output)
                    }
                }
            }
            .onAppear { if switches == nil { switches = PCSwitches(model: model, pc: pc.id) } }
            .onChange(of: pc.deckState) { _, state in switches?.reported(state) }
        }
    }

    private static var outputTitle: String { String(localized: "controls.output", defaultValue: "Plays on") }
}

extension DeckState {
    /// The PC's own outputs, without the phone as a speaker.
    var realOutputs: [AudioOutputDevice] { outputDevices.filter { $0.id != "nectarlink:phone_speaker" } }
}

/// The PC's volume, with mute at its side.
struct VolumeRow: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @State private var switches: PCSwitches?

    var body: some View {
        if let reported = pc.deckState {
            let state = switches?.shown(reported) ?? reported
            HStack(alignment: .bottom, spacing: 0) {
                NLSliderRow(
                    String(localized: "controls.volume", defaultValue: "Volume"),
                    value: Binding(
                        get: { Double(state.volume) / 100 },
                        set: { value in
                            let volume = UInt8((min(max(value, 0), 1) * 100).rounded())
                            if volume != state.volume { switches?.set(PendingSwitches(volume: volume)) }
                        }
                    ),
                    format: { value in
                        state.muted
                            ? String(localized: "controls.muted", defaultValue: "Muted")
                            : value.formatted(.percent.precision(.fractionLength(0)))
                    }
                )
                .accessibilityIdentifier("controls.volume")
                NLIconButton(
                    state.muted ? .muted : .volume,
                    label: state.muted
                        ? String(localized: "controls.unmute", defaultValue: "Unmute")
                        : String(localized: "controls.mute", defaultValue: "Mute"),
                    kind: state.muted ? .secondary : .plain
                ) { switches?.set(PendingSwitches(muted: !state.muted)) }
                    .padding(.trailing, NLSpace.xs)
                    .padding(.bottom, NLSpace.xxs)
                    .accessibilityIdentifier("controls.mute")
            }
            .onAppear { if switches == nil { switches = PCSwitches(model: model, pc: pc.id) } }
            .onChange(of: pc.deckState) { _, state in switches?.reported(state) }
        }
    }
}

private struct RadioSection: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @State private var switches: PCSwitches?
    @State private var asksWifiOff = false

    var body: some View {
        if pc.offers("pc.radios"), let reported = pc.deckState, reported.wifi != nil || reported.bluetooth != nil {
            let state = switches?.shown(reported) ?? reported
            NLSection(String(localized: "controls.radios", defaultValue: "Wireless")) {
                if let wifi = state.wifi {
                    NLToggleRow(String(localized: "word.wifi", defaultValue: "Wi-Fi"), icon: wifi ? .wifi : .wifiOff, isOn: Binding(get: { wifi }, set: { isOn in
                        if isOn { switches?.set(PendingSwitches(wifi: true)) } else { asksWifiOff = true }
                    }))
                    .accessibilityIdentifier("controls.wifi")
                }
                if let bluetooth = state.bluetooth {
                    NLToggleRow("Bluetooth", icon: .bluetooth, isOn: Binding(get: { bluetooth }, set: {
                        switches?.set(PendingSwitches(bluetooth: $0))
                    }))
                    .accessibilityIdentifier("controls.bluetooth")
                }
            }
            .nlConfirm(
                String(localized: "controls.wifi_off_ask", defaultValue: "Turn off Wi-Fi on \(pc.name)?"),
                message: String(localized: "controls.wifi_off_why", defaultValue: "If your iPhone reaches it over Wi-Fi, you can't turn it back on from here."),
                button: String(localized: "controls.turn_off", defaultValue: "Turn off"),
                isPresented: $asksWifiOff
            ) { switches?.set(PendingSwitches(wifi: false)) }
            .onAppear { if switches == nil { switches = PCSwitches(model: model, pc: pc.id) } }
            .onChange(of: pc.deckState) { _, state in switches?.reported(state) }
        }
    }
}

/// What can be done to a PC's power.
enum PowerAction: String, CaseIterable, Identifiable, Sendable {
    case lock, sleep, hibernate, screenOff, restart, shutDown

    var id: Self { self }

    private var feature: String {
        switch self {
        case .lock, .sleep: "device.pc_actions"
        case .hibernate: "device.pc_hibernate"
        case .screenOff: "device.pc_screen_off"
        case .restart: "device.pc_restart"
        case .shutDown: "device.pc_shutdown"
        }
    }

    func isOffered(by pc: PC) -> Bool { pc.canUse(feature) }

    /// Ends what's open at the PC, so it asks first.
    var asks: Bool { self == .restart || self == .shutDown }

    var title: String {
        switch self {
        case .lock: String(localized: "pc.lock", defaultValue: "Lock")
        case .sleep: String(localized: "pc.sleep", defaultValue: "Sleep")
        case .hibernate: String(localized: "pc.hibernate", defaultValue: "Hibernate")
        case .screenOff: String(localized: "pc.screens_off", defaultValue: "Turn screens off")
        case .restart: String(localized: "pc.restart", defaultValue: "Restart")
        case .shutDown: String(localized: "pc.shut_down", defaultValue: "Shut down")
        }
    }

    var icon: NLIcon {
        switch self {
        case .lock: .lock
        case .sleep: .sleep
        case .hibernate: .hibernate
        case .screenOff: .screenOff
        case .restart: .restart
        case .shutDown: .wake
        }
    }

    func question(_ pc: String) -> String {
        self == .restart
            ? String(localized: "pc.restart_ask", defaultValue: "Restart \(pc)?")
            : String(localized: "pc.shut_down_ask", defaultValue: "Shut down \(pc)?")
    }

    func run(_ node: NectarlinkNode, _ pc: String) async throws {
        switch self {
        case .lock: try await node.pcPower(id: pc, sleep: false)
        case .sleep: try await node.pcPower(id: pc, sleep: true)
        case .hibernate: try await node.pcHibernate(id: pc)
        case .screenOff: try await node.pcScreenOff(id: pc)
        case .restart: try await node.pcRestart(id: pc)
        case .shutDown: try await node.pcShutdown(id: pc)
        }
    }
}

private struct PowerSection: View {
    let pc: PC
    @Environment(AppModel.self) private var model
    @State private var running: PowerAction?
    @State private var asking: PowerAction?
    @State private var isRinging = false

    var body: some View {
        let offered = PowerAction.allCases.filter { $0.isOffered(by: pc) }
        if !offered.isEmpty || pc.offers("device.ring") {
            NLSection(String(localized: "controls.pc", defaultValue: "This PC")) {
                if pc.canBeUnlocked {
                    NLRow(PC.unlockTitle, icon: .unlock) { Task { await model.unlock(pc.id) } }
                        .accessibilityIdentifier("controls.unlock")
                }
                ForEach(offered) { action in
                    NLRow(action.title, icon: action.icon, isLoading: running == action, isDanger: action.asks) {
                        if action.asks { asking = action } else { run(action) }
                    }
                    .accessibilityIdentifier("controls.\(action.rawValue)")
                }
                if pc.offers("device.ring") {
                    NLRow(
                        pc.isRinging
                            ? String(localized: "pc.stop_ringing", defaultValue: "Stop ringing")
                            : String(localized: "pc.ring", defaultValue: "Ring this PC"),
                        icon: .ring, isLoading: isRinging
                    ) { ring() }
                    .accessibilityIdentifier("controls.ring")
                }
            }
            .nlConfirm(
                asking?.question(pc.name) ?? "",
                message: String(localized: "pc.power_ask", defaultValue: "Save your work there first."),
                button: asking?.title ?? "",
                isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } })
            ) { if let asking { run(asking) } }
            .sensoryFeedback(.success, trigger: running) { old, new in old != nil && new == nil && model.lastError == nil }
        }
    }

    private func run(_ action: PowerAction) {
        guard running == nil else { return }
        running = action
        let id = pc.id
        Task {
            await model.perform(pc: id) { try await action.run($0, id) }
            running = nil
        }
    }

    private func ring() {
        isRinging = true
        let (id, on) = (pc.id, !pc.isRinging)
        Task {
            await model.perform(pc: id) { try await $0.ring(id: id, on: on) }
            isRinging = false
        }
    }
}

extension PC {
    /// It's locked, and this iPhone may unlock it.
    var canBeUnlocked: Bool { isConnected && deckState?.locked == true && canUse("device.unlock_from_phone") }

    static var unlockTitle: String { String(localized: "pc.unlock", defaultValue: "Unlock") }
}
