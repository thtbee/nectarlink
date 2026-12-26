// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents

/// The ready-made shortcuts: in the Shortcuts app, in Spotlight and for Siri, as soon as the
/// app is installed.
struct AppShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: SendFilesToPC(), phrases: ["Send files with \(.applicationName)", "Send files to my PC with \(.applicationName)"],
            shortTitle: LocalizedStringResource("shortcut.files", defaultValue: "Send to PC"), systemImageName: "paperplane"
        )
        AppShortcut(
            intent: SendClipboard(), phrases: ["Send my clipboard with \(.applicationName)", "Send clipboard to my PC with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.clipboard", defaultValue: "Send clipboard"), systemImageName: "doc.on.clipboard"
        )
        AppShortcut(
            intent: LockPC(), phrases: ["Lock my PC with \(.applicationName)", "Lock \(\.$pc) with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.lock", defaultValue: "Lock PC"), systemImageName: "lock"
        )
        AppShortcut(
            intent: WakePC(), phrases: ["Wake my PC with \(.applicationName)", "Wake \(\.$pc) with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.wake", defaultValue: "Wake PC"), systemImageName: "power"
        )
        AppShortcut(
            intent: RingPC(), phrases: ["Ring my PC with \(.applicationName)", "Find my PC with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.ring", defaultValue: "Ring PC"), systemImageName: "bell.and.waves.left.and.right"
        )
        AppShortcut(
            intent: PressDeckTile(), phrases: ["Press \(\.$tile) with \(.applicationName)", "Press a Deck tile with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.press", defaultValue: "Press Deck tile"), systemImageName: "square.grid.2x2"
        )
        AppShortcut(
            intent: SendText(), phrases: ["Send text with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.text", defaultValue: "Send text to PC"), systemImageName: "text.alignleft"
        )
        AppShortcut(
            intent: OpenLinkOnPC(), phrases: ["Open a link on my PC with \(.applicationName)"],
            shortTitle: LocalizedStringResource("intent.link", defaultValue: "Open link on PC"), systemImageName: "link"
        )
    }
}
