// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import org.kde.kirigami as Kirigami
import "../code/widget.js" as Widget

// A phone or tablet that fills up with its charge, drawn as the app draws its
// own (Icons.qml: a rounded outline on a grid of 24, with the line you swipe
// up from), so it's the same phone here and there. A computer is Breeze's icon.
Item {
    id: root

    property var device: null
    readonly property int level: Widget.level(device)
    readonly property bool charging: Widget.charging(device)
    readonly property bool low: Widget.low(device)
    readonly property bool away: !device || !device.online
    readonly property bool phone: !device || Widget.isPhone(device)
    readonly property bool tablet: !!device && device.kind === "tablet"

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

        // Whole pixels, so its lines are sharp in a panel too.
        readonly property real unit: Math.min(root.width, root.height) / 24
        readonly property int line: Math.max(1, Math.round(unit * 1.8))
        readonly property int gap: line + Math.max(1, Math.round(unit * 1.2))

        function whole(size) {
            // As even as the icon, or it can't sit in the middle.
            const pixels = Math.round(size * unit)
            return pixels - (pixels + Math.round(root.width)) % 2
        }

        visible: root.phone
        x: Math.round((root.width - width) / 2)
        y: Math.round((root.height - height) / 2)
        width: whole(root.tablet ? 22 : 14)
        height: whole(root.tablet ? 17 : 21)
        radius: Math.round(unit * 3)
        color: "transparent"
        border.width: line
        border.color: Kirigami.Theme.textColor
        antialiasing: true

        // The line at the bottom, so it isn't taken for a battery.
        Rectangle {
            id: swipe
            x: Math.round((body.width - width) / 2)
            y: body.height - body.gap - height
            width: Math.round(body.unit * 4) + (Math.round(body.unit * 4) + body.width) % 2
            height: Math.max(1, Math.round(body.unit * 1.4))
            radius: height / 2
            color: Kirigami.Theme.textColor
        }

        Rectangle {
            readonly property int ground: swipe.y - Math.max(1, Math.round(body.unit * 1.2))
            readonly property int room: ground - body.gap

            visible: root.level >= 0
            x: body.gap
            width: body.width - body.gap * 2
            // A sliver at 1 percent.
            height: Math.max(1, Math.round(room * root.level / 100))
            y: ground - height
            radius: Math.min(height / 2, body.unit)
            color: root.low ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
            opacity: root.charging ? 0.45 : 1
        }

        Shape {
            id: bolt
            visible: root.charging
            anchors.horizontalCenter: parent.horizontalCenter
            y: (swipe.y + body.line - height) / 2
            height: (swipe.y - body.line) * 0.8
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
