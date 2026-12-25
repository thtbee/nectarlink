// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Install on a phone: the phone app over a USB cable, loaded only while shown.
SettingsSection {
    required property Item page

    settingsSection: "install_phone"
    iconPath: page.category("install_phone").icon
    title: page.sectionTitle("install_phone")
    subtitle: page.category("install_phone").subtitle
    groupLabel: page.groupLabelFor("install_phone")
    onePage: page.onePage
    shown: page.sectionShown("install_phone")
    isNew: page.newSections.indexOf("install_phone") >= 0
    prefetch: page.buildRest
    onToggled: page.toggleSection("install_phone")

    Loader {
        active: page.active && page.sectionShown("install_phone")
        visible: active
        width: parent.width
        sourceComponent: Component {
            PhoneInstallPane { width: parent ? parent.width : 0 }
        }
    }
}
