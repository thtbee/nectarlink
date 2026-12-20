// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home with no phone paired yet: pair one, or start with the guide or the
// setup walkthrough.
Card {
    required property Item page

    visible: DeviceList.count === 0
    padding: 20
    Item {
        width: parent.width
        height: Math.max(noDeviceTextCol.implicitHeight, noDeviceBtnRow.implicitHeight)
        Column {
            id: noDeviceTextCol
            anchors.left: parent.left
            anchors.right: noDeviceBtnRow.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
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
        Row {
            id: noDeviceBtnRow
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Button {
                variant: "text"
                size: "sm"
                iconPath: Icons.book
                text: qsTranslate("HomePage", "Features guide")
                onClicked: AppController.currentPage = "guide"
            }
            Button {
                variant: "tonal"
                size: "sm"
                iconPath: Icons.compass
                text: qsTranslate("HomePage", "Setup walkthrough")
                onClicked: Preferences.restartWalkthrough()
            }
            Button {
                size: "sm"
                iconPath: Icons.plus
                text: qsTranslate("HomePage", "Pair a phone")
                onClicked: page.pairRequested()
            }
        }
    }
}
