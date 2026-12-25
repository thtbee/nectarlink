// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Asks before quitting when it would cut something off (#814): one line for
// each thing that stops. Cancel keeps NectarLink running.
Sheet {
    id: quitSheet
    property var lines: []
    cardWidth: 420

    function ask(newLines) {
        lines = newLines
        open()
        cancelButton.forceActiveFocus(Qt.OtherFocusReason)
    }

    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            text: qsTr("Quit NectarLink?")
            role: "headline"
            wrapMode: Text.Wrap
        }
        Column {
            width: parent.width
            spacing: 6
            Repeater {
                model: quitSheet.lines
                Txt {
                    required property string modelData
                    width: parent.width
                    wrapMode: Text.Wrap
                    color: Theme.surfaceContentVariant
                    text: modelData
                }
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                id: cancelButton
                objectName: "quitCancel"
                variant: "text"
                text: qsTr("Cancel")
                enabled: quitSheet.opened
                onClicked: quitSheet.close()
            }
            Button {
                objectName: "quitConfirm"
                text: qsTr("Quit")
                enabled: quitSheet.opened
                onClicked: {
                    quitSheet.close()
                    AppController.quitNow()
                }
            }
        }
    }
}
