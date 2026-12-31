// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import org.kde.kirigami as Kirigami
import "../code/widget.js" as Widget

// A phone that fills up with its charge; a computer is Breeze's icon.
Item {
    id: root

    property var device: null
    readonly property int level: Widget.level(device)
    readonly property bool charging: Widget.charging(device)
    readonly property bool low: Widget.low(device)
    readonly property bool away: !device || !device.online
    readonly property bool phone: !device || Widget.isPhone(device)

    implicitWidth: Kirigami.Units.iconSizes.medium
    implicitHeight: implicitWidth
    opacity: away ? 0.5 : 1

    Kirigami.Icon {
        anchors.fill: parent
        visible: !root.phone
        source: "computer-laptop-symbolic"
        fallback: "computer-laptop"
    }

    Rectangle {
        id: body

        readonly property int line: Math.max(1, Math.round(root.height / 16))

        visible: root.phone
        anchors.centerIn: parent
        height: Math.round(Math.min(root.width, root.height) * 0.88)
        width: Math.round(height * 0.6)
        radius: Math.max(2, height * 0.14)
        color: "transparent"
        border.width: line
        border.color: Kirigami.Theme.textColor

        // The earpiece, so it isn't taken for a battery.
        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            y: body.line * 2
            width: Math.round(body.width * 0.3) + (body.width - Math.round(body.width * 0.3)) % 2
            height: body.line
            color: Kirigami.Theme.textColor
        }

        Rectangle {
            readonly property int gap: body.line * 2
            readonly property real room: body.height - gap * 2 - body.line * 2

            visible: root.level >= 0
            x: gap
            width: body.width - gap * 2
            // A sliver at 1 percent.
            height: Math.max(body.line, Math.round(room * root.level / 100))
            y: body.height - gap - height
            radius: Math.max(0, body.radius - gap)
            color: root.low ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
            opacity: root.charging ? 0.45 : 1
        }

        Shape {
            id: bolt
            visible: root.charging
            anchors.centerIn: parent
            height: body.height * 0.62
            width: height * 0.6
            preferredRendererType: Shape.CurveRenderer

            ShapePath {
                strokeWidth: -1
                fillColor: Kirigami.Theme.textColor
                startX: bolt.width * 0.62; startY: 0
                PathLine { x: 0; y: bolt.height * 0.57 }
                PathLine { x: bolt.width * 0.44; y: bolt.height * 0.57 }
                PathLine { x: bolt.width * 0.38; y: bolt.height }
                PathLine { x: bolt.width; y: bolt.height * 0.41 }
                PathLine { x: bolt.width * 0.56; y: bolt.height * 0.41 }
            }
        }
    }
}
