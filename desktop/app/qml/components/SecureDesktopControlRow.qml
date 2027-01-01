// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Control (Windows, phones and tablets): lets this phone see
// Windows' administrator prompts and answer Yes or No. Off by default. Turning
// it on asks Windows for permission, then shows a code on a screen of its own
// for the user to type on the phone; turning it off asks Windows again. Its
// strings stay in Settings' context, like the rows beside it.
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

    // What a result from the bridge says, or "" when there's nothing to say.
    function outcomeText(result) {
        switch (result) {
        case "ok":
            return ""
        case "declined":
            return qsTranslate("SettingsPage", "Cancelled. Nothing changed.")
        case "needs_protected_folder":
            return qsTranslate("SettingsPage", "Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
        case "needs_admin_account":
            return qsTranslate("SettingsPage", "Needs an administrator account that gets Yes or No prompts.")
        case "code_mismatch":
            return qsTranslate("SettingsPage", "The code didn't match. Try again.")
        case "phone_unavailable":
            return qsTranslate("SettingsPage", "Connect the phone and open NectarLink on it, then try again.")
        case "phone_cant":
            return qsTranslate("SettingsPage", "This phone needs the newest NectarLink, Android 11 or later and a fingerprint that Android counts as strong.")
        case "interrupted":
            return qsTranslate("SettingsPage", "Setup stopped because something else took over the screen. Try again.")
        default:
            return qsTranslate("Toggle", "Couldn't change this. Try again.")
        }
    }

    visible: shown
    width: parent ? parent.width : 0

    Divider {
        visible: row.shown
        width: parent.width
    }

    Glides {}
    ListRow {
        id: secureDesktopRow
        objectName: "secureDesktopRow"
        visible: row.shown
        width: parent.width
        iconPath: StrokeIcons.shield
        newKey: "admin-prompts"
        title: qsTranslate("SettingsPage", "Answer administrator prompts from the phone")
        description: row.needsProtectedFolder && Updater.onlyMe
            ? qsTranslate("SettingsPage", "Needs NectarLink installed for everyone on this PC. Your settings and pairings stay.")
            : row.needsProtectedFolder
            ? qsTranslate("SettingsPage", "Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
            : (!row.remoteOn
                ? qsTranslate("SettingsPage", "Turn on Remote mouse, keyboard and Deck first.")
                : qsTranslate("SettingsPage", "See Windows' administrator prompts on this phone and answer Yes or No there. Each Yes needs your fingerprint. The phone also sees the PC's screen behind the prompt, even with screen sharing off."))
        Row {
            spacing: 8
            Button {
                objectName: "secureDesktopForEveryone"
                visible: row.needsProtectedFolder && Updater.onlyMe
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                enabled: !Updater.updateBusy
                text: qsTranslate("SettingsPage", "Install for everyone…")
                onClicked: Updater.installForEveryone()
            }
            Toggle {
                id: secureDesktopToggle
                objectName: "secureDesktopToggle"
                anchors.verticalCenter: parent.verticalCenter
                label: qsTranslate("SettingsPage", "Answer administrator prompts from the phone")
                // Windows' prompt and typing the code (up to three) can take a few minutes.
                confirmTimeout: 500000
                checked: row.allowed
                // Turning it off always works, even after remote control went off.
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
                        const text = row.outcomeText(result)
                        row.note = text
                        if (text.length > 0)
                            secureDesktopToggle.reject(text)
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
