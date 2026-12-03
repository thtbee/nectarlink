// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Paired devices pinned to the left navigation rail (#873): quick-switch pills
// with live status & badges, drag-to-reorder, right-click menu, and an overflow
// button to pick or manage unpinned devices.
Item {
    id: rail
    property int current: 0
    property var badges: ({})
    property bool menuOpen: false
    property int maxVisiblePins: 4

    signal picked(int index)
    signal moreRequested()
    signal contextMenuRequested(var source, real x, real y, string deviceId, int pinIndex, int pinCount)

    readonly property var pinnedIds: {
        try {
            const parsed = JSON.parse(Preferences.pinnedDevices)
            return Array.isArray(parsed) ? parsed : []
        } catch (e) {
            return []
        }
    }

    readonly property var pinnedItems: {
        const rev = DeviceList.revision
        const count = DeviceList.count
        if (rev < 0 || count <= 0)
            return []
        const out = []
        const seen = []
        for (let i = 0; i < pinnedIds.length; i++) {
            const id = String(pinnedIds[i] || "").trim()
            if (id.length === 0 || seen.indexOf(id) >= 0)
                continue
            const idx = DeviceList.rowOf(id)
            if (idx < 0)
                continue
            seen.push(id)
            out.push({
                deviceId: id,
                name: DeviceList.deviceNameAt(idx),
                deviceIndex: idx
            })
        }
        return out
    }

    readonly property bool hasPinned: pinnedItems.length > 0
    readonly property var shownPins: pinnedItems.slice(0, Math.max(0, maxVisiblePins))
    readonly property var shownPinIds: shownPins.map(function(p) { return p.deviceId })

    readonly property int unpinnedCount: {
        const rev = DeviceList.revision
        if (rev < 0)
            return 0
        let n = 0
        for (let i = 0; i < DeviceList.count; i++) {
            const id = DeviceList.deviceIdAt(i)
            if (shownPinIds.indexOf(id) < 0)
                n++
        }
        return n
    }

    readonly property int unpinnedBadge: {
        const rev = DeviceList.revision
        if (rev < 0)
            return 0
        let total = 0
        for (let i = 0; i < DeviceList.count; i++) {
            const id = DeviceList.deviceIdAt(i)
            if (shownPinIds.indexOf(id) < 0)
                total += (badges[id] || 0)
        }
        return total
    }

    function togglePin(deviceId) {
        const next = []
        let removed = false
        for (let i = 0; i < pinnedIds.length; i++) {
            const id = String(pinnedIds[i] || "").trim()
            if (id.length === 0)
                continue
            if (id === deviceId) {
                removed = true
                continue
            }
            if (next.indexOf(id) < 0)
                next.push(id)
        }
        if (!removed && deviceId.length > 0)
            next.push(deviceId)
        Preferences.pinnedDevices = JSON.stringify(next)
    }

    function movePin(deviceId, toIndex) {
        const order = []
        for (let i = 0; i < pinnedIds.length; i++) {
            const id = String(pinnedIds[i] || "").trim()
            if (id.length > 0 && order.indexOf(id) < 0)
                order.push(id)
        }
        const from = order.indexOf(deviceId)
        if (from < 0)
            return
        // Reorder within paired pins cleanly while keeping unpaired entries untouched at the end.
        const paired = []
        const unpaired = []
        for (let i = 0; i < order.length; i++) {
            if (DeviceList.rowOf(order[i]) >= 0)
                paired.push(order[i])
            else
                unpaired.push(order[i])
        }
        const pairedFrom = paired.indexOf(deviceId)
        if (pairedFrom < 0)
            return
        const clamped = Math.max(0, Math.min(paired.length - 1, toIndex))
        if (clamped === pairedFrom)
            return
        paired.splice(pairedFrom, 1)
        paired.splice(clamped, 0, deviceId)
        Preferences.pinnedDevices = JSON.stringify(paired.concat(unpaired))
    }

    implicitWidth: 76
    implicitHeight: pinCol.implicitHeight

    Column {
        id: pinCol
        width: parent.width
        spacing: 6

        Repeater {
            model: rail.shownPins
            delegate: Item {
                id: pinRow
                required property var modelData
                required property int index
                objectName: "pinnedDevice_" + modelData.deviceId

                readonly property int deviceIndex: modelData.deviceIndex
                readonly property bool selected: deviceIndex === rail.current
                readonly property int waiting: rail.badges[modelData.deviceId] || 0
                property real dragOffset: 0

                width: pinCol.width
                height: 52
                z: pinMouse.dragging ? 2 : 0
                activeFocusOnTab: true
                transform: Translate { y: pinRow.dragOffset }

                Accessible.role: Accessible.Button
                Accessible.name: waiting > 0
                    ? qsTr("%1, %n new", "", waiting).arg(modelData.name)
                    : modelData.name
                Accessible.onPressAction: rail.picked(pinRow.deviceIndex)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        rail.picked(pinRow.deviceIndex)
                        event.accepted = true
                    }
                }

                Rectangle {
                    id: chipCircle
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 36; height: 36
                    radius: width / 2
                    color: pinRow.selected ? Theme.secondaryContainer
                        : (pinMouse.containsMouse ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh)
                    border.width: Theme.focusVisible(pinRow) || pinRow.selected ? 2 : 1
                    border.color: Theme.focusVisible(pinRow) || pinRow.selected ? Theme.primary : Theme.outlineVariant
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                    Repeater {
                        model: DeviceList
                        delegate: Item {
                            required property int index
                            required property string kind
                            required property bool online
                            visible: index === pinRow.deviceIndex
                            anchors.fill: parent
                            Icon {
                                anchors.centerIn: parent
                                width: 18; height: 18
                                path: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                                color: pinRow.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                            }
                            StatusDot {
                                anchors.right: parent.right
                                anchors.bottom: parent.bottom
                                anchors.rightMargin: -2
                                anchors.bottomMargin: -2
                                online: parent.online
                            }
                        }
                    }
                }

                Badge {
                    x: chipCircle.x + chipCircle.width - width / 2 - 2
                    y: chipCircle.y - 3
                    count: pinRow.waiting
                }

                Txt {
                    anchors.top: chipCircle.bottom
                    anchors.topMargin: 2
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    text: pinRow.modelData.name
                    role: "caption"
                    weight: pinRow.selected ? 600 : 400
                    muted: !pinRow.selected
                    elide: Text.ElideRight
                }

                MouseArea {
                    id: pinMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: Qt.PointingHandCursor
                    property real pressY: 0
                    property bool dragging: false

                    onPressed: (mouse) => {
                        if (mouse.button === Qt.RightButton) {
                            rail.contextMenuRequested(
                                pinRow,
                                mouse.x,
                                mouse.y,
                                pinRow.modelData.deviceId,
                                pinRow.index,
                                rail.shownPins.length
                            )
                            mouse.accepted = true
                            return
                        }
                        pressY = pinRow.mapToItem(rail, mouse.x, mouse.y).y
                        dragging = false
                    }
                    onPositionChanged: (mouse) => {
                        if (!(pressedButtons & Qt.LeftButton))
                            return
                        const curY = pinRow.mapToItem(rail, mouse.x, mouse.y).y
                        const delta = curY - pressY
                        if (!dragging && Math.abs(delta) > 10 && rail.shownPins.length > 1)
                            dragging = true
                        if (dragging)
                            pinRow.dragOffset = Math.max(-pinRow.y, Math.min(pinCol.height - pinRow.height - pinRow.y, delta))
                    }
                    onReleased: (mouse) => {
                        if (mouse.button !== Qt.LeftButton)
                            return
                        if (dragging) {
                            const offset = pinRow.dragOffset
                            pinRow.dragOffset = 0
                            dragging = false
                            const target = Math.max(0, Math.min(rail.shownPins.length - 1, pinRow.index + Math.round(offset / 58)))
                            if (target !== pinRow.index)
                                rail.movePin(pinRow.modelData.deviceId, target)
                            return
                        }
                        pinRow.dragOffset = 0
                        rail.picked(pinRow.deviceIndex)
                    }
                    onCanceled: {
                        pinRow.dragOffset = 0
                        dragging = false
                    }
                }
            }
        }

        FocusScope {
            id: moreButton
            objectName: "moreDevicesButton"
            visible: rail.hasPinned && rail.unpinnedCount > 0
            width: pinCol.width
            height: 46
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: rail.unpinnedBadge > 0
                ? qsTr("More devices, %n new", "", rail.unpinnedBadge)
                : qsTr("More devices")
            Accessible.onPressAction: rail.moreRequested()
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    rail.moreRequested()
                    event.accepted = true
                }
            }

            Rectangle {
                id: moreCircle
                anchors.horizontalCenter: parent.horizontalCenter
                width: 32; height: 32
                radius: width / 2
                color: moreMouse.containsMouse || rail.menuOpen ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                border.width: Theme.focusVisible(moreButton) ? 2 : 1
                border.color: Theme.focusVisible(moreButton) ? Theme.primary : Theme.outlineVariant
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

                Icon {
                    anchors.centerIn: parent
                    width: 16; height: 16
                    path: Icons.more
                    color: Theme.surfaceContent
                }
            }

            Badge {
                x: moreCircle.x + moreCircle.width - width / 2 - 2
                y: moreCircle.y - 3
                count: rail.unpinnedBadge
            }

            Txt {
                anchors.top: moreCircle.bottom
                anchors.topMargin: 2
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("More")
                role: "caption"
                muted: true
                elide: Text.ElideRight
            }

            MouseArea {
                id: moreMouse
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: rail.moreRequested()
            }
        }
    }
}
