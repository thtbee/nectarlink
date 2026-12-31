// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import NectarlinkDesign

/// How a Deck tile looks and what it says, from what the PC sent (`docs/protocol/deck.md`).
extension DeckTile {
    /// It ends what's going on at the PC, so it asks first.
    enum Power { case restart, shutDown }

    var power: Power? {
        switch kind {
        case "restart_pc": .restart
        case "shut_down_pc": .shutDown
        default: nil
        }
    }

    /// It runs a command written on the PC, which the PC allows each phone by itself.
    var runsCommands: Bool { needsCommands || kind == "run_command" }

    /// The label. The PC sends the ones it made up itself in English, whatever the iPhone speaks.
    var shownLabel: String {
        switch label {
        case "Play / pause": String(localized: "deck.play_pause", defaultValue: "Play / pause")
        case "Previous": String(localized: "deck.previous", defaultValue: "Previous")
        case "Next": String(localized: "deck.next", defaultValue: "Next")
        case "Volume down": String(localized: "deck.volume_down", defaultValue: "Volume down")
        case "Volume up": String(localized: "deck.volume_up", defaultValue: "Volume up")
        case "Mute audio": String(localized: "deck.mute", defaultValue: "Mute audio")
        case "Mic mute": String(localized: "deck.mute_mic", defaultValue: "Mic mute")
        case "Show desktop": String(localized: "deck.show_desktop", defaultValue: "Show desktop")
        case "Switch window": String(localized: "deck.switch_window", defaultValue: "Switch window")
        case "Screenshot": String(localized: "deck.screenshot", defaultValue: "Screenshot")
        case "Lock PC": String(localized: "deck.lock", defaultValue: "Lock PC")
        case "Turn the screens off": String(localized: "deck.screen_off", defaultValue: "Turn the screens off")
        case "Restart": String(localized: "deck.restart", defaultValue: "Restart")
        case "Shut down": String(localized: "deck.shut_down", defaultValue: "Shut down")
        case "Macro": String(localized: "deck.macro", defaultValue: "Macro")
        case "Zoom in": String(localized: "deck.zoom_in", defaultValue: "Zoom in")
        case "Zoom out": String(localized: "deck.zoom_out", defaultValue: "Zoom out")
        case "Magnifier off": String(localized: "deck.zoom_off", defaultValue: "Magnifier off")
        default: label
        }
    }

    /// Whether what it switches is on at the PC.
    func isOn(_ state: DeckState?) -> Bool {
        guard let state else { return false }
        return switch kind {
        case "toggle": state.togglesOn.contains(id)
        case "media_play_pause": state.playing
        case "volume_mute": state.muted
        case "mic_mute": state.micMuted == true
        default: false
        }
    }

    /// What the PC says about what it switches.
    func liveText(_ state: DeckState?) -> String? {
        guard let state else { return nil }
        switch kind {
        case "toggle":
            return isOn(state) ? String(localized: "deck.on", defaultValue: "On") : String(localized: "deck.off", defaultValue: "Off")
        case "media_play_pause":
            return state.playing
                ? String(localized: "deck.playing", defaultValue: "Playing")
                : String(localized: "deck.paused", defaultValue: "Paused")
        case "volume_mute":
            return state.muted ? Self.muted : (Double(state.volume) / 100).formatted(.percent.precision(.fractionLength(0)))
        case "mic_mute":
            return state.micMuted.map { $0 ? Self.muted : String(localized: "deck.live", defaultValue: "Live") }
        default:
            return nil
        }
    }

    private static var muted: String { String(localized: "deck.muted", defaultValue: "Muted") }

    func shownIcon(_ state: DeckState?) -> NLIcon {
        if kind == "media_play_pause", state?.playing == true { return .pause }
        if kind == "mic_mute", state?.micMuted == true { return .micOff }
        if kind == "volume_mute", state?.muted == true { return .muted }
        return switch icon {
        case "play": .play
        case "pause": .pause
        case "skip_next": .next
        case "skip_previous": .previous
        case "volume_up": .volumeUp
        case "volume_down": .volumeDown
        case "volume_off": .muted
        case "mic": .mic
        case "mic_off": .micOff
        case "lock": .lock
        case "desktop": .desktop
        case "switch_window": .windows
        case "screenshot": .screenshot
        case "shortcut": .command
        case "globe": .language
        case "text": .text
        case "app": .app
        case "terminal": .terminal
        case "sparkle": .sparkle
        case "star": .star
        case "power": .wake
        case "restart": .restart
        case "bolt": .bolt
        case "toggle": .toggle
        case "zoom_in": .zoomIn
        case "zoom_out": .zoomOut
        case "magnifier_off": .zoomOff
        default: .deck
        }
    }
}

extension DeckPage {
    var shownName: String {
        id == "main" && name == "Main" ? String(localized: "deck.main", defaultValue: "Main") : name
    }
}
