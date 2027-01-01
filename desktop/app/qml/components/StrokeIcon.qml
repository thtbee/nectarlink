// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// A stroke icon from StrokeIcons (an SVG path on a 24×24 grid), or with
// `filled`, a solid one (the brand marks). Settings keeps drawing most of
// its icons this way (through SettingsIcon); everything else uses Icon.
Item {
    id: icon
    property string path
    property color color: Theme.surfaceContent
    property real stroke: 1.8
    property bool filled: false

    implicitWidth: 20
    implicitHeight: 20
    layer.enabled: Theme.shapeLayers
    layer.smooth: true

    Shape {
        anchors.centerIn: parent
        width: 24
        height: 24
        scale: Math.min(icon.width, icon.height) / 24
        preferredRendererType: Shape.CurveRenderer
        // Not asynchronous: the app crashed in Qt 6.12's worker thread for it (#1755), and a page full of
        // icons shows no sooner with it.
        ShapePath {
            strokeColor: icon.filled ? "transparent" : icon.color
            strokeWidth: icon.filled ? 0 : icon.stroke
            fillColor: icon.filled ? icon.color : "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathSvg { path: icon.path }
        }
    }
}
