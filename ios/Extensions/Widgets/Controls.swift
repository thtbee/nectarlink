// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import NectarlinkShared
import SwiftUI
import WidgetKit

// The five Controls, for Control Center, the Lock Screen and the Action button. Each does
// one thing on one PC, chosen when it's added; with one PC there's nothing to choose.

/// Which PC a Control is for.
struct ChoosePC: ControlConfigurationIntent {
    static let title = LocalizedStringResource("control.choose_pc", defaultValue: "Choose a PC")

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?
}

/// Which tile a Control presses.
struct ChooseTile: ControlConfigurationIntent {
    static let title = LocalizedStringResource("control.choose_tile", defaultValue: "Choose a Deck tile")

    @Parameter(title: LocalizedStringResource("intent.tile", defaultValue: "Deck tile"))
    var tile: DeckTileEntity?
}

/// What a Control shows.
struct ControlState: Equatable, Sendable {
    var pc: PCEntity?
    /// Why the last tap didn't work, for a moment.
    var note: String?

    static func == (a: ControlState, b: ControlState) -> Bool {
        a.pc?.id == b.pc?.id && a.pc?.name == b.pc?.name && a.note == b.note
    }
}

struct PCControlProvider: AppIntentControlValueProvider {
    let control: String

    func previewValue(configuration: ChoosePC) -> ControlState {
        ControlState(pc: configuration.pc)
    }

    func currentValue(configuration: ChoosePC) async throws -> ControlState {
        // Named as it is now, and gone from here once it's unpaired.
        let snapshot = Snapshot.read()
        let pc = configuration.pc.map { chosen in snapshot?.pcs.first { $0.id == chosen.id }.map(PCEntity.init) ?? chosen }
        return ControlState(
            pc: pc ?? snapshot?.selectedPC.map(PCEntity.init),
            note: AppGroup.container.flatMap { ControlNotes(group: $0).read(control: control) }
        )
    }
}

/// A Control's second line: what it's doing, or why it didn't work.
private struct ControlLine: View {
    let isActive: Bool
    let doing: LocalizedStringResource
    let note: String?

    var body: some View {
        if isActive {
            Text(doing)
        } else if let note {
            Text(verbatim: note).controlWidgetStatus("\(note)")
        }
    }
}

struct LockControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: "app.nectarlink.control.lock", provider: PCControlProvider(control: "lock")) { state in
            ControlWidgetButton(action: LockPC(pc: state.pc)) {
                Label { Text(LocalizedStringResource("control.lock", defaultValue: "Lock \(state.pc?.name ?? "PC")")) } icon: { Image(systemName: "lock") }
            } actionLabel: { isActive in
                ControlLine(isActive: isActive, doing: LocalizedStringResource("control.locking", defaultValue: "Locking…"), note: state.note)
            }
        }
        .displayName(LocalizedStringResource("intent.lock", defaultValue: "Lock PC"))
        .description(LocalizedStringResource("intent.lock_about", defaultValue: "Locks your PC's screen."))
    }
}

struct WakeControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: "app.nectarlink.control.wake", provider: PCControlProvider(control: "wake")) { state in
            ControlWidgetButton(action: WakePC(pc: state.pc)) {
                Label { Text(LocalizedStringResource("control.wake", defaultValue: "Wake \(state.pc?.name ?? "PC")")) } icon: { Image(systemName: "power") }
            } actionLabel: { isActive in
                ControlLine(isActive: isActive, doing: LocalizedStringResource("control.waking", defaultValue: "Waking…"), note: state.note)
            }
        }
        .displayName(LocalizedStringResource("intent.wake", defaultValue: "Wake PC"))
        .description(LocalizedStringResource("intent.wake_about", defaultValue: "Wakes your PC when it's asleep or off. Your iPhone has to be on the same network."))
    }
}

struct RingControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: "app.nectarlink.control.ring", provider: PCControlProvider(control: "ring")) { state in
            ControlWidgetButton(action: RingPC(pc: state.pc)) {
                Label { Text(LocalizedStringResource("control.ring", defaultValue: "Ring \(state.pc?.name ?? "PC")")) } icon: {
                    Image(systemName: "bell.and.waves.left.and.right")
                }
            } actionLabel: { isActive in
                ControlLine(isActive: isActive, doing: LocalizedStringResource("control.calling", defaultValue: "Calling…"), note: state.note)
            }
        }
        .displayName(LocalizedStringResource("intent.ring", defaultValue: "Ring PC"))
        .description(LocalizedStringResource("intent.ring_about", defaultValue: "Makes your PC ring so you can find it. Again to stop it."))
    }
}

struct ClipboardControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: "app.nectarlink.control.clipboard", provider: PCControlProvider(control: "clipboard")) { state in
            ControlWidgetButton(action: SendClipboard(pc: state.pc)) {
                Label { Text(LocalizedStringResource("intent.clipboard", defaultValue: "Send clipboard")) } icon: { Image(systemName: "doc.on.clipboard") }
            } actionLabel: { isActive in
                ControlLine(isActive: isActive, doing: LocalizedStringResource("control.opening", defaultValue: "Opening…"), note: state.note)
            }
        }
        .displayName(LocalizedStringResource("intent.clipboard", defaultValue: "Send clipboard"))
        .description(LocalizedStringResource("intent.clipboard_about", defaultValue: "Opens NectarLink and puts what you copied on your PC's clipboard."))
    }
}

struct DeckTileControl: ControlWidget {
    struct Shown: Sendable {
        var tile: DeckTileEntity?
        var note: String?
    }

    struct Provider: AppIntentControlValueProvider {
        func previewValue(configuration: ChooseTile) -> Shown {
            Shown(tile: configuration.tile)
        }

        func currentValue(configuration: ChooseTile) async throws -> Shown {
            var tile = configuration.tile
            if let id = tile?.id, let now = try await DeckTileQuery().entities(for: [id]).first { tile = now }
            return Shown(tile: tile, note: AppGroup.container.flatMap { ControlNotes(group: $0).read(control: "tile") })
        }
    }

    var body: some ControlWidgetConfiguration {
        AppIntentControlConfiguration(kind: "app.nectarlink.control.tile", provider: Provider()) { shown in
            ControlWidgetButton(action: PressDeckTile(tile: shown.tile)) {
                Label {
                    if let tile = shown.tile { Text(verbatim: tile.label) } else { Text(LocalizedStringResource("intent.tile", defaultValue: "Deck tile")) }
                } icon: {
                    Image(systemName: shown.tile?.icon ?? "square.grid.2x2")
                }
            } actionLabel: { isActive in
                ControlLine(isActive: isActive, doing: LocalizedStringResource("control.sending", defaultValue: "Sending…"), note: shown.note)
            }
        }
        .displayName(LocalizedStringResource("intent.tile", defaultValue: "Deck tile"))
        .description(LocalizedStringResource("intent.press_about", defaultValue: "Does what a tile of your Deck does on your PC."))
        .promptsForUserConfiguration()
    }
}
