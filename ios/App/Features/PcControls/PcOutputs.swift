// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI

/// One of a PC's audio outputs as its list shows it.
struct ListedOutput: Identifiable, Equatable, Sendable {
    let id: String
    var name: String
    var isDefault: Bool
    /// 0 to 100. Nil when the PC can't set it, or didn't say.
    var volume: UInt8?
    var muted: Bool?

    /// By name, so none moves when another becomes the default. From `levels` once the PC sent
    /// them; until then, and with an older PC, from `state`, which also knows first when a tap
    /// here switched the default.
    static func all(_ state: DeckState, levels: [PcOutput]?) -> [ListedOutput] {
        let known = state.realOutputs
        let chosen = known.first(where: \.isDefault)?.id
        var listed: [ListedOutput]
        if let levels, !levels.isEmpty {
            let current = levels.first { $0.id == chosen } ?? levels.first(where: \.isDefault)
            listed = levels.map { ListedOutput(id: $0.id, name: $0.name, isDefault: $0.id == current?.id, volume: $0.volume, muted: $0.muted) }
        } else {
            listed = known.map { ListedOutput(id: $0.id, name: $0.name, isDefault: $0.id == chosen) }
        }
        var seen: Set<String> = []
        listed.removeAll { !seen.insert($0.id).inserted }
        return listed.sorted { ($0.name.lowercased(), $0.id) < ($1.name.lowercased(), $1.id) }
    }
}

/// The PC's outputs: a tap plays there, a slider sets only its own output's volume.
struct PcOutputsSheet: View {
    let pcID: String

    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @State private var switches: PCSwitches?
    @State private var failure: Failure?

    struct Failure: Equatable {
        var output: String
        var text: String
    }

    static var title: String { String(localized: "controls.output", defaultValue: "Plays on") }

    var body: some View {
        NLSheet(Self.title) {
            if let pc = model.pc(pcID), let state = pc.deckState {
                if !pc.isConnected { PCOfflineNotice(pc: pc) }
                NLSection {
                    ForEach(ListedOutput.all(switches?.shown(state) ?? state, levels: pc.outputs.map { switches?.shown($0) ?? $0 })) { output in
                        OutputRow(output: output, error: failure?.output == output.id ? failure?.text : nil) {
                            set(PendingSwitches(output: output.id))
                        } setLevel: {
                            set(PendingSwitches(levels: [output.id: $0]))
                        }
                    }
                }
                .disabled(!pc.isConnected)
                .onChange(of: pc.deckState) { _, state in switches?.reported(state) }
                .onChange(of: pc.outputs) { _, outputs in switches?.reported(outputs) }
            }
        }
        .onAppear {
            guard switches == nil else { return }
            switches = PCSwitches(model: model, pc: pcID) { error, change in
                guard let output = change.output ?? change.levels.keys.first else { return }
                let text = Self.text(for: error, switching: change.output != nil, pc: model.pc(pcID)?.name ?? "")
                failure = Failure(output: output, text: text)
                AccessibilityNotification.Announcement(text).post()
            }
        }
        // The PC forgets it when the connection ends, so it's asked again on the next one.
        .onChange(of: follows, initial: true) { was, now in
            if was || now { model.followOutputs(of: pcID, now) }
        }
        .onDisappear { if follows { model.followOutputs(of: pcID, false) } }
    }

    /// Only while someone looks does the PC read the volume of each output.
    private var follows: Bool {
        guard let pc = model.pc(pcID) else { return false }
        return pc.isConnected && pc.offers("pc.audio.outputs") && phase != .background
    }

    private func set(_ change: PendingSwitches) {
        failure = nil
        switches?.set(change)
    }

    /// Why `error` came. A system can refuse to switch, and an output can be gone by now.
    static func text(for error: any Error, switching: Bool, pc: String) -> String {
        switch error {
        case _ where !switching: Problem.describe(error, pc: pc)
        case NectarlinkError.Offline, NectarlinkError.Denied, NectarlinkError.Timeout, NectarlinkError.Unsupported, NectarlinkError.NotPaired:
            Problem.describe(error, pc: pc)
        default: String(localized: "outputs.switch_failed", defaultValue: "\(pc) couldn't switch to that output.")
        }
    }
}

/// An output's name, and under it mute and its own volume. What the PC can't set isn't there.
private struct OutputRow: View {
    let output: ListedOutput
    let error: String?
    let choose: () -> Void
    let setLevel: (OutputLevel) -> Void

    @Environment(\.nlTheme) private var theme

    var body: some View {
        VStack(spacing: 0) {
            NLRow(output.name, icon: .output, value: level, accessory: .selected(output.isDefault), error: error) {
                if !output.isDefault { choose() }
            }
            .accessibilityIdentifier("outputs.\(output.id)")
            if output.volume != nil || output.muted != nil {
                HStack(spacing: NLSpace.xs) {
                    if let muted = output.muted {
                        NLIconButton(
                            muted ? .muted : .volume,
                            label: muted
                                ? String(localized: "outputs.unmute", defaultValue: "Unmute \(output.name)")
                                : String(localized: "outputs.mute", defaultValue: "Mute \(output.name)"),
                            kind: muted ? .secondary : .plain
                        ) { setLevel(OutputLevel(muted: !muted)) }
                            .accessibilityIdentifier("outputs.\(output.id).mute")
                    }
                    if let volume = output.volume { slider(volume) } else { Spacer(minLength: 0) }
                }
                .padding(.leading, output.muted == nil ? NLSpace.md : NLSpace.xs)
                .padding(.trailing, NLSpace.md)
                .padding(.bottom, NLSpace.xs)
            }
        }
    }

    private func slider(_ volume: UInt8) -> some View {
        Slider(
            value: Binding(
                get: { Double(volume) / 100 },
                set: { value in
                    let new = UInt8((min(max(value, 0), 1) * 100).rounded())
                    if new != volume { setLevel(OutputLevel(volume: new)) }
                }
            ), in: 0...1
        ) { Text(verbatim: String(localized: "outputs.volume", defaultValue: "Volume of \(output.name)")) }
            .tint(theme.colors.primary)
            .accessibilityValue(level ?? "")
            .frame(minHeight: NLSpace.target)
            .accessibilityIdentifier("outputs.\(output.id).volume")
    }

    private var level: String? {
        if output.muted == true { return String(localized: "controls.muted", defaultValue: "Muted") }
        return output.volume.map { (Double($0) / 100).formatted(.percent.precision(.fractionLength(0))) }
    }
}
