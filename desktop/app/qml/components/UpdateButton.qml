// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The title bar's Update, while a new version waits. It does what Settings ›
// Updates does, and shows how far the download is in place of its text. When
// it fails, the app says why and the button is back.
IconButton {
    id: button
    objectName: "updateButton"
    visible: Updater.canUpdate && Updater.updateVersion.length > 0
    compact: true
    filled: true
    busy: Updater.updateBusy
    text: qsTranslate("SettingsPage", "Update")
    label: qsTranslate("SettingsPage", "Update to %1").arg(Updater.updateVersion)
    onClicked: Updater.installUpdate()

    ProgressBar {
        objectName: "updateProgress"
        anchors.centerIn: parent
        width: parent.width - 28
        visible: button.busy
        value: Math.max(0, Updater.updateProgress)
        // Its size isn't known yet, or it's downloaded and installs.
        indeterminate: Updater.updateProgress < 0
        fill: button.iconColor
        color: Qt.rgba(fill.r, fill.g, fill.b, 0.3)
        label: qsTranslate("SettingsPage", "Update download")
    }
}
