// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The Shelf's phone picker and search field, under its header.
Row {
    id: pickerAndSearch
    required property Window shelfWin
    required property Flickable contentFlick
    required property ContextMenu deviceMenu

    property alias search: search
    width: parent.width
    height: 36
    spacing: 12

    Glide {}

    ShelfDevicePicker {
        id: devicePicker
        width: Math.min(implicitWidth, pickerAndSearch.width * 0.37)
        anchors.verticalCenter: parent.verticalCenter
        menu: deviceMenu
        devices: ShelfItems.devices
        currentId: ShelfItems.deviceId
        text: ShelfItems.hasDevice
            ? ShelfItems.deviceName
            : qsTranslate("ShelfWindow", "No phone connected")
        onPicked: (deviceId) => ClipboardOverlays.setShelfDevice(deviceId)
    }

    Rectangle {
        width: pickerAndSearch.width - devicePicker.width - pickerAndSearch.spacing
        height: parent.height
        radius: Theme.graphite ? Theme.radiusSm : Theme.pill(height)
        color: Theme.surfaceContainerHighest
        border.width: search.activeFocus ? 2 : 1
        border.color: search.activeFocus ? Theme.primary : Theme.outlineVariant

        Icon {
            id: searchIcon
            anchors.left: parent.left
            anchors.leftMargin: 11
            anchors.verticalCenter: parent.verticalCenter
            name: Icons.search
            size: Theme.iconSm
            color: Theme.surfaceContentVariant
        }

        Field {
            id: search
            objectName: "shelfSearch"
            readonly property string query: text.trim().toLocaleLowerCase()
            onQueryChanged: if (contentFlick) contentFlick.contentY = 0
            anchors.left: searchIcon.right
            anchors.leftMargin: 8
            anchors.right: parent.right
            anchors.rightMargin: 12
            // As high as its box: Arabic letters are taller than the line.
            height: parent.height
            verticalAlignment: TextInput.AlignVCenter
            font.pixelSize: Theme.textPx(13)
            Accessible.name: qsTranslate("ShelfWindow", "Search Shelf")

            Txt {
                objectName: "shelfSearchHint"
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                role: "bodySmall"
                muted: true
                visible: Theme.hintShown(search)
                text: qsTranslate("ShelfWindow", "Search Shelf")
                elide: Text.ElideRight
            }
        }

        // Typing needs focus: a press here takes it, and still
        // reaches the field underneath.
        MouseArea {
            objectName: "shelfSearchFocus"
            anchors.fill: parent
            enabled: shelfWin.noActivate || shelfWin.focusRefused
            onPressed: (mouse) => {
                shelfWin.promote()
                search.forceActiveFocus()
                mouse.accepted = false
            }
        }
    }
}
