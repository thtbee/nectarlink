// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import NectarlinkDesign
import SwiftUI
import UIKit

/// Settings for what PCs may see of this iPhone: its photos, or its contacts.
struct OnPCScreen: View {
    let thing: PCAccess.Thing
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var scenePhase
    @State private var isAsking = false

    private var access: PCAccess { model.access }

    var body: some View {
        NLScreen(title) {
            if access.isOn(thing), access.permission(thing) == .refused {
                NLNotice(
                    refused, kind: .warning, button: String(localized: "action.open_settings", defaultValue: "Open Settings"),
                    action: openSettings
                )
                .accessibilityIdentifier("on_pc.refused")
            }
            NLSection(footer: explanation) {
                NLToggleRow(switchTitle, isOn: isOn)
                    .disabled(isAsking)
                    .accessibilityIdentifier("on_pc.switch")
                if access.isOn(thing), access.permission(thing) == .limited {
                    NLRow(
                        String(localized: "on_pc.limited", defaultValue: "Only what you chose"),
                        subtitle: String(localized: "on_pc.limited_hint", defaultValue: "Change the choice in iPhone Settings."),
                        accessory: .external, action: openSettings
                    )
                }
            }
        }
        .onChange(of: scenePhase) { if scenePhase == .active { access.refresh() } }
    }

    private var isOn: Binding<Bool> {
        Binding {
            access.isOn(thing)
        } set: { on in
            guard on else {
                access.turnOff(thing)
                return
            }
            isAsking = true
            Task {
                await access.turnOn(thing)
                isAsking = false
            }
        }
    }

    private var title: String {
        switch thing {
        case .photos: String(localized: "on_pc.photos_title", defaultValue: "Photos on the PC")
        case .contacts: String(localized: "on_pc.contacts_title", defaultValue: "Contacts on the PC")
        }
    }

    private var switchTitle: String {
        switch thing {
        case .photos: String(localized: "on_pc.photos_switch", defaultValue: "Browse photos on the PC")
        case .contacts: String(localized: "on_pc.contacts_switch", defaultValue: "Show contacts on the PC")
        }
    }

    private var explanation: String {
        switch thing {
        case .photos:
            String(localized: "on_pc.photos_text", defaultValue: "Your PC can browse your photos while NectarLink is open. Deleting one asks on this iPhone each time.")
        case .contacts:
            String(localized: "on_pc.contacts_text", defaultValue: "Your PC can look up names and numbers while NectarLink is open.")
        }
    }

    private var refused: String {
        switch thing {
        case .photos: String(localized: "on_pc.photos_refused", defaultValue: "Photos are off for NectarLink in iPhone Settings.")
        case .contacts: String(localized: "on_pc.contacts_refused", defaultValue: "Contacts are off for NectarLink in iPhone Settings.")
        }
    }

    private func openSettings() {
        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
    }
}
