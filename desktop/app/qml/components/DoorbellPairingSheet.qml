// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// An iPhone that sets the doorbell up pairs over Bluetooth, and both show a
// number (Linux; Windows and macOS ask by themselves). Opens and closes by
// itself with IphoneBluetooth.pairing.
Sheet {
    id: sheet
    objectName: "doorbellPairingSheet"
    cardWidth: 420

    // { device, code }, or null while nothing asks.
    readonly property var question: {
        try { return JSON.parse(IphoneBluetooth.pairing || "null") } catch (e) { return null }
    }
    // As they were, while the sheet closes.
    property string code: ""
    property string name: ""

    onQuestionChanged: follows()
    Component.onCompleted: follows()
    function follows() {
        if (question !== null) {
            code = question.code
            const row = DeviceList.rowOf(question.device)
            name = row >= 0 ? DeviceList.deviceNameAt(row) : qsTr("this iPhone")
        }
        opened = question !== null
    }
    onDismissed: if (question !== null) IphoneBluetooth.answerPairing(false)

    Column {
        width: parent.width
        spacing: 14
        Txt {
            objectName: "pairingTitle"
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: qsTr("Pair %1 over Bluetooth").arg(sheet.name)
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: sheet.code.length > 0 ? qsTr("Does the iPhone show this number?") : qsTr("It asks so this PC can wake NectarLink on it.")
        }
        CodeDigits {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: sheet.code.length > 0
            code: sheet.code
        }
    }

    footer: Item {
        anchors.fill: parent
        Row {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                objectName: "pairingNo"
                variant: "text"
                text: sheet.code.length > 0 ? qsTr("It's another number") : qsTr("Cancel")
                onClicked: IphoneBluetooth.answerPairing(false)
            }
            Button {
                objectName: "pairingYes"
                // The question may have come up under the pointer.
                armAfterMs: 500
                text: sheet.code.length > 0 ? qsTr("Same number") : qsTr("Pair")
                onClicked: IphoneBluetooth.answerPairing(true)
            }
        }
    }
}
