// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The paired devices in a card by the navigation rail, to pick the one the
// pages show, and to pin them to the rail (#873). A click anywhere else, or
// Escape, closes it.
ModalLayer {
    id: menu
    property bool opened: false
    modalActive: opened && visible
    initialFocus: card
    closesWhenCovered: true
    onCoveredByModal: close()
    // The device shown (a row of DeviceList).
    property int current: 0
    // What's waiting on each device, by device ID.
    property var badges: ({})
    // Devices pinned to the rail, by ID, in order.
    property var pinned: []
    // Pins the rail shows itself: left out here.
    property var excluded: []
    // Pins that didn't fit in the rail: listed first, under "Pinned".
    property var folded: []
    signal picked(int index)
    signal pairRequested
    // Share by QR code (#1229).
    signal shareRequested

    // The lists as they were when it opened: pinning a device here leaves its
    // row where it is (with the pin's new look) instead of moving it away.
    property var shownExcluded: []
    property var shownFolded: []
    // Read again only when it changes: the device list's revision goes up
    // often, and a new list would build the rows again.
    readonly property string foldedKey: shownFolded
        .filter(id => DeviceList.revision >= 0 && DeviceList.rowOf(id) >= 0).join("\n")
    readonly property int maxPins: Preferences.maxRailDevices()
    readonly property bool pinsFull: pinned.length >= maxPins

    function open() {
        shownExcluded = excluded.slice()
        shownFolded = folded.slice()
        scroller.contentY = 0
        opened = true
        card.forceActiveFocus(Qt.PopupFocusReason)
    }
    function close() {
        opened = false
        rowMenu.close()
    }
    function isPinned(deviceId) { return pinned.indexOf(deviceId) >= 0 }
    function togglePin(deviceId) {
        Preferences.setRailPinned(deviceId, !isPinned(deviceId))
    }

    anchors.fill: parent
    visible: opened || fade.running
    z: 95

    Shortcut {
        sequence: "Esc"
        enabled: menu.topmost && !rowMenu.opened
        onActivated: menu.close()
    }

    MouseArea {
        anchors.fill: parent
        enabled: menu.opened
        acceptedButtons: Qt.NoButton
        hoverEnabled: true
        onWheel: (wheel) => wheel.accepted = true
    }
    TapHandler {
        enabled: menu.opened
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }
    Item {
        id: scrim
        anchors.fill: parent
        TapHandler {
            enabled: menu.opened
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onTapped: (eventPoint) => {
                const p = card.mapFromItem(scrim, eventPoint.position)
                const inside = p.x >= 0 && p.y >= 0 && p.x <= card.width && p.y <= card.height
                if (!inside)
                    menu.close()
            }
        }
    }

    function pickRow(row) {
        menu.picked(row)
        menu.close()
    }
    function openRowMenu(source, x, y, deviceId, byKeyboard) {
        const on = isPinned(deviceId)
        if (!on && pinsFull)
            return
        rowMenu.deviceId = deviceId
        rowMenu.returnTo = byKeyboard ? source : null
        rowMenu.openAt(source, x, y, [on
            ? { key: "unpin", label: qsTr("Unpin from the sidebar"), icon: Icons.pin }
            : { key: "pin", label: qsTr("Pin to the sidebar"), icon: Icons.pin }])
    }

    // Scrolls the list so the row with keyboard focus shows.
    function reveal(item) {
        const top = item.mapToItem(body, 0, 0).y
        if (top < scroller.contentY)
            scroller.contentY = top
        else if (top + item.height > scroller.contentY + scroller.height)
            scroller.contentY = top + item.height - scroller.height
    }

    // A tall card can reach the top bar: there it's the card, not a drag handle.
    CaptionHole { target: card }

    Rectangle {
        id: card
        objectName: "deviceMenuCard"
        // Beside the rail: on its left in a right-to-left language.
        x: LayoutMirroring.enabled ? menu.width - Theme.railWidth - 8 - width : Theme.railWidth + 8
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 18
        width: 280
        // Up to the window's top: a short window scrolls the list.
        height: Math.min(body.height + 16, Math.max(120, menu.height - 36))
        radius: Theme.radiusLg
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.outlineVariant
        opacity: menu.opened ? 1 : 0
        scale: menu.opened || Theme.reduceMotion ? 1 : 0.96
        transformOrigin: LayoutMirroring.enabled ? Item.BottomRight : Item.BottomLeft
        Behavior on opacity { NumberAnimation { id: fade; duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Accessible.role: Accessible.PopupMenu
        Accessible.name: qsTr("Devices")

        WheelScroll { flick: scroller }
        Flickable {
            id: scroller
            anchors.left: parent.left
            anchors.leftMargin: 8
            y: 8
            width: parent.width - 16
            height: parent.height - 16
            contentWidth: width
            contentHeight: body.height
            clip: contentHeight > height
            interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: body
                width: scroller.width

                // Pins the rail has no room for.
                Txt {
                    objectName: "pinnedLabel"
                    visible: foldedRows.count > 0
                    anchors.left: parent.left
                    anchors.leftMargin: 12
                    width: parent.width - 24
                    height: 28
                    text: qsTr("Pinned", "Device list heading: pinned devices that don't fit in the sidebar")
                    role: "label"
                    muted: true
                }
                Repeater {
                    id: foldedRows
                    model: menu.foldedKey.length > 0 ? menu.foldedKey.split("\n") : []
                    delegate: DeviceMenuRow {
                        id: foldedRow
                        required property string modelData
                        width: body.width
                        selected: deviceRow === menu.current
                        pinned: menu.isPinned(deviceId)
                        canPin: !menu.pinsFull
                        waiting: menu.badges[deviceId] || 0
                        onPicked: menu.pickRow(deviceRow)
                        onPinToggled: menu.togglePin(deviceId)
                        onMenuRequested: (x, y, byKeyboard) => menu.openRowMenu(foldedRow, x, y, deviceId, byKeyboard)
                        onFocused: menu.reveal(foldedRow)
                        objectName: "deviceRow_" + modelData
                        // Read through the revision so a rename or a status change shows.
                        deviceRow: DeviceList.revision >= 0 ? DeviceList.rowOf(modelData) : -1
                        deviceId: modelData
                        name: DeviceList.revision >= 0 ? DeviceList.deviceNameAt(deviceRow) : ""
                        kind: DeviceList.revision >= 0 ? String(DeviceList.roleAt(deviceRow, "kind") || "") : ""
                        model: DeviceList.revision >= 0 ? String(DeviceList.roleAt(deviceRow, "model") || "") : ""
                        online: DeviceList.revision >= 0 && Boolean(DeviceList.roleAt(deviceRow, "online"))
                    }
                }
                Repeater {
                    id: list
                    model: DeviceList
                    // The roles fill the row's required properties by name.
                    delegate: DeviceMenuRow {
                        id: listRow
                        required property int index
                        width: body.width
                        selected: deviceRow === menu.current
                        pinned: menu.isPinned(deviceId)
                        canPin: !menu.pinsFull
                        waiting: menu.badges[deviceId] || 0
                        onPicked: menu.pickRow(deviceRow)
                        onPinToggled: menu.togglePin(deviceId)
                        onMenuRequested: (x, y, byKeyboard) => menu.openRowMenu(listRow, x, y, deviceId, byKeyboard)
                        onFocused: menu.reveal(listRow)
                        deviceRow: index
                        objectName: "deviceRow_" + deviceId
                        visible: menu.shownExcluded.indexOf(deviceId) < 0 && menu.shownFolded.indexOf(deviceId) < 0
                    }
                }
                Txt {
                    objectName: "pinsFullNote"
                    visible: menu.pinsFull && DeviceList.count > menu.pinned.length
                    anchors.left: parent.left
                    anchors.leftMargin: 12
                    width: parent.width - 24
                    topPadding: 4
                    bottomPadding: 4
                    text: qsTr("Up to %n devices can be pinned.", "", menu.maxPins)
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    lineHeightMode: Text.ProportionalHeight
                    lineHeight: 1.0
                }

                Item {
                    id: pair
                    objectName: "deviceMenuPairRow"
                    width: parent.width
                    height: 44
                    activeFocusOnTab: true
                    Accessible.role: Accessible.MenuItem
                    Accessible.name: qsTr("Pair a new device")
                    Accessible.onPressAction: pair.choose()
                    onActiveFocusChanged: if (activeFocus) menu.reveal(pair)
                    function choose() {
                        menu.close()
                        menu.pairRequested()
                    }
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            pair.choose()
                            event.accepted = true
                        }
                    }
                    Rectangle {
                        anchors.fill: parent
                        radius: Theme.radiusMd
                        color: pairHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.08) : "transparent"
                        border.width: Theme.focusVisible(pair) ? 2 : 0
                        border.color: Theme.primary
                    }
                    Icon {
                        id: plusIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        size: Theme.iconLg
                        name: Icons.plus
                        color: Theme.surfaceContentVariant
                    }
                    Txt {
                        anchors.left: plusIcon.right
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Pair a new device")
                        role: "body"
                    }
                    HoverHandler { id: pairHover; cursorShape: Theme.controlCursor }
                    TapHandler { onTapped: pair.choose() }
                }
                Item {
                    id: share
                    objectName: "deviceMenuShareRow"
                    width: parent.width
                    height: 44
                    activeFocusOnTab: true
                    Accessible.role: Accessible.MenuItem
                    Accessible.name: qsTr("Share by QR code")
                    Accessible.onPressAction: share.choose()
                    onActiveFocusChanged: if (activeFocus) menu.reveal(share)
                    function choose() {
                        menu.close()
                        menu.shareRequested()
                    }
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            share.choose()
                            event.accepted = true
                        }
                    }
                    Rectangle {
                        anchors.fill: parent
                        radius: Theme.radiusMd
                        color: shareHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.08) : "transparent"
                        border.width: Theme.focusVisible(share) ? 2 : 0
                        border.color: Theme.primary
                    }
                    Icon {
                        id: qrIcon
                        anchors.left: parent.left
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        size: Theme.iconLg
                        name: Icons.qr
                        color: Theme.surfaceContentVariant
                    }
                    Txt {
                        anchors.left: qrIcon.right
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Share by QR code")
                        role: "body"
                    }
                    HoverHandler { id: shareHover; cursorShape: Theme.controlCursor }
                    TapHandler { onTapped: share.choose() }
                }
            }
        }
    }

    // A row's right-click menu: pin or unpin it.
    ContextMenu {
        id: rowMenu
        objectName: "deviceRowMenu"
        property string deviceId: ""
        // The row to give keyboard focus back to, when the keyboard opened it.
        property Item returnTo: null
        z: 100
        onChosen: (key) => Preferences.setRailPinned(rowMenu.deviceId, key === "pin")
        onOpenedChanged: {
            if (!opened && returnTo) {
                const back = returnTo
                returnTo = null
                if (menu.opened)
                    back.forceActiveFocus(Qt.TabFocusReason)
            }
        }
    }
}
