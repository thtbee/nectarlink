// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Permissions: what your devices and this PC allow.
SettingsSection {
    required property Item page
    required property SettingsLogic settingsLogic

    settingsSection: "permissions"
    iconPath: page.category("permissions").icon
    title: page.sectionTitle("permissions")
    subtitle: page.category("permissions").subtitle
    groupLabel: page.groupLabelFor("permissions")
    onePage: page.onePage
    shown: page.sectionShown("permissions")
    isNew: page.newSections.indexOf("permissions") >= 0
    chipKind: page.statusOf("permissions").kind
    chipText: page.statusOf("permissions").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("permissions")

    PermissionsSection {
        width: parent.width
        logic: settingsLogic
    }
}
