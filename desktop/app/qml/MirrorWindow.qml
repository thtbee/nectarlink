// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// A phone's screen, or one of its apps, in a window of its own, sized like
// the phone. One per mirroring (`mirrorKey`); closing it ends that one.
Window {
    id: win
    required property string mirrorKey
    // This window's mirroring (see Mirror.windows).
    readonly property var info: {
        try {
            return JSON.parse(Mirror.windows).find(w => w.key === mirrorKey) || ({})
        } catch (e) {
            return ({})
        }
    }
    readonly property string deviceName: info.name || ""
    readonly property string phase: info.phase || ""
    readonly property bool canControl: info.canControl === true

    visible: true
    // Recording and a dark phone screen show in the title, where they cover
    // nothing of the app (#340).
    title: [info.app ? qsTr("%1 · %2").arg(info.title).arg(deviceName)
                     : deviceName.length > 0 ? qsTr("%1 · NectarLink").arg(deviceName) : qsTr("Phone screen · NectarLink"),
            info.recording === true ? qsTr("Recording") : "",
            info.screenOff === true ? qsTr("Phone screen off") : ""].filter(t => t.length > 0).join(" · ")
    color: "black"
    minimumWidth: 240
    minimumHeight: 240
    flags: Qt.Window

    readonly property bool fullscreen: visibility === Window.FullScreen
    readonly property bool fullscreenGeometry: fullscreen || fullscreenRestoreTimer.running
    property int lastWindowedVisibility: Window.Windowed
    property rect boundsBeforeFullscreen: Qt.rect(0, 0, 0, 0)

    onVisibilityChanged: {
        if (win.visibility === Window.Windowed || win.visibility === Window.Maximized)
            lastWindowedVisibility = win.visibility
    }

    function toggleFullscreen() {
        const wayland = Qt.platform.pluginName.startsWith("wayland")
        if (fullscreen) {
            const bounds = boundsBeforeFullscreen
            fullscreenRestoreTimer.restart()
            if (wayland) {
                video.setWindowFullscreen(false)
            } else if (lastWindowedVisibility === Window.Maximized) {
                showMaximized()
            } else {
                showNormal()
                if (bounds.width > 0) {
                    width = bounds.width
                    height = bounds.height
                    placeOnScreen(bounds.x, bounds.y, bounds.width, bounds.height)
                }
            }
            return
        }
        if (!wayland && Qt.platform.os !== "osx" && visibility === Window.Windowed)
            boundsBeforeFullscreen = Qt.rect(x, y, width, height)
        if (info.app && sized)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
        if (wayland)
            video.setWindowFullscreen(true)
        else
            showFullScreen()
    }

    // The compositor restores geometry asynchronously. Keep that configure
    // out of the phone's normal window resize and geometry saving paths.
    Timer {
        id: fullscreenRestoreTimer
        interval: resizeTimer.interval
    }
    Shortcut {
        sequence: "F11"
        enabled: win.fullscreen || win.phase === "showing" && win.sized
        autoRepeat: false
        onActivated: win.toggleFullscreen()
    }
    Shortcut {
        sequence: "Escape"
        enabled: win.fullscreen
        autoRepeat: false
        onActivated: win.toggleFullscreen()
    }

    onFullscreenChanged: {
        fullscreenToolbarTimer.stop()
        if (fullscreen) {
            resizeTimer.stop()
            screenResizeTimer.stop()
            moveTimer.stop()
            settleTimer.stop()
            resizing = false
        } else {
            boundsBeforeFullscreen = Qt.rect(0, 0, 0, 0)
            fullscreenRestoreTimer.restart()
        }
        if (phase === "showing")
            video.forceActiveFocus()
    }

    // A phone-shaped window the first time a picture arrives (portrait or
    // landscape), within the screen, or restored to where the user left it.
    readonly property size frame: video.frameSize
    property bool sized: false
    property bool readyForResize: false

    // An app window whose display follows its size (see Mirror.setFlexible);
    // otherwise the display keeps the phone's resolution and the window its shape.
    readonly property bool flexible: info.app === true && info.flexible !== false
    // Light and dark swapped in the picture, for apps with no dark mode.
    readonly property bool dark: info.dark === true
    // A flexible window between its size changing and the phone's picture
    // of the new size: frost covers it (see `frost`), and the phone is told
    // the size once, when the edge is let go.
    property bool resizing: false

    function frameFitsWindow() {
        return frame.width > 0 && height - strip > 0
            && Math.abs((frame.width / frame.height) / (width / (height - strip)) - 1) < 0.03
    }

    // The window has the size it's staying at: remember it, and tell the phone.
    function sizeSettled() {
        resizeTimer.stop()
        if (!info.app || !sized || fullscreenGeometry)
            return
        Mirror.saveGeometry(mirrorKey, x, y, width, height)
        if (phase === "showing")
            Mirror.resize(mirrorKey, width, height - strip)
        if (!resizing)
            return
        if (frameFitsWindow() || phase !== "showing")
            resizing = false
        else
            settleTimer.restart()
    }

    function windowResized() {
        if (!info.app || !sized || !readyForResize || fullscreenGeometry)
            return
        if (flexible) {
            resizing = true
            settleTimer.stop()
        }
        resizeTimer.restart()
    }

    // Turned on: the display takes the window's size, as after a resize.
    onFlexibleChanged: if (flexible && sized && phase === "showing") windowResized()

    // A size change without an edge being dragged (maximized, snapped, or any
    // on Linux and macOS) has settled when no other follows.
    Timer {
        id: resizeTimer
        interval: 300
        repeat: false
        onTriggered: if (!video.sizing) win.sizeSettled()
    }

    // Ctrl + wheel: a spin of several notches reaches the phone as one
    // change, since each one makes the app lay itself out again.
    Timer {
        id: zoomTimer
        property int steps: 0
        interval: 120
        onTriggered: {
            const changed = Mirror.changeZoom(win.mirrorKey, steps)
            steps = 0
            if (!changed) {
                win.zooming = false
                return
            }
            win.applyZoom()
            zoomGiveUpTimer.restart()
            win.zoomSent = true
            win.zoomMaybeDone()
        }
    }
    // The app's zoom is changing: frost with a spinner covers the window
    // from the wheel's first notch until the phone's picture looks
    // different from the one under the frost, which is the app drawn at its
    // new size (the picture's own size doesn't change).
    property bool zooming: false
    property bool zoomSent: false
    readonly property bool frosted: resizing || zooming
    onZoomingChanged: if (!zooming) zoomSent = false
    function zoomMaybeDone() {
        if (zooming && zoomSent && !zoomTimer.running && frostView.changedSinceFrozen) {
            zooming = false
            zoomGiveUpTimer.stop()
        }
    }
    // An app that looks the same at its new size, or never draws again.
    Timer {
        id: zoomGiveUpTimer
        interval: 5000
        onTriggered: win.zooming = false
    }
    Connections {
        target: frostView
        function onChangedSinceFrozenChanged() { win.zoomMaybeDone() }
    }
    // The app's zoom reaches the phone with a resize; a window that isn't
    // flexible sends one of the size its display already has.
    function applyZoom() {
        if (flexible && !fullscreenGeometry)
            Mirror.resize(mirrorKey, width, height - strip)
        else if (frame.width > 0)
            Mirror.zoomDisplay(mirrorKey, frame.width, frame.height)
    }
    // A window that isn't flexible never resizes its display, so an app's
    // remembered zoom is applied once, when its picture first comes.
    property bool zoomApplied: false

    // In case the phone keeps the size it has (no picture of the new one comes).
    Timer {
        id: settleTimer
        interval: 2000
        // Not under an edge grabbed again before the last resize settled.
        onTriggered: if (!video.sizing) win.resizing = false
    }

    // An edge held (Windows): frost from the moment it's grabbed until it's
    // let go and the phone has caught up.
    Connections {
        target: video
        function onSizingChanged() {
            if (!win.info.app || !win.sized)
                return
            if (!video.sizing)
                win.sizeSettled()
            else if (win.flexible)
                win.resizing = true
        }
    }

    Timer {
        id: moveTimer
        interval: 300
        repeat: false
        onTriggered: {
            if (win.sized && !win.fullscreenGeometry)
                Mirror.saveGeometry(win.mirrorKey, win.x, win.y, win.width, win.height)
        }
    }

    // The phone's screen keeps the phone's shape (#358): a moment after a
    // resize, the side moved less follows the one moved more, so no black bars
    // show beside the picture. Maximized or full screen, it's left alone.
    property real lastWidth: 0
    property real lastHeight: 0
    Timer {
        id: screenResizeTimer
        interval: 250
        repeat: false
        onTriggered: {
            if (win.info.app || !win.sized || win.frame.width <= 0)
                return
            if (win.visibility === Window.Maximized || win.fullscreenGeometry)
                return
            const aspect = win.frame.width / win.frame.height
            const picH = win.height - win.strip
            const byWidth = Math.abs(win.width - win.lastWidth) / Math.max(1, win.lastWidth)
                          >= Math.abs(win.height - win.lastHeight) / Math.max(1, win.lastHeight)
            win.fitScreen(byWidth ? Math.max(win.width, win.width / aspect)
                                  : Math.max(picH, picH * aspect))
            Mirror.saveGeometry(win.mirrorKey, win.x, win.y, win.width, win.height)
        }
    }

    // The phone's screen at its own shape, its long side `longSide`, within
    // the screen it's on.
    function fitScreen(longSide) {
        const availW = Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920
        const availH = Screen.desktopAvailableHeight > 0 ? Screen.desktopAvailableHeight : 1080
        const scale = Math.min(longSide / Math.max(frame.width, frame.height),
                               availW * 0.95 / frame.width, (availH * 0.95 - strip) / frame.height)
        readyForResize = false
        width = Math.max(minimumWidth, Math.round(frame.width * scale))
        height = Math.max(minimumHeight, Math.round(frame.height * scale) + strip)
        lastWidth = width
        lastHeight = height
        Qt.callLater(() => { win.readyForResize = true })
    }

    onWidthChanged: {
        if (!sized || !readyForResize || fullscreenGeometry)
            return
        if (info.app)
            windowResized()
        else
            screenResizeTimer.restart()
    }
    onHeightChanged: {
        if (!sized || !readyForResize || fullscreenGeometry)
            return
        if (info.app)
            windowResized()
        else
            screenResizeTimer.restart()
    }
    onXChanged: if (sized && readyForResize && !fullscreenGeometry) moveTimer.restart()
    onYChanged: if (sized && readyForResize && !fullscreenGeometry) moveTimer.restart()
    onPhaseChanged: {
        if (phase === "showing" && info.app && sized && !fullscreenGeometry)
            resizeTimer.restart()
        // Typing goes to the picture again, not to the hidden Try again button.
        if (phase === "showing")
            video.forceActiveFocus()
    }
    WindowPlacement {
        id: windowPlacement
    }
    function placeOnScreen(px, py, w, h) {
        const spot = windowPlacement.spot(px, py, w, h, Qt.application.screens, Screen)
        x = spot.x
        y = spot.y
    }

    onActiveChanged: if (win.active) Mirror.syncClipboardOnFocus(win.mirrorKey)

    onFrameChanged: {
        if (frame.width <= 0) {
            zoomApplied = false
            return
        }
        if (info.app && !flexible && !zoomApplied) {
            zoomApplied = true
            if ((info.zoom || 100) !== 100)
                applyZoom()
        }
        const availW = Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920
        const availH = Screen.desktopAvailableHeight > 0 ? Screen.desktopAvailableHeight : 1080
        if (!sized && info.app && (info.savedWidth || 0) >= 240 && (info.savedHeight || 0) >= 240) {
            readyForResize = false
            const w = Math.max(240, Math.min(Math.round(availW * 0.95), info.savedWidth))
            const h = Math.max(240, Math.min(Math.round(availH * 0.95), info.savedHeight))
            width = w
            height = h
            if (info.savedX !== null && info.savedX !== undefined && info.savedY !== null && info.savedY !== undefined) {
                placeOnScreen(info.savedX, info.savedY, w, h)
            }
            sized = true
            Qt.callLater(() => { win.readyForResize = true })
            return
        }
        // Mid-resize, a picture of the old shape is not the app turning; one
        // of the new shape ends the resize.
        if (sized && info.app && resizing) {
            if (!video.sizing && !resizeTimer.running && frameFitsWindow()) {
                resizing = false
                settleTimer.stop()
            }
            return
        }
        // Keep the outer window fixed when the picture rotates in these states.
        if (sized && (visibility === Window.Maximized || fullscreenGeometry))
            return
        // An app that only runs one way up turned the phone's display (#126):
        // the window takes the app's shape, and its usual resize tells the
        // phone the matching size.
        if (sized && info.app && (frame.width > frame.height) !== (width > height - strip)) {
            const turnedW = Math.max(240, Math.min(Math.round(availW * 0.95), height - strip))
            const turnedH = Math.max(240, Math.min(Math.round(availH * 0.95), width + strip))
            width = turnedW
            height = turnedH
            placeOnScreen(x, y, turnedW, turnedH)
            return
        }
        // The phone's screen: at the size it was left at, whichever way up
        // the phone is now (the long side is what's kept), and the same size
        // when the phone turns.
        if (!info.app) {
            const saved = Math.max(info.savedWidth || 0, info.savedHeight || 0)
            if (!sized) {
                fitScreen(saved >= 240 ? saved : Math.min(availH * 0.85 * Math.max(frame.width, frame.height) / frame.height,
                                                          availW * 0.85 * Math.max(frame.width, frame.height) / frame.width,
                                                          Math.max(frame.width, frame.height)))
                if (saved >= 240 && info.savedX !== null && info.savedX !== undefined
                        && info.savedY !== null && info.savedY !== undefined)
                    placeOnScreen(info.savedX, info.savedY, width, height)
                sized = true
            } else if (Math.abs(width / (height - strip) - frame.width / frame.height) > 0.05) {
                fitScreen(Math.max(width, height - strip))
            }
            return
        }
        // At the phone's resolution, an app window takes the picture's shape
        // at its height, so it has no bars.
        if (sized && info.app && !flexible && Math.abs(width / (height - strip) - frame.width / frame.height) > 0.02) {
            const shape = frame.width / frame.height
            const h = Math.min(height - strip, availW * 0.95 / shape)
            readyForResize = false
            width = Math.max(240, Math.round(h * shape))
            height = Math.max(240, Math.round(h) + strip)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
            Qt.callLater(() => { win.readyForResize = true })
            return
        }
        const maxH = availH * 0.85
        const maxW = availW * 0.85
        const scale = Math.min((maxH - strip) / frame.height, maxW / frame.width, 1)
        if (!sized) {
            readyForResize = false
            width = Math.round(frame.width * scale)
            height = Math.round(frame.height * scale) + strip
            sized = true
            if (info.app)
                Mirror.saveGeometry(mirrorKey, x, y, width, height)
            Qt.callLater(() => { win.readyForResize = true })
        }
    }
    width: 420
    height: 860

    // The toolbar's own strip above or below the picture, when it has one
    // (#549): room for it, and for the navigation keys under it when the
    // window is too narrow for them beside it. The window is that much taller.
    readonly property real strip: !fullscreen && Preferences.mirrorToolbarOutside && !Preferences.hideMirrorToolbar
        ? (!info.app && !navPill.besideToolbar ? 96 : 52) : 0
    property real lastStrip: 0
    Component.onCompleted: lastStrip = strip
    onStripChanged: {
        const grew = strip - lastStrip
        lastStrip = strip
        if (sized && visibility !== Window.Maximized && !fullscreenGeometry)
            height = Math.max(minimumHeight, height + grew)
    }

    readonly property bool staysOnTop: win.flags & Qt.WindowStaysOnTopHint

    function toggleStayOnTop() {
        win.flags = win.staysOnTop
            ? Qt.Window
            : Qt.WindowStaysOnTopHint | Qt.Window
    }

    onClosing: {
        if (info.app && sized && !fullscreenGeometry)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
        Mirror.stop(mirrorKey)
    }

    VideoView {
        id: video
        anchors.fill: parent
        anchors.topMargin: win.toolbarBottom ? 0 : win.strip
        anchors.bottomMargin: win.toolbarBottom ? win.strip : 0
        stream: win.mirrorKey
        keepShape: win.info.app === true && !win.flexible
        fillsNearShape: win.info.app === true
        windowIcon: win.info.icon || ""
        layer.enabled: win.dark
        layer.effect: ShaderEffect {
            fragmentShader: "qrc:/shaders/darken.frag.qsb"
        }
        windowAppId: win.info.app && (win.info.pkg || "").length > 0
            ? "Nectarlink.App." + (win.info.device || "").slice(0, 8) + "." + win.info.pkg
            : ""
        // Pinned to the taskbar, it opens this app again (#465).
        windowRelaunch: {
            if (!win.info.app || (win.info.pkg || "").length === 0) return ""
            const relaunch = Mirror.relaunch(win.info.device || "", win.info.pkg)
            if (relaunch.length === 0) return ""
            const r = JSON.parse(relaunch)
            r.name = (win.info.title || win.info.pkg).replace(/^@+/, "")
            return JSON.stringify(r)
        }
        focus: true
        acceptsText: win.phase === "showing" && win.canControl
        // The emoji panel (Win+.) and input methods give finished text here
        // instead of as key presses.
        onTextCommitted: (text) => Mirror.text(win.mirrorKey, text)

        // Where on the phone's screen a point in the window is (0 to 1).
        function at(x, y) {
            const r = pictureRect()
            return { x: (x - r.x) / Math.max(1, r.width), y: (y - r.y) / Math.max(1, r.height),
                     inside: x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height }
        }

        DropArea {
            id: mirrorDropArea
            anchors.fill: parent
            enabled: win.phase === "showing"
            onEntered: (drag) => {
                Mirror.syncClipboardOnFocus(win.mirrorKey)
            }
            onDropped: (drop) => {
                const urls = []
                if (drop.urls) {
                    for (let i = 0; i < drop.urls.length; i++) {
                        urls.push(drop.urls[i].toString())
                    }
                }
                if (urls.length > 0) {
                    Mirror.syncClipboardOnFocus(win.mirrorKey)
                    Mirror.dropFiles(urls)
                }
                drop.acceptProposedAction()
            }
        }

        HoverHandler {
            id: videoHover
            onHoveredChanged: {
                if (hovered) {
                    toolbarWakeTimer.restart()
                    if (win.phase === "showing")
                        Mirror.enterWindow(win.mirrorKey)
                } else {
                    Mirror.leaveWindow()
                }
            }
        }

        // The mouse: left is a finger, right is Back (or a long press, in
        // Settings), middle is Home. Shift+click is a long press too (#341).
        MouseArea {
            id: pointer
            anchors.fill: parent
            // Not `enabled`: the wheel still zooms under the frost.
            enabled: win.phase === "showing" && !win.resizing
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
            cursorShape: win.canControl ? Qt.PointingHandCursor : Qt.ArrowCursor
            property bool down: false
            property double lastMove: 0

            // A finger held still past Android's long-press time (about half a
            // second), then lifted: the phone sees both in order, a beat apart.
            function longPress(p) {
                if (longPressTimer.running)
                    return
                Mirror.touch(win.mirrorKey, "down", p.x, p.y)
                longPressTimer.at = p
                longPressTimer.start()
            }
            Timer {
                id: longPressTimer
                property var at
                interval: 650
                onTriggered: Mirror.touch(win.mirrorKey, "up", at.x, at.y)
            }
            onPressed: (mouse) => {
                video.forceActiveFocus()
                const p = video.at(mouse.x, mouse.y)
                if (mouse.button === Qt.LeftButton && !p.inside)
                    return
                if (win.zooming)
                    return
                if (!win.canControl) {
                    hintClose.closed = false
                    hintPulse.restart()
                    Mirror.requestControl(win.mirrorKey)
                    return
                }
                if (mouse.button === Qt.RightButton && !Preferences.rightClickLongPress) {
                    Mirror.press(win.mirrorKey, "back")
                    return
                }
                if (mouse.button === Qt.RightButton || (mouse.modifiers & Qt.ShiftModifier)) {
                    if (p.inside) pointer.longPress(p)
                    return
                }
                if (mouse.button === Qt.MiddleButton) { Mirror.press(win.mirrorKey, "home"); return }
                if (!p.inside) return
                down = true
                Mirror.touch(win.mirrorKey, "down", p.x, p.y)
            }
            onDoubleClicked: (mouse) => {
                // Preserve the second phone tap when this is a double-click on the picture.
                mouse.accepted = mouse.button === Qt.LeftButton && win.sized
                    && win.frame.width > 0 && !video.at(mouse.x, mouse.y).inside
                if (mouse.accepted)
                    win.toggleFullscreen()
            }
            onPositionChanged: (mouse) => {
                if (!down || !win.canControl) return
                // About 60 a second is plenty for a finger.
                const now = Date.now()
                if (now - lastMove < 16) return
                lastMove = now
                const p = video.at(mouse.x, mouse.y)
                Mirror.touch(win.mirrorKey, "move", p.x, p.y)
            }
            onReleased: (mouse) => {
                if (!down) return
                down = false
                if (!win.canControl) return
                const p = video.at(mouse.x, mouse.y)
                Mirror.touch(win.mirrorKey, "up", p.x, p.y)
            }
            onWheel: (wheel) => {
                // Ctrl + wheel: the app draws bigger or smaller in its window.
                if ((wheel.modifiers & Qt.ControlModifier) && win.info.app === true) {
                    if (wheel.angleDelta.y !== 0) {
                        win.zooming = true
                        zoomTimer.steps += wheel.angleDelta.y > 0 ? 1 : -1
                        zoomTimer.restart()
                    }
                    return
                }
                if (!win.canControl) {
                    hintClose.closed = false
                    Mirror.requestControl(win.mirrorKey)
                    return
                }
                const p = video.at(wheel.x, wheel.y)
                if (p.inside)
                    Mirror.scroll(win.mirrorKey, p.x, p.y, -wheel.angleDelta.x / 120, -wheel.angleDelta.y / 120)
            }
        }

        // The keyboard: shortcuts for screenshots and recording work even
        // without remote control; text and navigation keys go to the phone.
        Keys.onPressed: (event) => {
            if (win.phase !== "showing")
                return
            if ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier) && event.key === Qt.Key_C) {
                Mirror.screenshotClipboard(win.mirrorKey)
                event.accepted = true
                return
            }
            if ((event.modifiers & Qt.ControlModifier) && !(event.modifiers & Qt.ShiftModifier) && event.key === Qt.Key_S) {
                Mirror.screenshotFile(win.mirrorKey)
                event.accepted = true
                return
            }
            if ((event.modifiers & Qt.ControlModifier) && !(event.modifiers & Qt.ShiftModifier) && event.key === Qt.Key_R) {
                Mirror.toggleRecording(win.mirrorKey)
                event.accepted = true
                return
            }
            if (!win.fullscreen && (event.modifiers & Qt.ControlModifier)
                    && (event.modifiers & Qt.ShiftModifier) && event.key === Qt.Key_T) {
                win.setToolbarHidden(!Preferences.hideMirrorToolbar)
                event.accepted = true
                return
            }
            if (!win.canControl)
                return
            if (Preferences.enterSends && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
                // A plain Enter presses the app's Send; with a modifier, a new line.
                if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                    Mirror.text(win.mirrorKey, "\n")
                else
                    Mirror.press(win.mirrorKey, "send")
                event.accepted = true
                return
            }
            const keys = {}
            keys[Qt.Key_Escape] = "back"
            keys[Qt.Key_Back] = "back"
            keys[Qt.Key_Home] = "home"
            keys[Qt.Key_Return] = "enter"
            keys[Qt.Key_Enter] = "enter"
            keys[Qt.Key_Backspace] = "backspace"
            keys[Qt.Key_Delete] = "delete"
            keys[Qt.Key_Left] = "left"
            keys[Qt.Key_Right] = "right"
            keys[Qt.Key_Up] = "up"
            keys[Qt.Key_Down] = "down"
            keys[Qt.Key_Tab] = "tab"
            // Copy, cut and select all on the phone; what's copied there
            // comes back with the clipboard.
            const edits = {}
            edits[Qt.Key_C] = "copy"
            edits[Qt.Key_X] = "cut"
            edits[Qt.Key_A] = "select_all"
            const ctrlOnly = (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier | Qt.MetaModifier))
                === Qt.ControlModifier
            if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_V) {
                Mirror.paste(win.mirrorKey)
                event.accepted = true
            } else if (ctrlOnly && edits[event.key] !== undefined) {
                Mirror.press(win.mirrorKey, edits[event.key])
                event.accepted = true
            } else if (keys[event.key] !== undefined) {
                Mirror.press(win.mirrorKey, keys[event.key])
                event.accepted = true
            } else if (event.text.length > 0 && event.text.charCodeAt(0) >= 32
                       && (!(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
                           // AltGr (@ on a French keyboard, say) arrives as Ctrl+Alt on Windows.
                           // A plain letter, digit or space with Ctrl+Alt is a shortcut:
                           // Qt gives Ctrl+Alt+2 the text "2" even without AltGr.
                           || ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.AltModifier)
                               && !/^[A-Za-z0-9 ]$/.test(event.text)))) {
                Mirror.text(win.mirrorKey, event.text)
                event.accepted = true
            }
        }
    }

    property int recordingElapsedSecs: 0
    function updateRecordingElapsed() {
        if (win.info.recording === true && (win.info.recordingStartedMs || 0) > 0) {
            win.recordingElapsedSecs = Math.max(0, Math.floor((Date.now() - win.info.recordingStartedMs) / 1000))
        } else {
            win.recordingElapsedSecs = 0
        }
    }
    onInfoChanged: updateRecordingElapsed()

    Timer {
        interval: 1000
        repeat: true
        running: win.info.recording === true
        onTriggered: win.updateRecordingElapsed()
    }

    function formatDuration(secs) {
        const m = Math.floor(secs / 60)
        const s = secs % 60
        return (m < 10 ? "0" + m : "" + m) + ":" + (s < 10 ? "0" + s : "" + s)
    }

    // While an app window is resized: its last picture, blurred and kept as
    // it was, covers the window with the app's icon over it. It appears at
    // once (animations barely tick while Windows drags an edge) and fades out.
    Item {
        id: frost
        anchors.fill: parent
        opacity: 0
        visible: opacity > 0
        // Set by hand, not through a Behavior: one could catch the change to
        // 1 too and animate it, and animations barely tick while Windows
        // drags an edge (least of all a shrinking one), so the frost stayed
        // half-transparent for a while.
        Connections {
            target: win
            function onFrostedChanged() {
                fadeOut.stop()
                if (win.frosted)
                    frost.opacity = 1
                else
                    fadeOut.start()
            }
        }
        NumberAnimation {
            id: fadeOut
            target: frost
            property: "opacity"
            to: 0
            duration: Theme.reduceMotion ? 0 : 180
            easing.type: Easing.OutCubic
        }
        VideoView {
            id: frostView
            anchors.fill: parent
            stream: win.mirrorKey
            frosted: true
            frozen: frost.visible
            watchChanges: win.zooming
            layer.enabled: win.dark
            layer.effect: ShaderEffect {
                fragmentShader: "qrc:/shaders/darken.frag.qsb"
            }
        }
        RoundedImage {
            anchors.centerIn: parent
            visible: (win.info.icon || "").length > 0
            width: 80
            height: 80
            radius: 20
            source: win.info.icon || ""
        }
        Spinner {
            anchors.horizontalCenter: parent.horizontalCenter
            y: parent.height / 2 + 56
            visible: win.zooming
            width: 28
            height: 28
        }
    }

    // Hiding the toolbar (D475) is for every window, and says how to get it back.
    property string localNotice: ""
    function setToolbarHidden(hidden) {
        Preferences.hideMirrorToolbar = hidden
        localNotice = hidden ? qsTr("Toolbar hidden. Ctrl+Shift+T shows it again.") : ""
        if (hidden)
            localNoticeTimer.restart()
        else
            toolbarWakeTimer.restart()
    }
    Timer {
        id: localNoticeTimer
        interval: 3000
        onTriggered: win.localNotice = ""
    }

    // Floating mirror toolbar: screenshots, MP4 recording, stay awake, screen off, and audio mute.
    Timer {
        id: toolbarWakeTimer
        interval: 1800
        repeat: false
    }
    Timer {
        id: fullscreenToolbarTimer
        interval: 600
    }
    readonly property bool fullscreenToolbarHovered: fullscreen
        && (topZoneHover.hovered || toolbarHover.hovered || navHover.hovered)
    onFullscreenToolbarHoveredChanged: {
        if (fullscreenToolbarHovered)
            fullscreenToolbarTimer.stop()
        else if (fullscreen)
            fullscreenToolbarTimer.restart()
    }
    // The toolbar sits in a corner of the window, top right unless it was
    // dragged by its grip to another one: off the app's own buttons (#340).
    readonly property bool toolbarBottom: !fullscreen && Preferences.mirrorToolbarBottom
    readonly property bool toolbarLeft: Preferences.mirrorToolbarLeft
    // Hovering this strip along the toolbar's edge shows it.
    Item {
        anchors.left: parent.left
        anchors.right: parent.right
        y: win.toolbarBottom ? parent.height - height : 0
        height: win.fullscreen ? 8 : navPill.visible && !navPill.besideToolbar ? 104 : 56
        HoverHandler { id: topZoneHover }
    }
    // The strip the toolbar has to itself (#549).
    Rectangle {
        visible: win.strip > 0
        anchors.left: parent.left
        anchors.right: parent.right
        y: win.toolbarBottom ? parent.height - height : 0
        height: win.strip
        color: "#121212"
    }
    Rectangle {
        id: toolbar
        readonly property real restX: win.toolbarLeft ? 12 : parent.width - width - 12
        readonly property real restY: win.strip > 0
            ? (win.toolbarBottom ? parent.height - height - 6 : 6)
            : win.toolbarBottom
            ? parent.height - height - 12 - (hintBanner.visible ? hintBanner.height + 12 : 0)
            : 12
        x: restX
        y: restY
        width: toolbarRow.width + 8
        height: toolbarRow.height + 6
        radius: 20
        color: Qt.rgba(0, 0, 0, 0.68)
        visible: win.phase === "showing" && video.frameSize.width > 0
            && (win.fullscreen ? win.fullscreenToolbarHovered || fullscreenToolbarTimer.running
                              : !Preferences.hideMirrorToolbar)
        readonly property bool toolbarHasFocus: flexibleBtn.activeFocus || lockBtn.activeFocus || copyShotBtn.activeFocus || saveShotBtn.activeFocus
            || recordBtn.activeFocus || stayAwakeBtn.activeFocus || screenOffBtn.activeFocus || rotateBtn.activeFocus || soundBtn.activeFocus
            || backBtn.activeFocus || homeBtn.activeFocus || recentsBtn.activeFocus || hideToolbarBtn.activeFocus
            || fullscreenBtn.activeFocus
        // Only while it's wanted: it sits over the app's own top bar (#340).
        // Recording and a dark phone screen show in the window's title instead.
        opacity: win.fullscreen || win.strip > 0 || topZoneHover.hovered || toolbarHover.hovered || navHover.hovered || toolbarWakeTimer.running
            || toolbarHasFocus || gripDrag.active ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }

        HoverHandler { id: toolbarHover }

        // Let go of a drag: the nearest corner keeps it, in every window.
        function settle() {
            const parentItem = toolbar.parent
            Preferences.mirrorToolbarLeft = toolbar.x + toolbar.width / 2 < parentItem.width / 2
            Preferences.mirrorToolbarBottom = toolbar.y + toolbar.height / 2 > parentItem.height / 2
            toolbar.x = Qt.binding(() => toolbar.restX)
            toolbar.y = Qt.binding(() => toolbar.restY)
            toolbarWakeTimer.restart()
        }

        // One row while the window is wide enough; narrower, the buttons wrap
        // onto more rows instead of running off its edge (#729).
        Flow {
            id: toolbarRow
            // The width all its shown buttons take in one row.
            readonly property real oneRow: {
                let total = 0
                let shown = 0
                for (let i = 0; i < children.length; ++i) {
                    if (children[i].visible && children[i].width > 0) {
                        total += children[i].width
                        shown += 1
                    }
                }
                return total + Math.max(0, shown - 1) * spacing
            }
            anchors.centerIn: parent
            width: Math.max(32, Math.min(oneRow, win.width - 32))
            spacing: 2

            Item {
                id: gripHandle
                visible: !win.fullscreen
                width: 20
                height: 34
                Accessible.role: Accessible.Grip
                Accessible.name: qsTr("Drag to move the toolbar to another corner")
                Icon {
                    anchors.centerIn: parent
                    width: 14
                    height: 14
                    path: Icons.grip
                    color: Qt.rgba(1, 1, 1, gripHover.hovered || gripDrag.active ? 0.95 : 0.6)
                }
                HoverHandler {
                    id: gripHover
                    cursorShape: gripDrag.active ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                }
                DragHandler {
                    id: gripDrag
                    target: toolbar
                    xAxis.minimum: 0
                    xAxis.maximum: toolbar.parent.width - toolbar.width
                    yAxis.minimum: 0
                    yAxis.maximum: toolbar.parent.height - toolbar.height
                    onActiveChanged: if (!active) toolbar.settle()
                }
            }

            IconButton {
                id: copyShotBtn
                iconPath: Icons.copy
                iconColor: "white"
                label: qsTr("Copy screenshot (Ctrl+Shift+C)")
                onClicked: Mirror.screenshotClipboard(win.mirrorKey)
            }
            IconButton {
                id: saveShotBtn
                iconPath: Icons.camera
                iconColor: "white"
                label: qsTr("Save screenshot (Ctrl+S)")
                onClicked: Mirror.screenshotFile(win.mirrorKey)
            }
            IconButton {
                id: recordBtn
                iconPath: win.info.recording === true ? Icons.stopSquare : Icons.record
                iconColor: win.info.recording === true ? Theme.error : "white"
                label: win.info.recording === true ? qsTr("Stop recording (Ctrl+R)") : qsTr("Record video (Ctrl+R)")
                onClicked: Mirror.toggleRecording(win.mirrorKey)
            }
            Txt {
                visible: win.info.recording === true
                height: 34
                verticalAlignment: Text.AlignVCenter
                leftPadding: 2
                rightPadding: 6
                role: "code"
                size: 12
                color: "white"
                text: win.formatDuration(win.recordingElapsedSecs)
            }
            IconButton {
                id: darkBtn
                iconPath: Icons.moon
                iconColor: win.dark ? Theme.primary : "white"
                label: win.dark ? qsTr("Show the picture as it is") : qsTr("Dark picture: swap light and dark")
                onClicked: Mirror.setDark(win.mirrorKey, !win.dark)
            }
            IconButton {
                id: flexibleBtn
                visible: win.info.app === true
                iconPath: Icons.resize
                iconColor: win.flexible ? Theme.primary : "white"
                label: qsTr("Flex mode")
                onClicked: Mirror.setFlexible(win.mirrorKey, !win.flexible)
            }
            IconButton {
                id: stayAwakeBtn
                visible: win.info.powerButtons !== false
                iconPath: Icons.coffee
                iconColor: win.info.stayAwake === true ? Theme.primary : "white"
                label: win.info.stayAwake === true
                    ? qsTr("Phone stays awake while mirroring (turn off)")
                    : qsTr("Keep phone awake while mirroring")
                onClicked: Mirror.setStayAwake(win.mirrorKey, !(win.info.stayAwake === true))
            }
            IconButton {
                id: screenOffBtn
                visible: win.info.canScreenOff === true && win.info.powerButtons !== false
                iconPath: Icons.screenOff
                iconColor: win.info.screenOff === true ? Theme.primary : "white"
                label: win.info.screenOff === true
                    ? qsTr("Turn phone screen back on")
                    : qsTr("Turn phone screen off while mirroring")
                onClicked: Mirror.setScreenOff(win.mirrorKey, !(win.info.screenOff === true))
            }
            IconButton {
                id: rotateBtn
                // The phone's screen only, and with Elevated (the phone turns itself).
                visible: win.canControl && !win.info.app
                iconPath: Icons.rotate
                iconColor: "white"
                label: win.frame.width > win.frame.height ? qsTr("Turn the phone to portrait") : qsTr("Turn the phone to landscape")
                onClicked: Mirror.rotate(win.mirrorKey, !(win.frame.width > win.frame.height))
            }
            IconButton {
                id: lockBtn
                // The phone's screen only: an app window runs whether it's locked or not.
                visible: win.canControl && !win.info.app
                iconPath: Icons.lock
                iconColor: "white"
                label: qsTr("Lock phone")
                onClicked: Mirror.press(win.mirrorKey, "lock")
            }
            IconButton {
                id: pinBtn
                visible: !win.fullscreen
                iconPath: Icons.pin
                iconColor: win.staysOnTop ? Theme.primary : "white"
                label: win.staysOnTop ? qsTr("Don't keep on top") : qsTr("Keep on top")
                onClicked: toggleStayOnTop()
            }
            IconButton {
                id: fullscreenBtn
                iconPath: Icons.resize
                iconColor: "white"
                label: win.fullscreen ? qsTr("Exit fullscreen (F11)") : qsTr("Enter fullscreen (F11)")
                onClicked: win.toggleFullscreen()
            }
            IconButton {
                id: soundBtn
                // Muted, no sound comes in: this brings it back.
                visible: win.info.sound === true || (Mirror.muted && !win.info.app)
                iconPath: Mirror.muted ? Icons.soundOff : Icons.speaker
                iconColor: "white"
                label: Mirror.muted ? qsTr("Play the phone's sound here") : qsTr("Play the sound on the phone")
                onClicked: Mirror.toggleSound()
            }
            IconButton {
                id: hideToolbarBtn
                visible: !win.fullscreen
                iconPath: Icons.eyeOff
                iconColor: "white"
                label: qsTr("Hide the toolbar (Ctrl+Shift+T)")
                onClicked: win.setToolbarHidden(true)
            }
        }
    }

    // The phone's three navigation keys, whole screen only. Beside the toolbar
    // when the window is wide enough, under it when it's phone-narrow.
    Rectangle {
        id: navPill
        readonly property bool besideToolbar: win.width >= toolbar.width + width + 30
        // Beside the toolbar on the window's inner side, or past it, away from the edge.
        x: besideToolbar
            ? (win.toolbarLeft ? toolbar.x + toolbar.width + 6 : toolbar.x - width - 6)
            : (win.toolbarLeft ? toolbar.x : toolbar.x + toolbar.width - width)
        y: besideToolbar
            ? toolbar.y
            : (win.toolbarBottom ? toolbar.y - height - 6 : toolbar.y + toolbar.height + 6)
        width: navRow.implicitWidth + 8
        height: 40
        radius: 20
        color: Qt.rgba(0, 0, 0, 0.68)
        visible: toolbar.visible && win.canControl && !win.info.app
        opacity: toolbar.opacity

        HoverHandler { id: navHover }

        Row {
            id: navRow
            anchors.centerIn: parent
            spacing: 2
            // Faded out, a click here belongs to the phone's screen.
            enabled: navPill.opacity > 0

            IconButton {
                id: backBtn
                iconPath: Icons.back
                iconColor: "white"
                label: !Preferences.rightClickLongPress ? qsTr("Back (right-click)")
                    : win.fullscreen ? qsTr("Back") : qsTr("Back (Esc)")
                onClicked: Mirror.press(win.mirrorKey, "back")
            }
            IconButton {
                id: homeBtn
                iconPath: Icons.home
                iconColor: "white"
                label: qsTr("Home (middle-click)")
                onClicked: Mirror.press(win.mirrorKey, "home")
            }
            IconButton {
                id: recentsBtn
                iconPath: Icons.apps
                iconColor: "white"
                label: qsTr("Recent apps")
                onClicked: Mirror.press(win.mirrorKey, "recents")
            }
        }
    }

    // The phone's sound is muted (in every window): a small badge in the
    // toolbar's corner says so, instead of the whole toolbar staying over
    // the picture. A click plays the sound again.
    Rectangle {
        x: win.toolbarLeft ? 12 : parent.width - width - 12
        y: win.toolbarBottom ? parent.height - height - 12 : 12
        width: 32
        height: 32
        radius: 16
        color: Qt.rgba(0, 0, 0, 0.68)
        visible: opacity > 0
        opacity: Mirror.muted && !win.info.app && toolbar.visible && toolbar.opacity === 0 ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        IconButton {
            anchors.centerIn: parent
            width: 28
            height: 28
            iconSize: 14
            iconPath: Icons.soundOff
            iconColor: "white"
            label: qsTr("Play the phone's sound here")
            onClicked: Mirror.toggleSound()
        }
    }

    // Brief confirmation pill for screenshots, recordings, file drops, and power toggles.
    Rectangle {
        id: noticePill
        readonly property string pillText: mirrorDropArea.containsDrag
            ? qsTr("Release to send files to %1").arg(win.deviceName.length > 0 ? win.deviceName : qsTr("phone"))
            : (win.localNotice || win.info.notice || "")
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: hintBanner.visible ? hintBanner.top : parent.bottom
        anchors.bottomMargin: hintBanner.visible ? 8 : 16
        width: Math.min(parent.width - 24, noticeTxt.implicitWidth + 24)
        height: noticeTxt.implicitHeight + 12
        radius: height / 2
        color: Qt.rgba(0, 0, 0, 0.78)
        visible: opacity > 0
        opacity: pillText.length > 0 ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        Txt {
            id: noticeTxt
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            role: "caption"
            color: "white"
            text: noticePill.pillText
        }
    }

    // How to control it, until the phone allows it.
    Rectangle {
        id: hintBanner
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 12
        anchors.bottomMargin: 12 + (win.toolbarBottom ? win.strip : 0)
        height: Math.max(hint.implicitHeight + 20, 48)
        radius: Theme.radiusMd
        visible: win.phase === "showing" && video.frameSize.width > 0 && !win.canControl && !win.info.app && !hintClose.closed
        color: Qt.rgba(0, 0, 0, 0.72)

        SequentialAnimation {
            id: hintPulse
            NumberAnimation {
                target: hintBanner
                property: "scale"
                from: 1.0
                to: Theme.reduceMotion ? 1.0 : 1.03
                duration: 110
                easing.type: Easing.OutQuad
            }
            NumberAnimation {
                target: hintBanner
                property: "scale"
                from: Theme.reduceMotion ? 1.0 : 1.03
                to: 1.0
                duration: 140
                easing.type: Easing.InOutQuad
            }
        }

        Txt {
            id: hint
            anchors.left: parent.left
            anchors.right: notifyPhoneBtn.left
            anchors.margins: 10
            anchors.verticalCenter: parent.verticalCenter
            wrapMode: Text.WordWrap
            role: "bodySmall"
            color: "white"
            text: qsTr("To control the phone, turn on Control from your PC in NectarLink's settings on the phone.")
        }
        Button {
            id: notifyPhoneBtn
            anchors.right: hintClose.left
            anchors.rightMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            variant: "tonal"
            size: "sm"
            text: qsTr("Notify phone")
            onClicked: Mirror.requestControl(win.mirrorKey)
        }
        IconButton {
            id: hintClose
            property bool closed: false
            anchors.right: parent.right
            anchors.rightMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            iconPath: Icons.close
            iconColor: "white"
            label: qsTr("Hide")
            onClicked: closed = true
        }
    }

    // Before the picture: waiting for the phone, or why it ended.
    Rectangle {
        anchors.fill: parent
        visible: win.phase !== "showing" || video.frameSize.width <= 0
        color: Theme.surface
        Column {
            anchors.centerIn: parent
            width: Math.min(parent.width - 48, 320)
            spacing: 14
            Spinner {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: win.phase !== "ended"
                width: 28; height: 28
            }
            RoundedImage {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: win.phase === "ended" && win.info.app === true && (win.info.icon || "").length > 0
                width: 40; height: 40
                radius: 10
                source: win.info.icon || ""
            }
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: win.phase === "ended" && !(win.info.app === true && (win.info.icon || "").length > 0)
                width: 32; height: 32
                path: Icons.mirror
                color: Theme.surfaceContentVariant
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "title"
                text: win.phase === "asking" ? (win.info.app ? qsTr("Opening %1").arg(win.info.title) : qsTr("Allow it on your phone"))
                    : win.phase === "ended" ? (win.info.app ? qsTr("%1 closed").arg(win.info.title) : qsTr("Mirroring stopped"))
                    : qsTr("Starting…")
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: win.phase === "asking" && !win.info.app
                      ? qsTr("Tap the notification on %1, then choose to share the entire screen.").arg(win.deviceName)
                      : win.phase === "ended" ? ((win.info.reason || "").length > 0 ? win.info.reason
                                                : win.info.app ? qsTr("The app closed on %1.").arg(win.deviceName)
                                                : qsTr("The phone stopped sharing its screen."))
                      : ""
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: win.phase === "ended"
                variant: "tonal"
                text: win.info.app ? qsTr("Open again") : qsTr("Try again")
                onClicked: Mirror.reopen(win.mirrorKey)
            }
        }
    }
}
