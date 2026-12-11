// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Settings › Control › a HarmonyOS phone (#541): control its mirrored screen
// through Huawei's HDC tool. Only for phones that can't take this PC's input
// themselves (HarmonyOS 5 and later); off by default. The user picks the hdc
// program and which phone HDC should reach, then tries it with Test.
Column {
    id: root

    property string deviceId
    property string deviceName
    // This phone's HDC state from `Mirror.hdc`, or null when HDC doesn't apply.
    readonly property var hdc: {
        try {
            return JSON.parse(Mirror.hdc || "{}")[root.deviceId] || null
        } catch (e) {
            return null
        }
    }
    readonly property bool on: hdc !== null && hdc.enabled === true
    readonly property string busy: hdc !== null ? (hdc.busy || "") : ""
    readonly property var targets: hdc !== null && Array.isArray(hdc.targets) ? hdc.targets : null
    // For tests.
    readonly property alias picker: programPicker
    readonly property alias addressField: addressEdit

    visible: hdc !== null
    width: parent ? parent.width : 0

    Divider { width: parent.width }
    ListRow {
        width: parent.width
        objectName: "hdcRow"
        iconPath: StrokeIcons.terminal
        title: qsTr("Control with HDC (HarmonyOS)")
        description: qsTr("Lets this PC tap and type on %1 through Huawei's HDC tool. It's slow (about a fifth of a second per tap) and a drag happens when you let go. Needs USB or wireless debugging on the phone.").arg(root.deviceName)
        Toggle {
            label: qsTr("Control with HDC (HarmonyOS)")
            checked: root.on
            onToggled: (on) => Mirror.setHdcEnabled(root.deviceId, on)
        }
    }

    Column {
        width: parent.width
        visible: root.on

        Divider { width: parent.width }
        ListRow {
            width: parent.width
            title: qsTr("HDC program")
            description: root.hdc !== null && root.hdc.program.length > 0
                ? root.hdc.program
                : qsTr("Pick the hdc program from Huawei's command-line tools.")
            Button {
                variant: "tonal"
                size: "sm"
                text: qsTr("Choose…")
                onClicked: programPicker.open()
            }
        }

        Divider { width: parent.width }
        ListRow {
            id: phoneRow
            width: parent.width
            title: qsTr("Phone")
            description: root.hdc !== null && root.hdc.target.length > 0
                ? root.hdc.target
                : qsTr("Not chosen yet. Refresh to see the phones HDC finds.")
            Button {
                objectName: "hdcRefresh"
                variant: "tonal"
                size: "sm"
                text: qsTr("Refresh")
                busy: root.busy === "listing"
                enabled: root.busy.length === 0 && root.hdc !== null && root.hdc.program.length > 0
                onClicked: Mirror.refreshHdcTargets(root.deviceId)
            }
        }
        // The phones HDC lists, once asked.
        Item {
            visible: root.targets !== null
            width: parent.width
            height: visible ? targetsColumn.implicitHeight + 12 : 0
            Column {
                id: targetsColumn
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.right: parent.right
                anchors.rightMargin: 16
                spacing: 6
                Txt {
                    visible: root.targets !== null && root.targets.length === 0
                    width: parent.width
                    wrapMode: Text.Wrap
                    role: "bodySmall"
                    muted: true
                    text: qsTr("HDC sees no phones. Check the cable, and that USB debugging is on.")
                }
                Segmented {
                    objectName: "hdcTargets"
                    visible: root.targets !== null && root.targets.length > 0
                    maxWidth: targetsColumn.width
                    options: (root.targets || []).map(t => ({ value: t, label: t }))
                    value: root.hdc !== null ? root.hdc.target : ""
                    onPicked: (target) => Mirror.setHdcTarget(root.deviceId, target)
                }
            }
        }

        Divider { width: parent.width }
        ListRow {
            width: parent.width
            title: qsTr("Wireless")
            description: qsTr("The address the phone shows for wireless debugging, like 192.168.1.20:5555.")
            Row {
                spacing: 8
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 180
                    height: 32
                    radius: Theme.radiusSm
                    color: Theme.surfaceContainerHighest
                    border.width: addressEdit.activeFocus ? 2 : 1
                    border.color: addressEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                    TextInput {
                        id: addressEdit
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        verticalAlignment: TextInput.AlignVCenter
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        font.family: Theme.fontMono
                        font.pixelSize: Theme.textPx(12)
                        renderType: Theme.textRenderType
                        maximumLength: 64
                        Accessible.name: qsTr("Phone's wireless debugging address")
                        onAccepted: connectButton.clicked()
                    }
                }
                Button {
                    id: connectButton
                    objectName: "hdcConnect"
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Connect")
                    busy: root.busy === "connecting"
                    enabled: root.busy.length === 0 && addressEdit.text.trim().length > 0
                        && root.hdc !== null && root.hdc.program.length > 0
                    onClicked: Mirror.addHdcWireless(root.deviceId, addressEdit.text.trim())
                }
            }
        }

        Divider { width: parent.width }
        ListRow {
            width: parent.width
            title: qsTr("Test")
            description: qsTr("Presses Home on %1.").arg(root.deviceName)
            Button {
                objectName: "hdcTest"
                variant: "tonal"
                size: "sm"
                text: qsTr("Test")
                busy: root.busy === "testing"
                enabled: root.busy.length === 0 && root.hdc !== null
                    && root.hdc.program.length > 0 && root.hdc.target.length > 0
                onClicked: Mirror.testHdc(root.deviceId)
            }
        }
    }

    // The last test or problem, said where the setup is (also when it's off:
    // a program that couldn't be used says why).
    Txt {
        objectName: "hdcResult"
        visible: root.hdc !== null && root.hdc.result !== null && root.hdc.result !== undefined
        x: 16
        width: parent.width - 32
        bottomPadding: 12
        wrapMode: Text.Wrap
        role: "bodySmall"
        color: visible && root.hdc.result.ok ? Theme.surfaceContentVariant : Theme.error
        text: visible ? root.hdc.result.text : ""
        Accessible.role: Accessible.AlertMessage
        Accessible.name: text
    }

    FileDialog {
        id: programPicker
        title: qsTr("Choose the hdc program")
        fileMode: FileDialog.OpenFile
        nameFilters: Qt.platform.os === "windows"
            ? [qsTr("hdc (hdc.exe)"), qsTr("All files (*)")]
            : [qsTr("hdc (hdc)"), qsTr("All files (*)")]
        onAccepted: Mirror.setHdcProgram(root.deviceId, selectedFile.toString())
    }
}
