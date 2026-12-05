// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Open a link on another PC (#731): a web link, map link or street address,
// filled in with the copied one when there is one. The other PC opens it in
// its browser.
Sheet {
    id: sheet

    property string deviceId: ""
    property string deviceName: ""
    readonly property string link: address.text.trim()
    readonly property bool valid: link.length > 0 && AppController.isHandoffText(link)

    function openFor(id, name) {
        deviceId = id
        deviceName = name
        address.text = AppController.copiedLink()
        open()
        address.forceActiveFocus(Qt.OtherFocusReason)
        address.selectAll()
    }

    function send() {
        if (!valid)
            return
        AppController.openLinkOn(deviceId, link)
        close()
    }

    cardWidth: 480

    Column {
        width: parent.width
        spacing: 12

        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.Wrap
            text: qsTr("Open a link on %1").arg(sheet.deviceName)
        }
        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.Wrap
            text: qsTr("It opens in the browser there. A street address opens in maps.")
        }
        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHighest
            border.width: address.activeFocus ? 2 : 1
            border.color: address.activeFocus ? Theme.primary : Theme.outlineVariant
            Txt {
                anchors.fill: parent
                anchors.margins: 10
                text: "https://example.com"
                muted: true
                visible: Theme.hintShown(address)
            }
            TextInput {
                id: address
                objectName: "openLinkAddress"
                anchors.fill: parent
                anchors.margins: 10
                color: Theme.surfaceContent
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                maximumLength: 4096
                selectByMouse: true
                clip: true
                Accessible.name: qsTr("Link or address")
                onAccepted: sheet.send()
            }
        }
        Txt {
            objectName: "openLinkProblem"
            width: parent.width
            role: "bodySmall"
            wrapMode: Text.Wrap
            color: Theme.error
            visible: sheet.link.length > 0 && !sheet.valid
            text: qsTr("That's not a web link or an address.")
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "text"
                text: qsTr("Cancel")
                onClicked: sheet.close()
            }
            Button {
                objectName: "openLinkSend"
                text: qsTr("Open on %1").arg(sheet.deviceName)
                enabled: sheet.valid
                onClicked: sheet.send()
            }
        }
    }
}
