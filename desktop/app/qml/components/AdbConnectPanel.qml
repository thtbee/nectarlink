// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// On the adb page: has adb connect to the phone without a cable, and pair with it the first
// time, by the code the phone shows (#1804).
Card {
    id: panel
    property string deviceId
    property string deviceName
    // adb connects or pairs right now.
    property bool connecting: false
    // Why the last try didn't work, once it's over.
    property string failure: ""
    signal closed

    // What's wrong with what was typed.
    property string refusal: ""
    readonly property string problem: refusal.length > 0 ? refusal : connecting ? "" : failure
    onProblemChanged: {
        if (visible && problem.length > 0 && typeof problemText.Accessible.announce === "function")
            problemText.Accessible.announce(problem)
    }
    onDeviceIdChanged: clear()

    function clear() {
        refusal = ""
        code.text = ""
        address.text = ""
    }
    function connectNow() {
        if (!connecting)
            refusal = AdbCommands.connectPhone(deviceId, address.text)
    }
    function pairNow() {
        if (connecting)
            return
        refusal = AdbCommands.pairPhone(deviceId, code.text, address.text)
        // A code works once, and the address beside it goes with it.
        if (refusal.length === 0) {
            code.text = ""
            address.text = ""
        }
    }
    function focusCode() { code.focusField() }

    component Box: Rectangle {
        id: box
        property alias text: field.text
        property alias hint: field.hint
        property alias maximumLength: field.maximumLength
        property string fieldName: ""
        signal accepted
        function focusField() { field.forceActiveFocus() }
        // As tall as the buttons beside it.
        height: 40
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHighest
        border.width: field.activeFocus ? 2 : 1
        border.color: field.activeFocus ? Theme.primary : Theme.outlineVariant
        Field {
            id: field
            objectName: box.fieldName
            anchors.fill: parent
            anchors.margins: 11
            onTextEdited: panel.refusal = ""
            onAccepted: box.accepted()
        }
    }

    Column {
        width: parent.width
        spacing: 10
        Glides {}
        Item {
            width: parent.width
            height: Math.max(how.height, close.height)
            Txt {
                id: how
                anchors.left: parent.left
                anchors.right: close.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                elide: Text.ElideNone
                text: qsTr("In %1's Developer options, turn on Wireless debugging and open it. The first time, tap Pair device with pairing code there and type the code here.").arg(panel.deviceName)
            }
            IconButton {
                id: close
                objectName: "adbConnectClose"
                anchors.right: parent.right
                iconPath: Icons.close
                label: qsTranslate("SettingsPage", "Close")
                onClicked: panel.closed()
            }
        }
        Flow {
            width: parent.width
            spacing: 8
            Box {
                id: code
                width: Math.min(170, parent.width)
                fieldName: "adbPairingCode"
                hint: qsTr("Pairing code")
                maximumLength: 12
                onAccepted: panel.pairNow()
            }
            Box {
                id: address
                width: Math.min(250, parent.width)
                fieldName: "adbAddress"
                hint: qsTr("Address, if it isn't found")
                maximumLength: 60
                onAccepted: code.text.trim().length > 0 ? panel.pairNow() : panel.connectNow()
            }
            // With a code there, that's what comes first.
            Button {
                objectName: "adbPair"
                variant: code.text.trim().length > 0 ? "fill" : "tonal"
                enabled: code.text.trim().length > 0 && !panel.connecting
                text: qsTranslate("PairingPanel", "Pair")
                onClicked: panel.pairNow()
            }
            Button {
                objectName: "adbConnect"
                variant: "tonal"
                busy: panel.connecting
                text: qsTranslate("HdcControl", "Connect")
                onClicked: panel.connectNow()
            }
        }
        Txt {
            id: problemText
            objectName: "adbConnectProblem"
            visible: text.length > 0
            width: parent.width
            role: "bodySmall"
            color: Theme.error
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
            text: panel.problem
        }
    }
}
