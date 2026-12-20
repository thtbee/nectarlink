// SPDX-License-Identifier: GPL-3.0-or-later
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

    ShelfDevicePicker {
        id: devicePicker
        width: Math.min(implicitWidth, pickerAndSearch.width * 0.37)
        anchors.verticalCenter: parent.verticalCenter
        menu: deviceMenu
        devices: shelfWin.shelfData.devices || []
        currentId: shelfWin.shelfData.deviceId || ""
        text: shelfWin.shelfData.hasDevice
            ? shelfWin.shelfData.deviceName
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

        TextInput {
            id: search
            objectName: "shelfSearch"
            readonly property string query: text.trim().toLocaleLowerCase()
            onQueryChanged: if (contentFlick) contentFlick.contentY = 0
            anchors.left: searchIcon.right
            anchors.leftMargin: 8
            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            activeFocusOnTab: true
            clip: true
            font.family: Theme.fontUi
            font.variableAxes: Theme.fieldAxes
            font.pixelSize: Theme.textPx(13)
            renderType: Theme.textRenderType
            color: Theme.surfaceContent
            selectionColor: Theme.primaryContainer
            selectedTextColor: Theme.primaryContainerContent
            selectByMouse: true
            Accessible.name: qsTranslate("ShelfWindow", "Search Shelf")

            Txt {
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
