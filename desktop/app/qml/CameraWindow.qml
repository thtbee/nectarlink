// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The phone's camera in a window of its own (Discussion 941): the picture
// the virtual webcam gets, in a frameless window that moves, resizes with
// the picture's shape, turns and stays on top. It shares the webcam's
// stream; closing it stops the camera only if this window started it.
Window {
    id: win
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    readonly property bool running: Webcam.phase === "streaming" || Webcam.phase === "asking"
    readonly property bool streaming: Webcam.phase === "streaming"
    readonly property string deviceName: Webcam.windowDeviceName
    // Clockwise, in degrees. Only this window's picture turns, not the webcam's.
    property int turn: 0
    readonly property bool turned: turn === 90 || turn === 270
    property bool onTop: true
    readonly property bool minimized: visibility === Window.Minimized
    // Pictures are only made for the window while it can show them.
    readonly property bool previewWanted: streaming && visible && !minimized && visibility !== Window.Hidden

    // Whether a tap on the picture can focus the phone's camera there.
    readonly property bool canTapFocus: streaming && Webcam.activeSource === "camera" && Webcam.controls.length > 0
        && JSON.parse(Webcam.controls).focus !== null && JSON.parse(Webcam.controls).focus.tap

    // Focus where `at` (in the picture's own space) was tapped: a fraction of the
    // picture as it's shown, whichever way this window has turned it.
    function focusAtPoint(at, hold) {
        const r = video.pictureRect()
        if (r.width <= 0 || r.height <= 0)
            return
        const x = (at.x - r.x) / r.width
        const y = (at.y - r.y) / r.height
        if (x < 0 || x > 1 || y < 0 || y > 1)
            return
        Webcam.focusAt(x, y, hold)
        focusRing.showAt(video.mapToItem(content, at.x, at.y), hold)
    }

    // Whether the phone is connected, as far as the list of devices says.
    readonly property bool deviceOnline: {
        const row = DeviceList.revision >= 0 ? DeviceList.rowOf(Webcam.windowDevice) : -1
        return row < 0 || DeviceList.roleAt(row, "online") === true
    }
    // The camera streams all the time: two seconds without a new picture and
    // it has stopped, though noticing that the phone is gone takes longer.
    property bool stalled: false
    readonly property bool watchesPictures: previewWanted && Webcam.activeSource === "camera" && video.frames > 0
    onWatchesPicturesChanged: stalled = false
    Timer {
        id: stallTimer
        interval: 2000
        running: win.watchesPictures && !win.stalled
        onTriggered: win.stalled = true
    }
    Connections {
        target: video
        function onFramesChanged() {
            win.stalled = false
            if (win.watchesPictures)
                stallTimer.restart()
        }
        function onFrameSizeChanged() {
            if (video.frameSize.width > 0 && video.frameSize.height > 0)
                win.lastFrame = video.frameSize
        }
    }

    // The picture's shape as shown (width over height), 16:9 until the first
    // one; the last one's once it's gone, so the window keeps its shape.
    property size lastFrame: Qt.size(0, 0)
    readonly property real shape: {
        const f = video.frameSize.width > 0 ? video.frameSize : lastFrame
        if (f.width <= 0 || f.height <= 0)
            return turned ? 9 / 16 : 16 / 9
        return turned ? f.height / f.width : f.width / f.height
    }

    title: deviceName.length > 0 ? qsTr("Camera · %1").arg(deviceName) : qsTr("Phone camera · NectarLink")
    // Beside a picture in a window whose size isn't ours, the theme shows.
    color: Qt.platform.os === "linux" && placement.given && streaming ? Theme.surface : "black"
    flags: Qt.Window | Qt.FramelessWindowHint | (onTop ? Qt.WindowStaysOnTopHint : 0)
    // Room for the controls either way up.
    minimumWidth: 180
    minimumHeight: 180
    width: 480
    height: 320

    // Placed from what was saved, or at the bottom right of the screen.
    property bool placed: false
    // The last place and size it had by itself, not in a tile; empty until it had one.
    property rect ownPlace: Qt.rect(0, 0, 0, 0)
    // A size being set here, not by the user.
    property bool adjusting: false
    property real lastWidth: 0
    property real lastHeight: 0

    readonly property real screenWidth: Screen.width > 0 ? Screen.width : 1920
    readonly property real screenHeight: Screen.height > 0 ? Screen.height : 1080

    WindowPlacement {
        id: placement
        window: win
        view: video
        // Out of its tile, it takes the picture's shape again.
        onReleasedChanged: if (released && win.placed) shapeTimer.restart()
    }

    function placeOnScreen(px, py, w, h) {
        const spot = placement.spot(px, py, w, h, Qt.application.screens, Screen)
        x = spot.x
        y = spot.y
    }

    function setSize(w, h) {
        adjusting = true
        placement.resize(Math.max(minimumWidth, Math.round(w)), Math.max(minimumHeight, Math.round(h)))
        adjusting = false
        lastWidth = width
        lastHeight = height
    }

    // The window takes the picture's shape, keeping its long side and its
    // middle, within the screen: after the first picture, a turn, or the
    // phone or camera changing which way up it streams.
    function fitShape() {
        if (!placed || !placement.windowed() || video.sizing || placement.keepsSize())
            return
        if (Math.abs(width / height / shape - 1) < 0.02)
            return
        const longSide = Math.max(width, height)
        let w = shape >= 1 ? longSide : longSide * shape
        let h = shape >= 1 ? longSide / shape : longSide
        const scale = Math.min(1, screenWidth * 0.9 / w, screenHeight * 0.9 / h)
        w *= scale
        h *= scale
        const middleX = x + width / 2
        const middleY = y + height / 2
        setSize(w, h)
        placeOnScreen(Math.round(middleX - width / 2), Math.round(middleY - height / 2), width, height)
        savePlace()
    }
    onShapeChanged: fitShape()

    // A moment after a resize the picture's shape is put back: the side
    // moved less follows the one moved more. On Windows the edges already
    // keep the shape while they're dragged (VideoView.keepShape); this
    // catches snapping and the other systems.
    function followShape() {
        if (!placement.windowed() || video.sizing)
            return
        if (placement.keepsSize()) {
            lastWidth = width
            lastHeight = height
            return
        }
        if (placement.released) {
            placement.released = false
            fitShape()
            return
        }
        if (Math.abs(width / height / shape - 1) >= 0.02) {
            const byWidth = Math.abs(width - lastWidth) / Math.max(1, lastWidth)
                          >= Math.abs(height - lastHeight) / Math.max(1, lastHeight)
            if (byWidth)
                setSize(width, width / shape)
            else
                setSize(height * shape, height)
        } else {
            lastWidth = width
            lastHeight = height
        }
        savePlace()
    }
    Timer {
        id: shapeTimer
        interval: 250
        onTriggered: win.followShape()
    }
    Timer {
        id: moveTimer
        interval: 400
        onTriggered: win.savePlace()
    }
    // An edge let go after a pause mid-drag: the shape is checked then.
    Connections {
        target: video
        function onSizingChanged() {
            if (!video.sizing && win.placed)
                shapeTimer.restart()
        }
    }
    onWidthChanged: if (placed && !adjusting) shapeTimer.restart()
    onHeightChanged: if (placed && !adjusting) shapeTimer.restart()
    onXChanged: if (placed) moveTimer.restart()
    onYChanged: if (placed) moveTimer.restart()
    onTurnChanged: savePlace()
    onOnTopChanged: savePlace()

    function savePlace() {
        if (!placed)
            return
        // In a tile only the turn and keep on top are the user's.
        if (placement.windowed() && !placement.isGiven())
            ownPlace = Qt.rect(x, y, width, height)
        Webcam.saveWindowPlace(ownPlace.x, ownPlace.y, ownPlace.width, ownPlace.height, onTop, turn)
    }

    function turnPicture() {
        turn = (turn + 90) % 360
    }

    // Brought back when it's asked for again while it's open.
    function bringToFront() {
        if (minimized)
            showNormal()
        raise()
        requestActivate()
    }

    // Edges and corners resize the window. Where the system can't take over
    // (macOS), the drag is followed here, keeping the picture's shape.
    function resizeFrom(edges, start, dx, dy) {
        let w = start.width
        let h = start.height
        if (edges & Qt.LeftEdge)
            w = start.width - dx
        else if (edges & Qt.RightEdge)
            w = start.width + dx
        if (edges & Qt.TopEdge)
            h = start.height - dy
        else if (edges & Qt.BottomEdge)
            h = start.height + dy
        if (edges & (Qt.LeftEdge | Qt.RightEdge))
            h = w / shape
        else
            w = h * shape
        setSize(w, h)
        x = edges & Qt.LeftEdge ? start.x + start.width - width : start.x
        y = edges & Qt.TopEdge ? start.y + start.height - height : start.y
    }

    onPreviewWantedChanged: Webcam.setPreviewVisible("window", previewWanted)

    Component.onCompleted: {
        let saved = {}
        try {
            saved = JSON.parse(Webcam.windowPlace())
        } catch (e) {}
        onTop = saved.onTop !== false
        turn = [0, 90, 180, 270].indexOf(saved.turn) >= 0 ? saved.turn : 0
        if ((saved.width || 0) > 0 && (saved.height || 0) > 0) {
            ownPlace = Qt.rect(saved.x || 0, saved.y || 0, saved.width, saved.height)
            setSize(saved.width, saved.height)
            placeOnScreen(saved.x || 0, saved.y || 0, width, height)
        } else {
            const w = Math.min(480, screenWidth * 0.4)
            setSize(shape >= 1 ? w : w * shape, shape >= 1 ? w / shape : w)
            placeOnScreen(Screen.virtualX + screenWidth - width - 32,
                          Screen.virtualY + screenHeight - height - 96, width, height)
        }
        // Shown once it has its place, so it doesn't jump there.
        visible = true
        Webcam.setPreviewVisible("window", previewWanted)
        Qt.callLater(() => {
            win.placed = true
            win.fitShape()
        })
    }
    Component.onDestruction: Webcam.setPreviewVisible("window", false)

    onClosing: {
        savePlace()
        Webcam.closeWindow()
    }

    Shortcut {
        sequences: [StandardKey.Close]
        onActivated: win.close()
    }

    FocusScope {
        id: content
        objectName: "cameraContent"
        anchors.fill: parent
        focus: true

        function focusToolbarEdge(fromEnd) {
            wakeTimer.restart()
            const list = [switchBtn, turnBtn, pinBtn, minimizeBtn, closeBtn]
            const step = fromEnd ? -1 : 1
            for (let i = fromEnd ? list.length - 1 : 0; i >= 0 && i < list.length; i += step) {
                const btn = list[i]
                if (btn.visible && btn.enabled) {
                    btn.forceActiveFocus(fromEnd ? Qt.BacktabFocusReason : Qt.TabFocusReason)
                    return true
                }
            }
            return false
        }

        function handleKey(event) {
            if (event.key === Qt.Key_R && event.modifiers === Qt.ControlModifier) {
                win.turnPicture()
                event.accepted = true
                return
            }
            const isTab = event.key === Qt.Key_Tab && event.modifiers === Qt.NoModifier
            const isBacktab = (event.key === Qt.Key_Backtab
                && (event.modifiers === Qt.NoModifier || event.modifiers === Qt.ShiftModifier))
                || (event.key === Qt.Key_Tab && event.modifiers === Qt.ShiftModifier)
            if (!content.controlsShown && (isTab || isBacktab)) {
                if (content.focusToolbarEdge(isBacktab))
                    event.accepted = true
            }
        }

        Keys.onPressed: (event) => content.handleKey(event)

        HoverHandler {
            id: windowHover
        }

        VideoView {
            id: video
            anchors.centerIn: parent
            width: win.turned ? parent.height : parent.width
            height: win.turned ? parent.width : parent.height
            rotation: win.turn
            stream: "webcam"
            visible: win.streaming
            // The last picture, once no new one comes.
            opacity: win.stalled ? 0.5 : 1
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal } }
            keepShape: true
            shapeTurned: win.turned

            // A tap focuses the phone's camera there; press and hold keeps the focus.
            TapHandler {
                objectName: "cameraFocusTap"
                enabled: win.canTapFocus
                onTapped: (eventPoint) => win.focusAtPoint(eventPoint.position, false)
                onLongPressed: win.focusAtPoint(point.position, true)
            }
        }

        // Where the camera was asked to focus, for a moment.
        Rectangle {
            id: focusRing
            objectName: "cameraFocusRing"
            width: 64
            height: 64
            radius: 8
            color: "transparent"
            border.width: 2
            border.color: "white"
            opacity: 0
            visible: opacity > 0
            function showAt(pos, hold) {
                x = pos.x - width / 2
                y = pos.y - height / 2
                ringFade.stop()
                opacity = 1
                ringFade.interval = hold ? 2500 : 900
                ringFade.restart()
            }
            Timer {
                id: ringFade
                onTriggered: focusRing.opacity = 0
            }
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal } }
        }

        // Dragging the picture moves the window. Where the system can't
        // take over, the point that was pressed stays under the pointer.
        DragHandler {
            target: null
            property bool manual: false
            onActiveChanged: manual = active && !win.startSystemMove()
            onCentroidChanged: {
                if (!manual || !active)
                    return
                win.x += centroid.scenePosition.x - centroid.scenePressPosition.x
                win.y += centroid.scenePosition.y - centroid.scenePressPosition.y
            }
        }

        // The picture stopped: said on it, before the connection is given up.
        Rectangle {
            objectName: "cameraStalled"
            anchors.centerIn: parent
            visible: win.streaming && win.stalled
            width: Math.min(parent.width - 24, stalledText.implicitWidth + 28)
            height: stalledText.height + 16
            radius: Theme.radiusMd
            color: Qt.rgba(0, 0, 0, 0.68)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: stalledText.text
            Txt {
                id: stalledText
                anchors.centerIn: parent
                width: Math.min(implicitWidth, win.width - 52)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                color: "white"
                role: "body"
                Accessible.ignored: true
                text: win.deviceName.length > 0 ? qsTr("Video stopped. Waiting for %1…").arg(win.deviceName)
                                                : qsTr("Video stopped. Waiting for the phone…")
            }
        }

        // Starting, or nothing streaming: what's going on, and a way to start.
        Column {
            anchors.centerIn: parent
            width: Math.min(parent.width - 32, 320)
            spacing: 12
            visible: !win.streaming

            Spinner {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 28
                height: 28
                visible: Webcam.phase === "asking"
                color: "white"
            }
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: 32
                visible: !win.running
                name: win.deviceOnline ? Icons.video : Icons.unlink
                color: Qt.rgba(1, 1, 1, 0.7)
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
                color: "white"
                role: "body"
                text: !win.running && !win.deviceOnline
                      ? qsTr("%1 is offline.").arg(win.deviceName.length > 0 ? win.deviceName : qsTr("The phone"))
                      : Webcam.phase === "asking"
                      ? (Webcam.statusText.length > 0 ? Webcam.statusText : qsTr("Starting the camera…"))
                      : Webcam.phase === "ended" && Webcam.statusText.length > 0
                      ? Webcam.statusText
                      : qsTr("The camera is off.")
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: !win.running && win.deviceOnline
                enabled: Webcam.windowDevice.length > 0
                variant: "tonal"
                size: "sm"
                iconPath: Icons.video
                text: qsTr("Start camera")
                onClicked: Webcam.openWindow(Webcam.windowDevice)
            }
        }

        // Shown for a moment when the window opens, then while the pointer is over it.
        Timer {
            id: wakeTimer
            objectName: "cameraWakeTimer"
            interval: 2500
            running: true
        }
        // A finger doesn't hover: a tap on the picture shows the controls.
        TapHandler {
            acceptedDevices: PointerDevice.TouchScreen | PointerDevice.Stylus
            onTapped: wakeTimer.restart()
        }
        readonly property bool controlsShown: windowHover.hovered || wakeTimer.running || !win.streaming
            || switchBtn.activeFocus || turnBtn.activeFocus || pinBtn.activeFocus
            || minimizeBtn.activeFocus || closeBtn.activeFocus

        // The phone's name, opposite the controls.
        Rectangle {
            anchors.left: parent.left
            anchors.leftMargin: 10
            y: 10
            width: Math.min(nameText.implicitWidth + 24, Math.max(0, parent.width - toolbar.width - 30))
            height: 30
            radius: 15
            color: Theme.overlayFill
            visible: win.deviceName.length > 0 && width > 48
            opacity: content.controlsShown ? 1 : 0
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            Txt {
                id: nameText
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
                role: "caption"
                color: "white"
                text: win.deviceName
            }
        }

        // Controls at the trailing edge.
        Rectangle {
            id: toolbar
            objectName: "cameraToolbar"
            anchors.right: parent.right
            anchors.rightMargin: Math.min(10, parent.width - width - 2)
            y: 10
            width: buttons.implicitWidth + 8
            height: buttons.implicitHeight + 6
            radius: 20
            color: Theme.overlayFill
            opacity: content.controlsShown ? 1 : 0
            visible: content.controlsShown || opacity > 0
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            onVisibleChanged: {
                if (!visible) {
                    const list = [switchBtn, turnBtn, pinBtn, minimizeBtn, closeBtn]
                    for (let i = 0; i < list.length; ++i)
                        list[i].focus = false
                }
            }

            Row {
                id: buttons
                anchors.centerIn: parent

                IconButton {
                    id: switchBtn
                    visible: Webcam.activeSource === "camera"
                    iconPath: Icons.switchCamera
                    iconColor: "white"
                    label: Webcam.camera === "front" ? qsTr("Use the back camera") : qsTr("Use the front camera")
                    onClicked: Webcam.setCamera(Webcam.camera === "front" ? "back" : "front")
                }
                IconButton {
                    id: turnBtn
                    iconPath: Icons.turnRight
                    iconColor: "white"
                    label: Format.withKeys(qsTr("Turn the picture (Ctrl+R)"))
                    onClicked: win.turnPicture()
                }
                IconButton {
                    id: pinBtn
                    iconPath: Icons.pin
                    lit: win.onTop
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: win.onTop ? qsTr("Don't keep on top") : qsTr("Keep on top")
                    onClicked: win.onTop = !win.onTop
                }
                IconButton {
                    id: minimizeBtn
                    // A borderless window can't be minimized on macOS.
                    visible: Qt.platform.os !== "osx"
                    iconPath: Icons.minimize
                    iconColor: "white"
                    label: qsTr("Minimize")
                    onClicked: win.showMinimized()
                }
                IconButton {
                    id: closeBtn
                    iconPath: Icons.close
                    iconColor: "white"
                    label: Webcam.windowOwnsStream ? qsTr("Close and stop the camera") : qsTr("Close")
                    onClicked: win.close()
                }
            }
        }
    }

    // Edges and corners to resize by, over everything else.
    component Edge: MouseArea {
        required property int edges
        property point pressedAt
        property rect start
        property bool manual: false
        hoverEnabled: true
        cursorShape: (edges === (Qt.LeftEdge | Qt.TopEdge) || edges === (Qt.RightEdge | Qt.BottomEdge))
            ? Qt.SizeFDiagCursor
            : (edges === (Qt.RightEdge | Qt.TopEdge) || edges === (Qt.LeftEdge | Qt.BottomEdge))
            ? Qt.SizeBDiagCursor
            : (edges & (Qt.LeftEdge | Qt.RightEdge)) ? Qt.SizeHorCursor : Qt.SizeVerCursor
        onPressed: (mouse) => {
            manual = !win.startSystemResize(edges)
            if (manual) {
                pressedAt = mapToGlobal(mouse.x, mouse.y)
                start = Qt.rect(win.x, win.y, win.width, win.height)
            }
        }
        onPositionChanged: (mouse) => {
            if (!manual || !pressed)
                return
            const at = mapToGlobal(mouse.x, mouse.y)
            win.resizeFrom(edges, start, at.x - pressedAt.x, at.y - pressedAt.y)
        }
        onReleased: {
            if (manual)
                win.savePlace()
            manual = false
        }
        onCanceled: manual = false
    }
    readonly property int grip: 6
    Edge { edges: Qt.LeftEdge; x: 0; y: win.grip; width: win.grip; height: parent.height - 2 * win.grip }
    Edge { edges: Qt.RightEdge; x: parent.width - win.grip; y: win.grip; width: win.grip; height: parent.height - 2 * win.grip }
    Edge { edges: Qt.TopEdge; x: win.grip; y: 0; width: parent.width - 2 * win.grip; height: win.grip }
    Edge { edges: Qt.BottomEdge; x: win.grip; y: parent.height - win.grip; width: parent.width - 2 * win.grip; height: win.grip }
    Edge { edges: Qt.LeftEdge | Qt.TopEdge; x: 0; y: 0; width: 2 * win.grip; height: 2 * win.grip }
    Edge { edges: Qt.RightEdge | Qt.TopEdge; x: parent.width - 2 * win.grip; y: 0; width: 2 * win.grip; height: 2 * win.grip }
    Edge { edges: Qt.LeftEdge | Qt.BottomEdge; x: 0; y: parent.height - 2 * win.grip; width: 2 * win.grip; height: 2 * win.grip }
    Edge { edges: Qt.RightEdge | Qt.BottomEdge; x: parent.width - 2 * win.grip; y: parent.height - 2 * win.grip; width: 2 * win.grip; height: 2 * win.grip }
}
