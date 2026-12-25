// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A connected device's battery, small enough to sit on its button (#1019): a
// battery with the level in it, filled as far as it's charged. Charging adds
// a bolt. Low is said twice, so it doesn't rest on the color: "!" before the
// level, and the whole battery filled in. Nothing shows for a device without
// a battery, one that isn't connected (its last level says little), or while
// Settings › Appearance › Battery on device buttons is off.
Item {
    id: mark
    // Its row in DeviceList.
    property int deviceRow: -1

    // The rows change in place (a new level doesn't touch the list's revision).
    property int changes: 0
    Connections {
        target: DeviceList
        function onDataChanged() { mark.changes++ }
    }
    function role(name) {
        return changes >= 0 && DeviceList.revision >= 0 && deviceRow >= 0 && deviceRow < DeviceList.count
            ? DeviceList.roleAt(deviceRow, name) : undefined
    }
    readonly property int level: {
        const online = Boolean(role("online"))
        const battery = role("battery")
        return Preferences.batteryOnDevices && online && battery !== undefined && battery >= 0
            ? Math.min(100, battery) : -1
    }
    readonly property bool shown: level >= 0
    readonly property bool charging: shown && Boolean(role("charging"))
    readonly property bool low: words.low

    // Low as Home has it, the phone's own limits included.
    BatteryPillText {
        id: words
        battery: mark.level
        charging: mark.charging
        plugged: String(mark.role("batteryPlugged") || "").length > 0
        plugInAt: {
            const at = mark.role("batteryPlugInAt")
            return at === undefined ? -1 : at
        }
    }

    // For the button's tooltip and its accessible name; "" when nothing shows.
    readonly property string description: !shown ? ""
        : charging ? qsTr("Battery %1, charging", "%1 is a level such as 64%").arg(Format.percent(level))
        : low ? qsTr("Battery %1, low", "%1 is a level such as 12%").arg(Format.percent(level))
        : qsTr("Battery %1", "%1 is a level such as 64%").arg(Format.percent(level))

    visible: shown
    // The nub at the end is part of it.
    implicitWidth: cell.width + 2
    // Grows with Text size, so the level stays inside it.
    implicitHeight: Math.max(14, Math.round(14 * number.scaledSize / 10))

    readonly property color ink: low ? Theme.errorContent : Theme.surfaceContent

    Rectangle {
        id: cell
        objectName: "batteryMarkCell"
        anchors.left: parent.left
        width: Math.max(22, content.width + 8)
        height: mark.height
        radius: 4
        color: mark.low ? Theme.error : Theme.surface
        border.width: 1
        border.color: mark.low ? Theme.error : Theme.outline

        Rectangle {
            objectName: "batteryMarkFill"
            visible: !mark.low
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.margins: 2
            width: Math.round((parent.width - 4) * Math.max(0, mark.level) / 100)
            radius: 2
            color: Theme.surfaceContent
            opacity: 0.16
        }
        Row {
            id: content
            anchors.centerIn: parent
            Icon {
                objectName: "batteryMarkBolt"
                anchors.verticalCenter: parent.verticalCenter
                visible: mark.charging
                name: Icons.bolt
                size: 12
                width: 10
                stroke: 2.4
                color: mark.ink
            }
            Txt {
                id: number
                objectName: "batteryMarkText"
                anchors.verticalCenter: parent.verticalCenter
                role: "label"
                verbatim: true
                size: 10
                weight: mark.low ? 700 : 600
                color: mark.ink
                text: !mark.shown ? "" : (mark.low ? "!" : "") + Format.digits(mark.level)
            }
        }
    }
    Rectangle {
        anchors.left: cell.right
        anchors.verticalCenter: parent.verticalCenter
        width: 2
        height: Math.round(parent.height * 0.4)
        radius: 1
        color: cell.border.color
    }
}
