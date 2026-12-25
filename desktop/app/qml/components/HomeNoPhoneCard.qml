// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home with no phone paired yet: pair one, or start with the guide or the
// setup walkthrough.
Card {
    required property Item page

    visible: DeviceList.count === 0
    color: Theme.homeCardColor
    padding: 20
    // The buttons go under the words where they'd leave them no room.
    Item {
        id: body
        objectName: "pairCard"
        width: parent.width
        readonly property bool beside: width - noDeviceBtns.natural - 16 >= 200
        height: beside ? Math.max(noDeviceTextCol.implicitHeight, noDeviceBtns.height)
                       : noDeviceTextCol.implicitHeight + 14 + noDeviceBtns.height
        Column {
            id: noDeviceTextCol
            width: body.beside ? body.width - noDeviceBtns.width - 16 : body.width
            x: LayoutMirroring.enabled ? body.width - width : 0
            y: body.beside ? Math.round((body.height - height) / 2) : 0
            spacing: 4
            Txt {
                width: parent.width
                role: "title"
                text: qsTranslate("HomePage", "No phone paired yet")
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                text: qsTranslate("HomePage", "Pair your Android phone over Wi-Fi or USB.")
                wrapMode: Text.WordWrap
            }
        }
        Flow {
            id: noDeviceBtns
            readonly property real natural: Math.ceil(guideBtn.implicitWidth + setupBtn.implicitWidth + pairBtn.implicitWidth + spacing * 2)
            width: body.beside ? natural : body.width
            x: LayoutMirroring.enabled ? 0 : body.width - width
            y: body.beside ? Math.round((body.height - height) / 2) : body.height - height
            spacing: 8
            Button {
                id: guideBtn
                variant: "text"
                size: "sm"
                iconPath: Icons.book
                text: qsTranslate("HomePage", "Features guide")
                onClicked: AppController.currentPage = "guide"
            }
            Button {
                id: setupBtn
                variant: "tonal"
                size: "sm"
                iconPath: Icons.compass
                text: qsTranslate("HomePage", "Setup walkthrough")
                onClicked: Preferences.restartWalkthrough()
            }
            Button {
                id: pairBtn
                objectName: "pairPhone"
                size: "sm"
                iconPath: Icons.plus
                text: qsTranslate("HomePage", "Pair a phone")
                onClicked: page.pairRequested()
            }
        }
    }
}
