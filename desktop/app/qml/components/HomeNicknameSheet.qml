// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Sets a custom PC-side nickname for a phone.
Sheet {
    id: nicknameSheet

    property string targetDeviceId: ""
    property string currentName: ""
    property string rawName: ""
    cardWidth: 420
    function openFor(devId, name, raw) {
        targetDeviceId = devId
        currentName = name
        rawName = raw
        nicknameInput.text = (name !== raw) ? name : ""
        open()
        nicknameInput.forceActiveFocus()
    }
    function saveNickname() {
        Preferences.setNickname(targetDeviceId, nicknameInput.text.trim())
        nicknameSheet.close()
    }
    Column {
        width: parent.width
        spacing: 16
        Txt {
            width: parent.width
            text: qsTranslate("HomePage", "Phone nickname")
            role: "headline"
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: qsTranslate("HomePage", "Set a custom name for this phone on your PC. Leave blank to use \"%1\".").arg(nicknameSheet.rawName)
        }
        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            border.width: nicknameInput.activeFocus ? 2 : 1
            border.color: nicknameInput.activeFocus ? Theme.primary : Theme.outlineVariant

            Field {
                id: nicknameInput
                objectName: "nicknameInput"
                anchors.fill: parent
                anchors.margins: 10
                color: Theme.surfaceContent
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                selectByMouse: true
                clip: true
                Accessible.name: qsTranslate("HomePage", "Phone nickname")
                onAccepted: nicknameSheet.saveNickname()
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                text: qsTranslate("HomePage", "Cancel")
                variant: "text"
                onClicked: nicknameSheet.close()
            }
            Button {
                text: qsTranslate("HomePage", "Save")
                onClicked: nicknameSheet.saveNickname()
            }
        }
    }
}
