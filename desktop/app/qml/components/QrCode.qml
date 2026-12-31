// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// A QR code from Pairing.qrPath: vector modules on a white tile with the
// quiet zone scanners need. Always dark on light, in every theme, so it
// scans reliably; modules snap to the screen's pixels for crisp edges.
Rectangle {
    id: qr
    property string path
    property int modules: 21
    // Quiet zone around the code, in modules: the spec's minimum.
    readonly property int quietZone: 4

    // One module's size: whole pixels of the screen, not of the layout, so at
    // 125 % or 150 % the code fills its tile too.
    readonly property real ratio: Math.max(1, Screen.devicePixelRatio)
    readonly property real cell: cellIn(width)
    function cellIn(room) {
        return Math.max(1, Math.floor(room * ratio / (modules + quietZone * 2))) / ratio
    }
    // The size of a tile with nothing but the code and its quiet zone, within `room`.
    function fitting(room) {
        return cellIn(room) * (modules + quietZone * 2)
    }

    radius: Theme.radiusLg
    color: "#FFFFFF"
    border.width: Theme.graphite ? 1 : 0
    border.color: Theme.outlineVariant
    layer.enabled: Theme.shapeLayers
    layer.smooth: true

    Shape {
        width: qr.modules
        height: qr.modules
        x: Math.round((qr.width - qr.modules * qr.cell) / 2 * qr.ratio) / qr.ratio
        y: Math.round((qr.height - qr.modules * qr.cell) / 2 * qr.ratio) / qr.ratio
        scale: qr.cell
        transformOrigin: Item.TopLeft
        ShapePath {
            strokeWidth: -1
            fillColor: "#1A1918"
            PathSvg { path: qr.path }
        }
    }
}
