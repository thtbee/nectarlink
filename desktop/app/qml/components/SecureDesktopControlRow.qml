// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › Control (Windows, phones and tablets): opt-in toggle allowing
// this paired phone to view and click Windows admin prompts and the lock
// screen via an end-to-end authenticated SYSTEM helper. Default OFF; turning
// it on or off asks Windows for administrator approval.
Column {
    id: row
    property string deviceId: ""
    property bool isPc: false
    property string note: ""

    readonly property bool shown: Qt.platform.os === "windows" && !isPc && deviceId.length > 0
    readonly property var toggles: AppController.capsRevision >= 0 && AppController.togglesRevision >= 0
                                   ? AppController.deviceToggles(deviceId) : []
    readonly property var remoteItem: toggles.find(t => t.name === "remote_input")
    readonly property bool remoteOn: remoteItem !== undefined && Boolean(remoteItem.on)
    readonly property bool needsProtectedFolder: Qt.platform.os === "windows"
                                                 && AppController.togglesRevision >= 0
                                                 && AppController.secureDesktopNeedsProtectedFolder()
    readonly property bool allowed: shown && AppController.togglesRevision >= 0
                                    && AppController.secureDesktopEnabled(deviceId)

    visible: shown
    width: parent ? parent.width : 0

    Divider {
        visible: row.shown
        width: parent.width
    }

    ListRow {
        id: secureDesktopRow
        objectName: "secureDesktopRow"
        visible: row.shown
        width: parent.width
        iconPath: StrokeIcons.shield
        title: qsTranslate("SettingsPage", "Let my phone use admin prompts and the lock screen")
        description: row.needsProtectedFolder
            ? qsTranslate("SettingsPage", "Needs NectarLink in an administrator-only folder such as Program Files. Reinstall it there to use this; your settings and pairings stay.")
            : (!row.remoteOn
                ? qsTranslate("SettingsPage", "Turn on Remote mouse, keyboard & Deck above first. Turning this on asks Windows for administrator approval.")
                : qsTranslate("SettingsPage", "Let this phone view and click Windows admin prompts and the lock screen after you tap Allow control on the phone. Turning this on asks Windows for administrator approval."))
        Toggle {
            id: secureDesktopToggle
            objectName: "secureDesktopToggle"
            label: qsTranslate("SettingsPage", "Let my phone use admin prompts and the lock screen")
            confirmTimeout: 65000
            checked: row.allowed
            // Always allow turning off even if Remote mouse, keyboard & Deck was turned off later.
            enabled: (!row.needsProtectedFolder && row.remoteOn) || checked
            onToggled: (on) => {
                row.note = ""
                AppController.setSecureDesktopEnabled(row.deviceId, on)
            }
            Connections {
                target: AppController
                function onSecureDesktopResult(device, result) {
                    if (device !== row.deviceId)
                        return
                    if (result === "ok") {
                        row.note = ""
                    } else if (result === "declined") {
                        secureDesktopToggle.reject(qsTranslate("SettingsPage", "Administrator approval was cancelled."))
                        row.note = qsTranslate("SettingsPage", "Windows administrator approval is needed to change this setting.")
                    } else if (result === "needs_protected_folder") {
                        secureDesktopToggle.reject(qsTranslate("SettingsPage", "Needs NectarLink in Program Files."))
                        row.note = qsTranslate("SettingsPage", "Reinstall NectarLink in Program Files to use this setting.")
                    } else {
                        secureDesktopToggle.reject(qsTranslate("SettingsPage", "Couldn't change this setting."))
                        row.note = qsTranslate("SettingsPage", "Couldn't change this setting. Try again.")
                    }
                }
            }
        }
    }

    Txt {
        id: secureDesktopNote
        objectName: "secureDesktopNote"
        visible: row.shown && row.note.length > 0
        width: parent.width
        leftPadding: 34
        bottomPadding: 8
        wrapMode: Text.WordWrap
        role: "bodySmall"
        muted: true
        text: row.note
    }
}
