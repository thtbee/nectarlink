// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// A program's icon in Nectar Island: in a ring that shows its value, or on a
// plain disc when it has none.
Item {
    id: mark
    required property Window islandWin
    property real stroke: 2.6
    property real iconSize: 14
    readonly property var status: islandWin.status
    readonly property bool hasValue: status !== null && status.value !== null

    Rectangle {
        anchors.fill: parent
        radius: width / 2
        visible: !mark.hasValue
        color: Qt.rgba(mark.islandWin.accent.r, mark.islandWin.accent.g, mark.islandWin.accent.b, 0.22)
    }
    Shape {
        anchors.fill: parent
        visible: mark.hasValue
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: mark.islandWin.wash(0.16)
            fillColor: "transparent"
            strokeWidth: mark.stroke
            capStyle: ShapePath.RoundCap
            PathAngleArc {
                centerX: mark.width / 2; centerY: mark.height / 2
                radiusX: mark.width / 2 - mark.stroke; radiusY: mark.height / 2 - mark.stroke
                startAngle: 0; sweepAngle: 360
            }
        }
        ShapePath {
            // At 0 the ring is empty, without the dot its round end would leave.
            strokeColor: mark.hasValue && mark.status.value > 0 ? mark.islandWin.accent : "transparent"
            fillColor: "transparent"
            strokeWidth: mark.stroke
            capStyle: ShapePath.RoundCap
            PathAngleArc {
                centerX: mark.width / 2; centerY: mark.height / 2
                radiusX: mark.width / 2 - mark.stroke; radiusY: mark.height / 2 - mark.stroke
                startAngle: -90
                sweepAngle: mark.hasValue ? 360 * mark.status.value / 100 : 0
            }
        }
    }
    Icon {
        grade: mark.islandWin.iconGrade
        anchors.centerIn: parent
        size: mark.iconSize
        // One of the names the app lets through (island_status.rs).
        name: mark.status !== null ? Icons[mark.status.icon] : Icons.apps
        color: mark.hasValue ? mark.islandWin.ink : mark.islandWin.accent
    }
}
