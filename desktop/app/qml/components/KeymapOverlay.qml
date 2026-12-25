// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The keys of a key mapping (#739), faint on the phone's picture while it's
// on: each tap's key on its spot, a joystick's four keys around its centre.
// It takes no clicks: they all go to the phone.
Item {
    id: overlay
    // Where the picture is, in this item.
    property rect picture: Qt.rect(0, 0, width, height)
    // The profile's items, as Keymap.state gives them.
    property var items: []

    enabled: false
    Accessible.ignored: true

    component KeyCap: Rectangle {
        property string text
        width: Math.max(24, capText.implicitWidth + 12)
        height: 24
        radius: 12
        color: Qt.rgba(0, 0, 0, 0.3)
        visible: text.length > 0
        Txt {
            id: capText
            anchors.centerIn: parent
            role: "caption"
            color: Qt.rgba(1, 1, 1, 0.3)
            text: parent.text
        }
    }

    Repeater {
        model: overlay.items
        delegate: Item {
            id: spot
            required property var modelData
            readonly property bool stick: modelData.type === "joystick"
            readonly property real reach: stick ? modelData.r * overlay.picture.width : 0
            x: overlay.picture.x + modelData.x * overlay.picture.width
            y: overlay.picture.y + modelData.y * overlay.picture.height

            KeyCap {
                visible: !spot.stick && text.length > 0
                x: -width / 2
                y: -height / 2
                text: spot.stick ? "" : (spot.modelData.label || "")
            }
            Rectangle {
                visible: spot.stick
                x: -spot.reach
                y: -spot.reach
                width: spot.reach * 2
                height: width
                radius: width / 2
                color: "transparent"
                border.width: 1
                border.color: Qt.rgba(1, 1, 1, 0.3)
            }
            Repeater {
                model: spot.stick ? [
                    { key: "up", dx: 0, dy: -1 }, { key: "left", dx: -1, dy: 0 },
                    { key: "down", dx: 0, dy: 1 }, { key: "right", dx: 1, dy: 0 }
                ] : []
                delegate: KeyCap {
                    required property var modelData
                    x: modelData.dx * spot.reach - width / 2
                    y: modelData.dy * spot.reach - height / 2
                    text: (spot.modelData.labels || {})[modelData.key] || ""
                }
            }
        }
    }
}
