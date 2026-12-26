// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkDesign
import SwiftUI

/// The questions people have about an app that iPhone pauses, answered in a line or two.
struct HelpScreen: View {
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL

    var body: some View {
        NLScreen(String(localized: "help.title", defaultValue: "Help")) {
            NLSection {
                answer(
                    String(localized: "help.offline_q", defaultValue: "Why does my PC say my iPhone is asleep?"),
                    String(localized: "help.offline_a", defaultValue: "iPhone pauses NectarLink a few seconds after you leave it. That's normal. It connects again when you open it.")
                )
                answer(
                    String(localized: "help.waits_q", defaultValue: "I sent something from my PC. Where is it?"),
                    String(localized: "help.waits_a", defaultValue: "Open NectarLink and it arrives. Files and links wait two weeks, copied text and pictures a day.")
                )
                answer(
                    String(localized: "help.clipboard_q", defaultValue: "Why isn't what I copy sent by itself?"),
                    String(localized: "help.clipboard_a", defaultValue: "iPhone lets an app read the clipboard only when you tap Paste. Use the Paste button on Home, or the Send clipboard button in Control Center.")
                )
                answer(
                    String(localized: "help.big_q", defaultValue: "Can I leave the app while a large file is sent?"),
                    String(localized: "help.big_a", defaultValue: "Yes. iPhone shows its progress and goes on. Don't swipe NectarLink away in the app switcher: that stops it.")
                )
                answer(
                    String(localized: "help.wake_q", defaultValue: "Wake doesn't start my PC."),
                    String(localized: "help.wake_a", defaultValue: "Turn on Wake-on-LAN in your PC's BIOS and for its network adapter. It works best over a cable, and only while your iPhone is on the same network.")
                )
            }
            NLSection {
                NLRow(String(localized: "doctor.title", defaultValue: "Connection Doctor"), icon: .doctor, accessory: .forward) { router.open(.doctor) }
                NLRow(String(localized: "report.title", defaultValue: "Report a problem"), icon: .report, accessory: .forward) { router.open(.report) }
                NLRow("nectarlink.org", icon: .language, accessory: .external) { openURL(WebPages.home) }
            }
        }
    }

    private func answer(_ question: String, _ text: String) -> some View { HelpAnswer(question: question, answer: text) }
}

private struct HelpAnswer: View {
    let question: String
    let answer: String
    @State private var isOpen = false
    @Environment(\.nlTheme) private var theme

    var body: some View {
        DisclosureGroup(isExpanded: $isOpen) {
            NLText(answer, .callout)
                .foregroundStyle(theme.ink(.card).secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, NLSpace.xs)
        } label: {
            NLText(question, .body).foregroundStyle(theme.ink(.card).text).multilineTextAlignment(.leading)
        }
        // The chevron, like the ones in the rows below.
        .foregroundStyle(theme.ink(.card).secondary)
        .tint(theme.ink(.card).secondary)
        .padding(.horizontal, NLSpace.md)
        .padding(.vertical, NLSpace.sm)
        .frame(minHeight: 52)
    }
}
