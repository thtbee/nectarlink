// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A device in the device list by the rail (DeviceMenu): click it (or Enter)
// to show it, the pin to keep it in the rail (#873). Right-click, Shift+F10
// or the Menu key asks for its menu.
Item {
    id: row
    // Its row in DeviceList.
    property int deviceRow: -1
    required property string deviceId
    required property string name
    required property string kind
    required property string model
    required property bool online
    // The device the pages show.
    property bool selected: false
    property bool pinned: false
    // Room for one more pin (or it's pinned already).
    property bool canPin: true
    // What's waiting on it.
    property int waiting: 0
    signal picked
    signal pinToggled
    signal menuRequested(real x, real y, bool byKeyboard)
    // It, or its pin, took keyboard focus: the list scrolls to it.
    signal focused

    height: 52
    activeFocusOnTab: true
    Accessible.role: Accessible.MenuItem
    Accessible.name: name + (online ? "" : ", " + (Iphone.asleep(deviceId) ? qsTr("asleep") : qsTr("offline")))
        + (battery.shown ? ", " + battery.description : "")
        + (waiting > 0 ? ", " + qsTr("%n new", "", waiting) : "")
    Accessible.checked: selected
    Accessible.onPressAction: row.picked()
    onActiveFocusChanged: if (activeFocus) row.focused()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            row.picked()
            event.accepted = true
        } else if (event.key === Qt.Key_Menu
                || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
            row.menuRequested(row.width / 2, row.height / 2, true)
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: row.selected ? Theme.secondaryContainer
            : (rowHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.08) : "transparent")
        border.width: Theme.focusVisible(row) ? 2 : 0
        border.color: Theme.primary
    }
    // Stays on over the pin button, which takes the hover from the MouseArea.
    HoverHandler { id: rowHover }
    // Under the pin button: a click there is the pin's alone.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: Theme.controlCursor
        onClicked: (event) => {
            if (event.button === Qt.RightButton)
                row.menuRequested(event.x, event.y, false)
            else
                row.picked()
        }
    }
    Icon {
        id: kindIcon
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        size: Theme.iconLg
        name: row.kind === "tablet" || row.kind === "phone" ? Icons.phone : Icons.laptop
        color: row.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
    }
    Column {
        anchors.left: kindIcon.right
        anchors.leftMargin: 12
        anchors.right: waitingBadge.visible ? waitingBadge.left : pinButton.left
        anchors.rightMargin: 6
        anchors.verticalCenter: parent.verticalCenter
        Txt {
            width: parent.width
            text: row.name
            role: "body"
            weight: row.selected ? 600 : 500
            elide: Text.ElideRight
        }
        Txt {
            width: parent.width
            visible: row.model.length > 0
            text: row.model
            role: "bodySmall"
            muted: true
            elide: Text.ElideRight
        }
    }
    Badge {
        id: waitingBadge
        anchors.right: pinButton.left
        anchors.rightMargin: 4
        anchors.verticalCenter: parent.verticalCenter
        count: row.waiting
        ring: row.selected ? Theme.secondaryContainer : Theme.surfaceContainerHigh
    }
    IconButton {
        id: pinButton
        objectName: "devicePin"
        anchors.right: battery.shown ? battery.left : status.left
        anchors.rightMargin: 4
        anchors.verticalCenter: parent.verticalCenter
        iconPath: Icons.pin
        iconSize: 16
        iconColor: row.pinned ? Theme.primary : Theme.surfaceContentVariant
        label: row.pinned
            ? qsTr("Unpin %1 from the sidebar", "%1 is a device name").arg(row.name)
            : qsTr("Pin %1 to the sidebar", "%1 is a device name").arg(row.name)
        // A full list takes no more; a note under the list says why.
        enabled: row.pinned || row.canPin
        // Seen with the row's hover or focus, and on pinned rows; always there
        // for the keyboard and screen readers.
        opacity: !enabled ? 0 : (row.pinned || rowHover.hovered || row.activeFocus || activeFocus ? 1 : 0)
        onActiveFocusChanged: if (activeFocus) row.focused()
        onClicked: row.pinToggled()
    }
    // Every device's battery in one place, pinned or not (#1019).
    BatteryMark {
        id: battery
        objectName: "deviceMenuBattery"
        anchors.right: status.left
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        deviceRow: row.deviceRow
    }
    StatusDot {
        id: status
        anchors.right: parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        online: row.online
    }
}
