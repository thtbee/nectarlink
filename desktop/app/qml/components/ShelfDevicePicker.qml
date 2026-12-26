// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The device the Shelf sends to, under its title (#1167). With more than one
// device paired it opens a list of them in `menu` (a ContextMenu over the
// Shelf) to send to another; with one it's just its name. Enter, Space or
// Down opens the list from the keyboard.
Item {
    id: picker
    // [{ id, name, isPc, online }]
    property var devices: []
    // The device the Shelf sends to.
    property string currentId: ""
    property string text: ""
    property ContextMenu menu: null
    signal picked(string deviceId)

    readonly property bool canPick: devices.length > 1 && menu !== null
    // The list is open, and was opened here.
    property bool listing: false

    function entries() {
        return devices.map((d) => ({
            key: d.id,
            label: d.name,
            icon: d.isPc ? Icons.laptop : Icons.phone,
            checked: d.id === currentId,
            hint: d.online ? "" : Iphone.awayWord(d.id, qsTr("Offline"))
        }))
    }

    function open(fromKeyboard) {
        if (!canPick)
            return
        listing = true
        menu.openAt(picker, 0, picker.height + 6, entries(), fromKeyboard)
    }

    implicitWidth: label.implicitWidth + (chevron.visible ? chevron.width + 2 : 0)
    implicitHeight: label.implicitHeight
    activeFocusOnTab: canPick

    Accessible.role: canPick ? Accessible.ButtonMenu : Accessible.StaticText
    Accessible.name: text
    Accessible.description: canPick ? qsTr("Choose the device the Shelf sends to") : ""
    Accessible.onPressAction: picker.open(false)
    Keys.onPressed: (event) => {
        if (!picker.canPick)
            return
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space
                || event.key === Qt.Key_Down) {
            picker.open(true)
            event.accepted = true
        }
    }

    Connections {
        target: picker.menu
        enabled: picker.listing
        // Picking one closes the list before it says which: the pick is
        // still heard here.
        function onChosen(key) {
            picker.listing = false
            picker.picked(key)
        }
        function onOpenedChanged() {
            if (!picker.menu.opened)
                Qt.callLater(() => picker.listing = picker.listing && picker.menu.opened)
        }
    }

    // A soft pill on hover, the focus ring for the keyboard; drawn past the
    // text so the header keeps its size.
    Rectangle {
        visible: picker.canPick
        x: LayoutMirroring.enabled ? -4 : -6
        y: -2
        width: parent.width + 10
        height: parent.height + 4
        radius: Theme.pill(height)
        color: hover.hovered || picker.listing
            ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.08 : 0.06)
            : "transparent"
        border.width: Theme.focusVisible(picker) ? 2 : 0
        border.color: Theme.primary
        Behavior on color {
            enabled: !Theme.reduceMotion
            ColorAnimation { duration: Theme.fadeFast }
        }
    }

    Row {
        spacing: 2

        Txt {
            id: label
            objectName: "shelfDeviceName"
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, Math.min(implicitWidth, picker.width - (chevron.visible ? chevron.width + 2 : 0)))
            role: "caption"
            size: 11
            muted: true
            elide: Text.ElideRight
            text: picker.text
        }

        Icon {
            id: chevron
            objectName: "shelfDeviceChevron"
            visible: picker.canPick
            anchors.verticalCenter: parent.verticalCenter
            size: 16
            name: Icons.chevronDown
            color: Theme.surfaceContentVariant
            rotation: picker.listing ? 180 : 0
            Behavior on rotation {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }
        }
    }

    HoverHandler {
        id: hover
        enabled: picker.canPick
        cursorShape: Theme.controlCursor
    }
    TapHandler {
        enabled: picker.canPick
        onTapped: picker.menu.opened ? picker.menu.close() : picker.open(false)
    }
}
