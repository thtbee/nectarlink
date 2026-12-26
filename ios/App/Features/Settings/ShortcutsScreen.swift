// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AppIntents
import NectarlinkDesign
import SwiftUI

/// How to have NectarLink in Control Center, on the Action button and in Shortcuts.
struct ShortcutsScreen: View {
    var body: some View {
        NLScreen(String(localized: "shortcuts.title", defaultValue: "Shortcuts and Controls")) {
            NLSection(
                String(localized: "shortcuts.control_center", defaultValue: "Control Center"),
                footer: String(localized: "shortcuts.control_center_why", defaultValue: "There are buttons to lock, wake or ring your PC, to press a Deck tile, and to send what you copied. They work on the Lock Screen too, after Face ID.")
            ) {
                step(1, String(localized: "shortcuts.cc_1", defaultValue: "Open Control Center and touch and hold an empty spot."))
                step(2, String(localized: "shortcuts.cc_2", defaultValue: "Tap Add a Control and search for NectarLink."))
                step(3, String(localized: "shortcuts.cc_3", defaultValue: "Pick a button, then choose which PC it's for."))
            }
            NLSection(
                String(localized: "shortcuts.action_button", defaultValue: "Action button"),
                footer: String(localized: "shortcuts.action_button_why", defaultValue: "On iPhones that have one, above the volume buttons.")
            ) {
                step(1, String(localized: "shortcuts.ab_1", defaultValue: "In iPhone Settings, open Action Button."))
                step(2, String(localized: "shortcuts.ab_2", defaultValue: "Swipe to Controls or Shortcut and pick one from NectarLink."))
            }
            NLSection(
                String(localized: "shortcuts.app", defaultValue: "Shortcuts"),
                footer: String(localized: "shortcuts.app_why", defaultValue: "Send text, files or a link, lock or wake your PC: use them in your own shortcuts, in automations, or ask Siri.")
            ) {
                ShortcutsLink()
                    .shortcutsLinkStyle(.automaticOutline)
                    .frame(maxWidth: .infinity)
                    .padding(NLSpace.md)
                    .accessibilityIdentifier("shortcuts.link")
            }
        }
    }

    private func step(_ number: Int, _ text: String) -> some View {
        NumberedStep(number: number, text: text)
    }
}

struct NumberedStep: View {
    let number: Int
    let text: String
    @Environment(\.nlTheme) private var theme
    @ScaledMetric(relativeTo: .body) private var size: CGFloat = 26

    var body: some View {
        let ink = theme.ink(.card)
        HStack(alignment: .firstTextBaseline, spacing: NLSpace.sm) {
            NLText(number.formatted(), .callout)
                .foregroundStyle(ink.onTile)
                .frame(minWidth: size, minHeight: size)
                .background { Circle().fill(ink.tile) }
            NLText(text, .body).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, NLSpace.md)
        .padding(.vertical, NLSpace.sm)
        .accessibilityElement(children: .combine)
    }
}
