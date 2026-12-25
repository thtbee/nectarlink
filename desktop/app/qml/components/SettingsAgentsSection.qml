// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, AI agents: assistants that use your devices.
SettingsSection {
    required property Item page
    required property OnDemand sendFolderPicker

    settingsSection: "agents"
    iconPath: page.category("agents").icon
    title: page.sectionTitle("agents")
    subtitle: page.category("agents").subtitle
    groupLabel: page.groupLabelFor("agents")
    onePage: page.onePage
    shown: page.sectionShown("agents")
    isNew: page.newSections.indexOf("agents") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("agents")

    AgentsSection {
        width: parent.width
        onSendFolderRequested: sendFolderPicker.open()
    }
}
