// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before files go to a LocalSend device that takes them unencrypted.
Sheet {
    id: sheet

    property string deviceName: ""
    property var accepted: null
    cardWidth: 420
    function ask(name, then) {
        deviceName = name
        accepted = then
        open()
    }
    Column {
        width: parent.width
        spacing: 16
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "Send without encryption?")
            role: "headline"
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "%1 doesn't encrypt what you send. Anyone on this network could read the files. In LocalSend on that device, turn on Encryption to avoid this.").arg(sheet.deviceName)
        }
        Row {
            anchors.right: parent.right
            spacing: 6
            Button { text: qsTranslate("HomePage", "Cancel"); variant: "text"; onClicked: sheet.close() }
            Button {
                objectName: "sendUnencryptedButton"
                iconPath: Icons.send
                text: qsTranslate("HomePage", "Send anyway")
                onClicked: {
                    sheet.close()
                    sheet.accepted()
                }
            }
        }
    }
}
