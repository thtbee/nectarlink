// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A picture fitted to its space that zooms (#587): the wheel zooms around the
// pointer, a double click goes between fitting and 2.5x, and dragging moves a
// zoomed picture. The full picture is the texture, so it stays sharp. The
// Photos viewer and the chat's picture viewer share it.
Item {
    id: root
    property alias source: image.source
    readonly property alias status: image.status
    readonly property alias zoom: image.zoom
    // Off: the picture stays fitted (a video's still, say).
    property bool zoomable: true
    // A new value opens the picture fitted again (the item it shows).
    property var resetKey
    // Room around the fitted picture.
    property real margins: 32

    onResetKeyChanged: reset()

    function reset() {
        image.zoom = 1
        image.panX = 0
        image.panY = 0
    }
    // Zooms by `factor` around the middle (the keyboard's + and -).
    function zoomBy(factor) {
        if (zoomable)
            image.zoomAt(image.zoom * factor, image.width / 2, image.height / 2)
    }

    WheelHandler {
        target: null
        enabled: root.zoomable
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: (event) => {
            const steps = event.angleDelta.y / 120
            if (steps !== 0)
                image.zoomAt(image.zoom * Math.pow(1.25, steps), event.x - image.x, event.y - image.y)
        }
    }
    DragHandler {
        target: null
        enabled: root.zoomable && image.zoom > 1
        property real fromX: 0
        property real fromY: 0
        onActiveChanged: if (active) { fromX = image.panX; fromY = image.panY }
        onTranslationChanged: {
            image.panX = fromX + translation.x
            image.panY = fromY + translation.y
            image.clampPan()
        }
    }
    TapHandler {
        enabled: root.zoomable
        onDoubleTapped: (eventPoint) => image.zoomAt(image.zoom > 1 ? 1 : 2.5,
            eventPoint.position.x - image.x, eventPoint.position.y - image.y)
    }

    Image {
        id: image
        objectName: "zoomImage"
        autoTransform: true
        property real zoom: 1
        property real panX: 0
        property real panY: 0
        function clampPan() {
            const mx = Math.max(0, (paintedWidth * zoom - width) / 2)
            const my = Math.max(0, (paintedHeight * zoom - height) / 2)
            panX = Math.max(-mx, Math.min(mx, panX))
            panY = Math.max(-my, Math.min(my, panY))
        }
        // Zooms to `next`, keeping the point at (x, y) where it is.
        function zoomAt(next, x, y) {
            const z = Math.max(1, Math.min(8, next))
            const cx = width / 2
            const cy = height / 2
            panX = x - cx - (x - cx - panX) * (z / zoom)
            panY = y - cy - (y - cy - panY) * (z / zoom)
            zoom = z
            clampPan()
        }
        transform: [
            Scale {
                origin.x: image.width / 2
                origin.y: image.height / 2
                xScale: image.zoom
                yScale: image.zoom
            },
            Translate { x: image.panX; y: image.panY }
        ]
        anchors.fill: parent
        anchors.margins: root.margins
        asynchronous: true
        fillMode: Image.PreserveAspectFit
        smooth: true
        mipmap: true
    }
}
