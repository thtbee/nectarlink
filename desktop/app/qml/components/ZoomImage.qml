// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A picture fitted to its space that zooms (#587) and rotates (#1503): the
// wheel zooms around the pointer, a double click goes between fitting and
// 2.5x, dragging moves a zoomed picture, and quarter-turns animate smoothly
// while keeping the rotated picture fitted to the frame. The full picture is
// the texture, so it stays sharp. The Photos viewer and the chat's picture
// viewer share it.
Item {
    id: root
    property alias source: picture.source
    // A small one of it that's there already, shown until the picture is (a
    // thumbnail, read as the grid reads it: then it's there at once).
    property alias preview: small.source
    property alias previewSize: small.sourceSize
    // The picture as it's painted, for what flies out of its thumbnail (Opener).
    readonly property alias paper: paper
    readonly property alias status: picture.status
    readonly property alias zoom: image.zoom
    readonly property alias panX: image.panX
    readonly property alias panY: image.panY
    // Normalized clockwise quarter-turns (0..3) and degrees (0, 90, 180, 270).
    readonly property int rotationTurns: ((image.rotationSteps % 4) + 4) % 4
    readonly property int rotationDegrees: rotationTurns * 90
    // Animated angle and fit scale (unbounded angle so 270° -> 360° turns forward).
    readonly property alias visualRotation: angleSpring.value

    readonly property alias targetFitScale: image.targetFitScale
    // Off: the picture stays fitted and upright (a video's still, say).
    property bool zoomable: true
    // A new value opens the picture fitted and upright again (the item it shows).
    property var resetKey
    // Room around the fitted picture.
    property real margins: 32
    // The picture is read no larger than this on its longer side: enough for
    // the whole screen, quick to read, and within what Qt opens at all (a
    // 108 megapixel photo isn't). Zoomed in close, it's read again whole.
    readonly property int readSize: Math.max(2560, Math.ceil(Math.max(Screen.width, Screen.height) * Screen.devicePixelRatio))
    property bool closeUp: false
    readonly property bool reduced: Math.max(picture.implicitWidth, picture.implicitHeight) >= readSize - 1

    onResetKeyChanged: reset()

    function reset() {
        closeUp = false
        image.rotationSteps = 0
        angleSpring.jump(0)
        fitScaleSpring.jump(1)
        image.zoom = 1
        image.panX = 0
        image.panY = 0
    }
    // Zooms by `factor` around the middle (the keyboard's + and -).
    function zoomBy(factor) {
        if (zoomable)
            image.zoomAt(image.zoom * factor, image.width / 2, image.height / 2)
    }
    // Rotates by `steps` clockwise 90° quarter-turns (-1 left, +1 right).
    function rotateBy(steps) {
        if (!zoomable || steps === 0)
            return
        const oldFit = image.targetFitScale
        image.rotationSteps += steps
        const newFit = image.targetFitScale
        if (image.zoom > 1 && (image.panX !== 0 || image.panY !== 0)) {
            const ratio = oldFit > 0 ? (newFit / oldFit) : 1
            const turns = ((steps % 4) + 4) % 4
            let px = image.panX * ratio
            let py = image.panY * ratio
            for (let i = 0; i < turns; i++) {
                const nextX = -py
                const nextY = px
                px = nextX
                py = nextY
            }
            image.panX = px
            image.panY = py
        }
        image.clampPan()
    }
    function rotateLeft() { rotateBy(-1) }
    function rotateRight() { rotateBy(1) }

    MotionSpring {
        id: angleSpring
        enabled: !Theme.reduceMotion
        stiffness: Tokens.data.motion.spring.standard.stiffness
        damping: Tokens.data.motion.spring.standard.damping
        restDistance: 0.1
        restSpeed: 0.5
        target: image.rotationSteps * 90
    }

    MotionSpring {
        id: fitScaleSpring
        enabled: !Theme.reduceMotion
        stiffness: Tokens.data.motion.spring.standard.stiffness
        damping: Tokens.data.motion.spring.standard.damping
        restDistance: 0.001
        restSpeed: 0.01
        target: image.targetFitScale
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

    Item {
        id: image
        objectName: "zoomImage"
        // How much bigger or smaller the picture is drawn to fit.
        readonly property Item measured: small.status === Image.Ready && picture.status !== Image.Ready ? small : picture
        readonly property real fit: measured.implicitWidth > 0 && measured.implicitHeight > 0
            ? Math.min(width / measured.implicitWidth, height / measured.implicitHeight) : 0
        readonly property real paintedWidth: measured.implicitWidth * fit
        readonly property real paintedHeight: measured.implicitHeight * fit
        property real zoom: 1
        onZoomChanged: {
            if (zoom > 2)
                root.closeUp = true
            else if (zoom === 1)
                root.closeUp = false
        }
        property real panX: 0
        property real panY: 0
        property int rotationSteps: 0
        readonly property bool quarterTurned: Math.abs(rotationSteps % 2) === 1
        // Scale that keeps a 90°/270°-rotated picture fitted snugly inside the frame.
        readonly property real targetFitScale: quarterTurned
            && paintedWidth > 0 && paintedHeight > 0 && width > 0 && height > 0
            ? Math.min(width / paintedHeight, height / paintedWidth)
            : 1

        function syncFitOnResize() {
            if (!angleSpring.running)
                fitScaleSpring.jump(targetFitScale)
            clampPan()
        }
        onWidthChanged: syncFitOnResize()
        onHeightChanged: syncFitOnResize()
        onPaintedWidthChanged: syncFitOnResize()
        onPaintedHeightChanged: syncFitOnResize()

        function clampPan() {
            const fit = targetFitScale
            const visW = (quarterTurned ? paintedHeight : paintedWidth) * fit * zoom
            const visH = (quarterTurned ? paintedWidth : paintedHeight) * fit * zoom
            const mx = Math.max(0, (visW - width) / 2)
            const my = Math.max(0, (visH - height) / 2)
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
            Rotation {
                origin.x: image.width / 2
                origin.y: image.height / 2
                angle: angleSpring.value
            },
            Scale {
                origin.x: image.width / 2
                origin.y: image.height / 2
                xScale: fitScaleSpring.value * image.zoom
                yScale: fitScaleSpring.value * image.zoom
            },
            Translate { x: image.panX; y: image.panY }
        ]
        anchors.fill: parent
        anchors.margins: root.margins

        // Sized by hand: with PreserveAspectFit, Qt reads the picture so it
        // covers sourceSize, a small one blown up and a long one far too big.
        Item {
            id: paper
            anchors.centerIn: parent
            width: image.paintedWidth
            height: image.paintedHeight
            Image {
                id: small
                objectName: "zoomImagePreview"
                anchors.fill: parent
                visible: picture.status !== Image.Ready
                autoTransform: true
                asynchronous: true
                fillMode: Image.PreserveAspectCrop
            }
            Image {
                id: picture
                anchors.fill: parent
                autoTransform: true
                asynchronous: true
                sourceSize: Qt.size(root.readSize, root.readSize)
                smooth: true
                mipmap: true
            }
            // The whole picture over the reduced one while it's looked at up
            // close; one too large to open just stays reduced.
            Image {
                objectName: "zoomImageWhole"
                anchors.fill: parent
                visible: status === Image.Ready
                autoTransform: true
                asynchronous: true
                source: root.closeUp && root.reduced && picture.status === Image.Ready ? picture.source : ""
                fillMode: Image.PreserveAspectFit
                mipmap: true
            }
        }
    }
}
