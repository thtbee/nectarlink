// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// Walkthrough step 5: what's shared, with the phone's own switches. Before a
// phone is paired, what's on by default can already be turned off for it
// (FirstPhoneSharing); what's off waits until there's a phone to ask.
GridLayout {
    id: share
    required property Item walkthrough
    readonly property bool paired: walkthrough.hasPairedDevice

    Layout.fillWidth: true
    visible: walkthrough.step === 4
    columns: width >= 480 ? 2 : 1
    columnSpacing: 16
    rowSpacing: 16

    FirstPhoneSharing { id: firstPhone }

    // Without what an iPhone can't do, once one is paired.
    readonly property var needs: ({ notifications: "notifications.mirror", messages: "messages.sms", calls: "calls.alerts",
                                    pc_mirror: "mirror.windows", pc_folders: "remote.pc_files" })
    function offered(rows) {
        const id = share.paired ? (walkthrough.activeDeviceId || "") : ""
        if (AppController.capsRevision < 0 || !Iphone.is(id))
            return rows
        return rows.filter(row => !needs[row.key] || !Iphone.out(AppController.featureState(id, needs[row.key])))
    }

    component Choices: Rectangle {
        id: choices
        property string title
        property string note
        property var rows: []
        // A row's switch: whether it can be used, how it stands, and a change.
        property bool usable: true
        property var isOn: (key) => false
        signal changed(string key, bool on)

        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        implicitWidth: 260
        implicitHeight: rowsColumn.implicitHeight + 28
        radius: Theme.radiusLg
        color: Theme.cardColor
        border.width: 1
        border.color: Theme.outlineVariant

        ColumnLayout {
            id: rowsColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 14
            spacing: 8

            Txt {
                Layout.fillWidth: true
                text: choices.title
                role: "title"
                wrapMode: Text.WordWrap
                Accessible.role: Accessible.Heading
            }
            Repeater {
                model: choices.rows
                delegate: RowLayout {
                    id: choice
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 10
                    Txt {
                        Layout.fillWidth: true
                        text: choice.modelData.label
                        role: "body"
                        wrapMode: Text.WordWrap
                        opacity: choices.usable ? 1 : 0.6
                    }
                    Toggle {
                        objectName: "share_" + choice.modelData.key
                        label: choice.modelData.label
                        enabled: choices.usable
                        checked: choices.isOn(choice.modelData.key)
                        onToggled: (on) => choices.changed(choice.modelData.key, on)
                    }
                }
            }
            Txt {
                Layout.fillWidth: true
                visible: text.length > 0
                text: choices.note
                role: "caption"
                muted: true
                wrapMode: Text.WordWrap
            }
        }
    }

    Choices {
        title: qsTranslate("WalkthroughPage", "On by default")
        rows: share.offered([
            { key: "notifications", label: qsTranslate("WalkthroughPage", "Notifications") },
            { key: "clipboard", label: qsTranslate("WalkthroughPage", "Clipboard") },
            { key: "files", label: qsTranslate("WalkthroughPage", "Send files") },
            { key: "media", label: qsTranslate("WalkthroughPage", "Now playing") },
            { key: "messages", label: qsTranslate("WalkthroughPage", "Messages") },
            { key: "calls", label: qsTranslate("WalkthroughPage", "Calls") }
        ])
        note: share.paired ? "" : qsTranslate("WalkthroughPage", "What you turn off here stays off for the first phone you pair.")
        isOn: (key) => share.paired ? share.walkthrough.isDeviceToggleOn(key) : firstPhone.isOn(key)
        onChanged: (key, on) => {
            if (share.paired)
                share.walkthrough.setDeviceToggleValue(key, on)
            else
                firstPhone.set(key, on)
        }
    }
    Choices {
        title: qsTranslate("WalkthroughPage", "Off until you turn them on")
        rows: share.offered([
            // A Mac can't share its screen, as in Settings.
            { key: "pc_mirror", platforms: ["windows", "linux"], label: qsTranslate("WalkthroughPage", "See this PC's screen") },
            { key: "remote_input", label: qsTranslate("WalkthroughPage", "Control this PC") },
            // Not `storage`: on a PC that one shows the phone's files here.
            { key: "pc_folders", label: qsTranslate("WalkthroughPage", "Open this PC's folders") }
        ].filter(row => row.platforms === undefined || row.platforms.includes(Qt.platform.os)))
        usable: share.paired
        note: share.paired ? qsTranslate("WalkthroughPage", "Your phone can ask for these later too.")
                           : qsTranslate("WalkthroughPage", "Pair a phone first. It can ask for these later too.")
        // The PC's folders also need "Your PC in your pocket", for all devices at once: turned
        // on along with this phone's switch, and left on, since other devices may use it.
        isOn: (key) => share.paired && share.walkthrough.isDeviceToggleOn(key)
            && (key !== "pc_folders" || Preferences.sharePcStorage)
        onChanged: (key, on) => {
            if (key === "pc_folders" && on)
                Preferences.sharePcStorage = true
            share.walkthrough.setDeviceToggleValue(key, on)
        }
    }
}
