// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// A filled vector mark from Icons (the NectarLink mark, the brands), on a
// 24×24 grid, drawn at a whole-pixel size on whole pixels. With `largePath`
// (Icons.markLarge), that form is drawn from 32 device pixels up.
Item {
    id: icon
    property string path
    property string largePath
    // Logical px, rounded to a whole pixel.
    property real size: Theme.iconMd
    readonly property int pixelSize: Math.max(1, Math.round(size))
    property color color: Theme.surfaceContent
    // Whether the large form is drawn: enough device pixels for its detail.
    readonly property bool large: largePath.length > 0 && pixelSize * Screen.devicePixelRatio >= 32

    implicitWidth: pixelSize
    implicitHeight: pixelSize
    layer.enabled: Theme.shapeLayers
    layer.smooth: true

    Shape {
        x: Math.round((icon.width - width) / 2)
        y: Math.round((icon.height - height) / 2)
        width: icon.pixelSize
        height: icon.pixelSize
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            // Filled outlines only: the path scales, no stroke to thin out.
            scale: Qt.size(icon.pixelSize / 24, icon.pixelSize / 24)
            strokeColor: "transparent"
            strokeWidth: 0
            fillColor: icon.color
            fillRule: ShapePath.WindingFill
            PathSvg { path: icon.large ? icon.largePath : icon.path }
        }
    }
}
