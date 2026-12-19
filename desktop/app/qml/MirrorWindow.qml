// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// A phone's screen, or one of its apps, in a window of its own, sized like
// the phone. One per mirroring (`mirrorKey`); closing it ends that one.
Window {
    id: win
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    required property string mirrorKey
    // The toolbar and its menus have fixed sizes: their text keeps the design
    // size whatever Text size says (#733).
    readonly property bool fixedText: true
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
    // The phone's system won't take this PC's taps and keys (HarmonyOS 5 and
    // later, #541): view-only, said plainly, and nothing asks the phone.
    readonly property bool inputBlocked: info.inputBlocked === true && !canControl

    // Key mapping for games (#739): keys and mouse buttons as fingers on the
    // phone, from a profile made on the picture. Only for phones that hold
    // several fingers at once (Elevated).
    readonly property bool keymapAvailable: canControl && info.keyMapping === true
    readonly property var keymap: {
        Keymap.revision
        try {
            return JSON.parse(Keymap.state(mirrorKey))
        } catch (e) {
            return ({})
        }
    }
    readonly property bool mappingOn: keymapAvailable && keymap.on === true
    readonly property bool hasKeymap: (keymap.file || "").length > 0
    // The app an app window shows, whose profile it picks.
    readonly property string keymapApp: info.app === true ? (info.pkg || "") : ""
    onKeymapAppChanged: Keymap.open(mirrorKey, keymapApp)
    property bool editingKeys: false
    // Faint key labels on the picture while mapping is on.
    property bool showKeys: true
    property bool keymapWarningOpen: false
    readonly property bool landscape: frame.width > frame.height

    function keymapNotice(text) {
        localNotice = text
        localNoticeTimer.restart()
    }
    // The switch key, or Use key mapping in the Keys menu.
    function toggleMapping() {
        if (mappingOn) {
            Keymap.setOn(mirrorKey, false, 1)
            keymapNotice(qsTr("Key mapping off"))
            return
        }
        if (!keymapAvailable)
            return
        if (!hasKeymap) {
            keymapNotice(qsTr("Make a profile first: New profile, in the key mapping menu."))
            return
        }
        if ((keymap.orientation === "landscape") !== landscape) {
            keymapNotice(keymap.orientation === "landscape" ? qsTr("This mapping is for landscape")
                                                            : qsTr("This mapping is for portrait"))
            return
        }
        if (keymap.warned !== true) {
            keymapWarningOpen = true
            return
        }
        turnMappingOn()
    }
    function turnMappingOn() {
        if (Keymap.setOn(mirrorKey, true, frame.width / Math.max(1, frame.height)))
            keymapNotice(qsTr("Key mapping on: %1").arg(keymap.name || ""))
    }
    function newKeymap() {
        const name = info.app === true ? (info.title || "") : qsTr("Game")
        if (Keymap.create(mirrorKey, name.length > 0 ? name : qsTr("Game"), landscape).length > 0)
            startEditingKeys()
    }
    function startEditingKeys() {
        if (!hasKeymap)
            return
        if (mappingOn)
            Keymap.setOn(mirrorKey, false, 1)
        // Shown first: a hidden editor can't take the keyboard.
        editingKeys = true
        keymapEditor.begin(keymap)
    }
    function stopEditingKeys() {
        editingKeys = false
        if (phase === "showing")
            video.forceActiveFocus()
    }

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
        // Out of sight, no key of the game stays held (#739).
        if (win.visibility === Window.Minimized || win.visibility === Window.Hidden)
            Keymap.lift(win.mirrorKey)
    }

    function bringToFront() {
        if (visibility === Window.Minimized) {
            if (lastWindowedVisibility === Window.Maximized)
                showMaximized()
            else
                showNormal()
        }
        raise()
        requestActivate()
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
        enabled: win.fullscreen && !toolbarMenu.opened && !dragTray.opened && !win.editingKeys && !win.keymapWarningOpen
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
    // When the app last turned the window to its shape (#126), and how many
    // times in a row it did so within `quickTurnMs` of the last.
    property real lastTurn: 0
    property int quickTurns: 0
    readonly property int quickTurnMs: 2000
    // Whether the window follows the app's turn at `now` (ms). An app (or
    // an older phone app) that keeps turning back isn't settling (#1040):
    // after a turn and a turn back in quick succession, the window keeps its
    // shape and the picture shows with bars, so no resize goes to the phone
    // to start another round.
    function followTurn(now) {
        quickTurns = now - lastTurn < quickTurnMs ? quickTurns + 1 : 0
        lastTurn = now
        return quickTurns < 2
    }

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
        return frame.width > 0 && picHeight > 0 && picWidth > 0
            && Math.abs((frame.width / frame.height) / (picWidth / picHeight) - 1) < 0.03
    }

    // The window has the size it's staying at: remember it, and tell the phone.
    function sizeSettled() {
        resizeTimer.stop()
        if (!info.app || !sized || fullscreenGeometry)
            return
        Mirror.saveGeometry(mirrorKey, x, y, width, height)
        if (phase === "showing")
            Mirror.resize(mirrorKey, picWidth, picHeight)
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
            Mirror.resize(mirrorKey, picWidth, picHeight)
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
            const picW = win.picWidth
            const picH = win.picHeight
            const byWidth = Math.abs(win.width - win.lastWidth) / Math.max(1, win.lastWidth)
                          >= Math.abs(win.height - win.lastHeight) / Math.max(1, win.lastHeight)
            win.fitScreen(byWidth ? Math.max(picW, picW / aspect)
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
                               (availW * 0.95 - sideStrip) / frame.width, (availH * 0.95 - strip) / frame.height)
        readyForResize = false
        width = Math.max(minimumWidth, Math.round(frame.width * scale) + sideStrip)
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
        else
            dragTray.close()
        // The picture went: key mapping stops, its fingers lifted (#739).
        if (phase !== "showing") {
            editingKeys = false
            if (keymap.on === true)
                Keymap.setOn(mirrorKey, false, 1)
        }
    }
    WindowPlacement {
        id: windowPlacement
    }
    function placeOnScreen(px, py, w, h) {
        const spot = windowPlacement.spot(px, py, w, h, Qt.application.screens, Screen)
        x = spot.x
        y = spot.y
    }

    onActiveChanged: {
        if (win.active)
            Mirror.syncClipboardOnFocus(win.mirrorKey)
        else
            // Keys let go in another window never come back here (#739).
            Keymap.lift(win.mirrorKey)
    }

    onFrameChanged: {
        if (frame.width <= 0) {
            zoomApplied = false
            return
        }
        // The phone turned: a mapping for the other way stops; the same way,
        // it follows the picture's new shape.
        if (mappingOn) {
            if ((keymap.orientation === "landscape") !== (frame.width > frame.height)) {
                Keymap.setOn(mirrorKey, false, 1)
                keymapNotice(keymap.orientation === "landscape" ? qsTr("This mapping is for landscape")
                                                                : qsTr("This mapping is for portrait"))
            } else {
                Keymap.setOn(mirrorKey, true, frame.width / Math.max(1, frame.height))
            }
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
        if (sized && info.app && (frame.width > frame.height) !== (picWidth > picHeight)) {
            if (!followTurn(Date.now()))
                return
            const turnedW = Math.max(240, Math.min(Math.round(availW * 0.95), picHeight + sideStrip))
            const turnedH = Math.max(240, Math.min(Math.round(availH * 0.95), picWidth + strip))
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
            } else if (Math.abs(picWidth / picHeight - frame.width / frame.height) > 0.05) {
                fitScreen(Math.max(picWidth, picHeight))
            }
            return
        }
        // At the phone's resolution, an app window takes the picture's shape
        // at its height, so it has no bars.
        if (sized && info.app && !flexible && Math.abs(picWidth / picHeight - frame.width / frame.height) > 0.02) {
            const shape = frame.width / frame.height
            const h = Math.min(picHeight, (availW * 0.95 - sideStrip) / shape)
            readyForResize = false
            width = Math.max(240, Math.round(h * shape) + sideStrip)
            height = Math.max(240, Math.round(h) + strip)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
            Qt.callLater(() => { win.readyForResize = true })
            return
        }
        const maxH = availH * 0.85
        const maxW = availW * 0.85
        const scale = Math.min((maxH - strip) / frame.height, (maxW - sideStrip) / frame.width, 1)
        if (!sized) {
            readyForResize = false
            width = Math.round(frame.width * scale) + sideStrip
            height = Math.round(frame.height * scale) + strip
            sized = true
            if (info.app)
                Mirror.saveGeometry(mirrorKey, x, y, width, height)
            Qt.callLater(() => { win.readyForResize = true })
        }
    }
    width: 420
    height: 860

    // How the toolbar lays out its buttons (#729): every one in a row, down
    // a side bar, or a compact row with the rest behind More.
    readonly property string toolbarLayout: Preferences.mirrorToolbarLayout === "side"
        || Preferences.mirrorToolbarLayout === "compact" ? Preferences.mirrorToolbarLayout : "top"
    readonly property bool sideToolbar: toolbarLayout === "side"
    readonly property bool compactToolbar: toolbarLayout === "compact"
    // The phone's navigation keys show: the whole screen, under control.
    readonly property bool navKeys: canControl && !info.app
    readonly property bool toolbarOutside: !fullscreen && Preferences.mirrorToolbarOutside
        && !Preferences.hideMirrorToolbar
    // The toolbar's own strip above or below the picture, when it has one
    // (#549): room for it, and for the navigation keys under it when the
    // window is too narrow for them beside it. The window is that much taller.
    readonly property real strip: toolbarOutside && !sideToolbar
        ? (!info.app && !navPill.besideToolbar ? 96 : 52) : 0
    // The side bar's strip beside the picture instead, with the navigation
    // keys at its other end. The window is that much wider.
    readonly property real sideStrip: toolbarOutside && sideToolbar ? 52 : 0
    // The part of the window the phone's picture has.
    readonly property real picWidth: width - sideStrip
    readonly property real picHeight: height - strip
    property real lastStrip: 0
    property real lastSideStrip: 0
    Component.onCompleted: {
        lastStrip = strip
        lastSideStrip = sideStrip
        Keymap.open(mirrorKey, keymapApp)
    }
    onStripChanged: {
        const grew = strip - lastStrip
        lastStrip = strip
        if (sized && visibility !== Window.Maximized && !fullscreenGeometry)
            height = Math.max(minimumHeight, height + grew)
    }
    onSideStripChanged: {
        const grew = sideStrip - lastSideStrip
        lastSideStrip = sideStrip
        if (sized && visibility !== Window.Maximized && !fullscreenGeometry)
            width = Math.max(minimumWidth, width + grew)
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
        Keymap.close(mirrorKey)
        Mirror.stop(mirrorKey)
    }

    VideoView {
        id: video
        // The toolbar preference names a physical edge, even in Arabic.
        LayoutMirroring.enabled: false
        anchors.fill: parent
        anchors.topMargin: win.toolbarBottom ? 0 : win.strip
        anchors.bottomMargin: win.toolbarBottom ? win.strip : 0
        anchors.leftMargin: win.toolbarLeft ? win.sideStrip : 0
        anchors.rightMargin: win.toolbarLeft ? 0 : win.sideStrip
        stream: win.mirrorKey
        keepShape: win.info.app === true && !win.flexible
        fillsNearShape: win.info.app === true
        windowIcon: win.info.icon || ""
        layer.enabled: win.dark && win.visible && win.visibility !== Window.Minimized && frameSize.width > 0
        layer.effect: ShaderEffect {
            fragmentShader: "qrc:/shaders/darken.frag.qsb"
        }
        windowAppId: win.info.app && (win.info.appKey || win.info.pkg || "").length > 0
            ? "Nectarlink.App." + (win.info.device || "").slice(0, 8) + "." + (win.info.appKey || win.info.pkg)
            : ""
        // Pinned to the taskbar, it opens this app again (#465).
        windowRelaunch: {
            const k = win.info.appKey || win.info.pkg || ""
            if (!win.info.app || k.length === 0) return ""
            const relaunch = Mirror.relaunch(win.info.device || "", k)
            if (relaunch.length === 0) return ""
            const r = JSON.parse(relaunch)
            r.name = (win.info.title || win.info.pkg).replace(/^@+/, "")
            return JSON.stringify(r)
        }
        focus: true
        // Keys let go while something else has the keyboard never come back here (#739).
        onActiveFocusChanged: if (!activeFocus && win.mappingOn) Keymap.lift(win.mirrorKey)
        // Not while key mapping is on: keys reach it as keys, not through an input method.
        acceptsText: win.phase === "showing" && win.canControl && !win.mappingOn
        // The emoji panel (Win+.) and input methods give finished text here
        // instead of as key presses.
        onTextCommitted: (text) => Mirror.text(win.mirrorKey, text)

        // Where on the phone's screen a point in the window is (0 to 1).
        function at(x, y) {
            const r = pictureRect()
            return { x: (x - r.x) / Math.max(1, r.width), y: (y - r.y) / Math.max(1, r.height),
                     inside: x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height }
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
            enabled: win.phase === "showing" && !win.resizing && !win.editingKeys
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton | Qt.BackButton | Qt.ForwardButton
            cursorShape: win.canControl ? Qt.PointingHandCursor : Qt.ArrowCursor
            property bool down: false
            property double lastMove: 0
            // Buttons key mapping holds as fingers (#739), until they're let go.
            property int mappedButtons: 0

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
                    hintBanner.hintClose.closed = false
                    hintBanner.hintPulse.restart()
                    if (!win.inputBlocked)
                        Mirror.requestControl(win.mirrorKey)
                    return
                }
                if (win.mappingOn && Keymap.keyDown(win.mirrorKey, Keymap.buttonName(mouse.button), false)) {
                    mappedButtons |= mouse.button
                    return
                }
                // The side buttons do nothing on the phone without key mapping.
                if (mouse.button === Qt.BackButton || mouse.button === Qt.ForwardButton)
                    return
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
                if (mappedButtons & mouse.button) {
                    mappedButtons &= ~mouse.button
                    Keymap.keyUp(win.mirrorKey, Keymap.buttonName(mouse.button), false)
                    return
                }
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
                    hintBanner.hintClose.closed = false
                    if (!win.inputBlocked)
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
            // Key mapping first (#739): its switch key, then the keys it holds as fingers.
            if (win.keymapAvailable) {
                const physical = Keymap.keyName(video.nativeKey())
                const plain = !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
                if (physical.length > 0 && physical === win.keymap.switchKey && plain && win.hasKeymap) {
                    if (!event.isAutoRepeat) {
                        Keymap.learnKeyCap(physical, event.text)
                        win.toggleMapping()
                    }
                    event.accepted = true
                    return
                }
                if (win.mappingOn && physical.length > 0 && Keymap.keyDown(win.mirrorKey, physical, event.isAutoRepeat)) {
                    event.accepted = true
                    return
                }
            }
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
            // An input method is composing (#1249): its keys spell and pick the
            // word on the PC, and only the finished word goes to the phone.
            if (video.preedit.length > 0) {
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
        Keys.onReleased: (event) => {
            if (!win.mappingOn)
                return
            const physical = Keymap.keyName(video.nativeKey())
            if (physical.length > 0 && Keymap.keyUp(win.mirrorKey, physical, event.isAutoRepeat))
                event.accepted = true
        }
    }

    // What an input method is composing (#1249), such as pinyin before a
    // character is picked: just above the middle of the picture, where the
    // input method opens its list of candidates.
    Item {
        anchors.fill: video
        visible: video.preedit.length > 0
        readonly property rect picture: {
            video.width
            video.height
            video.frameSize
            return video.pictureRect()
        }
        Rectangle {
            objectName: "mirrorPreedit"
            width: Math.min(preeditText.implicitWidth + 24, Math.max(48, parent.picture.width - 24))
            height: preeditText.implicitHeight + 12
            x: parent.picture.x + (parent.picture.width - width) / 2
            y: parent.picture.y + parent.picture.height / 2 - height - 6
            radius: Theme.radiusMd
            color: Qt.rgba(0, 0, 0, 0.72)
            Txt {
                id: preeditText
                anchors.centerIn: parent
                width: Math.min(implicitWidth, parent.width - 24)
                role: "body"
                color: "white"
                textFormat: Text.PlainText
                // The start scrolls away first, as in a text box.
                elide: Text.ElideLeft
                font.underline: true
                text: video.preedit
            }
        }
    }

    // The keys on the picture while key mapping is on (#739).
    KeymapOverlay {
        anchors.fill: video
        visible: win.mappingOn && win.showKeys && !win.editingKeys
        picture: {
            video.width
            video.height
            video.frameSize
            return video.pictureRect()
        }
        items: win.keymap.items || []
    }
    // A joystick slides in steps; nothing runs while none does.
    Timer {
        interval: 10
        repeat: true
        running: Keymap.moving && win.mappingOn
        onTriggered: Keymap.tick(win.mirrorKey)
    }
    KeymapEditor {
        id: keymapEditor
        anchors.fill: video
        visible: win.editingKeys
        enabled: visible
        picture: {
            video.width
            video.height
            video.frameSize
            return video.pictureRect()
        }
        nativeKey: () => video.nativeKey()
        onSaved: (json) => {
            if (Keymap.save(win.mirrorKey, json))
                win.stopEditingKeys()
        }
        onCancelled: win.stopEditingKeys()
    }
    FileDialog {
        id: keymapImport
        title: qsTr("Import a key mapping")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Key mappings (*.json)")]
        onAccepted: Keymap.importFile(win.mirrorKey, selectedFile.toString())
    }
    FileDialog {
        id: keymapExport
        title: qsTr("Export the key mapping")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "json"
        nameFilters: [qsTr("Key mappings (*.json)")]
        onAccepted: Keymap.exportFile(win.mirrorKey, selectedFile.toString())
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
        triggeredOnStart: true
        running: win.info.recording === true
            && win.visible
            && win.visibility !== Window.Hidden
            && win.visibility !== Window.Minimized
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
            // Hidden, it takes no frames (VideoView skips them); shown, it
            // takes the newest one and keeps it.
            frozen: frost.visible
            watchChanges: win.zooming
            layer.enabled: win.dark && frost.visible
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
            source: frost.visible ? (win.info.icon || "") : ""
            sourceSize: Qt.size(160, 160)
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
        && (topZoneHover.hovered || toolbarHover.hovered || navPill.navHover.hovered || toolbarMenu.opened)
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
    // Hovering this strip along the toolbar's edge shows it: the top or
    // bottom, or the side bar's side. Full screen, the top edge.
    Item {
        readonly property bool alongSide: win.sideToolbar && !win.fullscreen
        x: alongSide && !win.toolbarLeft ? parent.width - width : 0
        y: alongSide ? 0 : win.toolbarBottom ? parent.height - height : 0
        width: alongSide ? 64 : parent.width
        height: alongSide ? parent.height
            : win.fullscreen ? 8 : navPill.visible && !navPill.besideToolbar ? 104 : 56
        HoverHandler { id: topZoneHover }
    }
    // The strip the toolbar has to itself (#549): above or below the
    // picture, or beside it for the side bar.
    Rectangle {
        visible: win.strip > 0 || win.sideStrip > 0
        x: win.sideStrip > 0 && !win.toolbarLeft ? parent.width - width : 0
        y: win.strip > 0 && win.toolbarBottom ? parent.height - height : 0
        width: win.sideStrip > 0 ? win.sideStrip : parent.width
        height: win.sideStrip > 0 ? parent.height : win.strip
        color: "#121212"
    }
    Rectangle {
        id: toolbar
        // Its gap to the window's edge: centred in its strip, or off the edge over the picture.
        readonly property real inset: win.sideStrip > 0 ? (win.sideStrip - width) / 2 : 12
        readonly property real restX: win.toolbarLeft ? inset : parent.width - width - inset
        readonly property real restY: win.strip > 0 || win.sideStrip > 0
            ? (win.toolbarBottom ? parent.height - height - 6 : 6)
            : win.toolbarBottom
            ? parent.height - height - 12 - (hintBanner.visible ? hintBanner.height + 12 : 0)
            : 12
        // The side bar's height at most: past it, its buttons scroll. In its
        // strip, the navigation keys keep their room at the other end.
        readonly property real sideRoom: win.sideStrip > 0
            ? parent.height - 12 - (win.navKeys ? navPill.height + 6 : 0)
            : parent.height - 24 - (win.toolbarBottom && hintBanner.visible ? hintBanner.height + 12 : 0)
        x: restX
        y: restY
        width: win.sideToolbar ? toolbarScroll.width + 4 : toolbarScroll.x + toolbarScroll.width + 4
        height: win.sideToolbar ? toolbarScroll.sideTop + toolbarScroll.height + 2
            : Math.max(gripHandle.visible ? gripHandle.height : 0, toolbarScroll.height) + 6
        radius: 20
        color: Qt.rgba(0, 0, 0, 0.68)
        visible: win.phase === "showing" && video.frameSize.width > 0 && !win.editingKeys
            && (win.fullscreen ? win.fullscreenToolbarHovered || fullscreenToolbarTimer.running
                              : !Preferences.hideMirrorToolbar)
        onVisibleChanged: if (!visible) toolbarMenu.close(false)
        readonly property bool toolbarHasFocus: flexibleBtn.activeFocus || lockBtn.activeFocus || copyShotBtn.activeFocus || saveShotBtn.activeFocus
            || recordBtn.activeFocus || stayAwakeBtn.activeFocus || screenOffBtn.activeFocus || rotateBtn.activeFocus || soundBtn.activeFocus
            || navPill.backBtn.activeFocus || navPill.homeBtn.activeFocus || navPill.recentsBtn.activeFocus || hideToolbarBtn.activeFocus
            || fullscreenBtn.activeFocus || darkBtn.activeFocus || pinBtn.activeFocus || moreBtn.activeFocus || keysBtn.activeFocus
        // Only while it's wanted: it sits over the app's own top bar (#340).
        // Recording and a dark phone screen show in the window's title instead.
        opacity: win.fullscreen || win.strip > 0 || win.sideStrip > 0 || topZoneHover.hovered || toolbarHover.hovered
            || navPill.navHover.hovered || toolbarWakeTimer.running || toolbarHasFocus || gripDrag.active || toolbarMenu.opened ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }

        HoverHandler { id: toolbarHover }

        // A right-click on the toolbar, or the menu key on one of its
        // buttons, picks how it lays out (not Back for the phone).
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            enabled: toolbar.opacity > 0
            onPressed: toolbarMenu.open(false, toolbar, false)
        }
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
                toolbarMenu.open(false, win.activeFocusItem, true)
                event.accepted = true
            }
        }

        // Let go of a drag: the nearest corner keeps it, in every window.
        function settle() {
            const parentItem = toolbar.parent
            Preferences.mirrorToolbarLeft = toolbar.x + toolbar.width / 2 < parentItem.width / 2
            Preferences.mirrorToolbarBottom = toolbar.y + toolbar.height / 2 > parentItem.height / 2
            toolbar.x = Qt.binding(() => toolbar.restX)
            toolbar.y = Qt.binding(() => toolbar.restY)
            toolbarWakeTimer.restart()
        }

        // Before the buttons in a row, above them in the side bar, where it
        // never scrolls away.
        Item {
            id: gripHandle
            visible: !win.fullscreen
            x: win.sideToolbar ? (toolbar.width - width) / 2 : 4
            y: win.sideToolbar ? 4 : (toolbar.height - height) / 2
            width: win.sideToolbar ? 34 : 20
            height: win.sideToolbar ? 20 : 34
            Accessible.role: Accessible.Grip
            Accessible.name: qsTr("Drag to move the toolbar to another corner")
            Icon {
                anchors.centerIn: parent
                size: 16
                rotation: win.sideToolbar ? 90 : 0
                name: Icons.grip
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

        // The buttons. In the side bar they scroll when the window is too
        // short for them all.
        Flickable {
            id: toolbarScroll
            readonly property real pad: win.sideToolbar ? 3 : 0
            // Its top in the side bar: under the grip (at 4, 20 high). Fixed,
            // so the bar's height never waits on its own y while the layout
            // changes.
            readonly property real sideTop: gripHandle.visible ? 24 : 2
            x: win.sideToolbar ? 2 : gripHandle.visible ? gripHandle.x + gripHandle.width + 2 : 4
            y: win.sideToolbar ? sideTop : (toolbar.height - height) / 2
            width: toolbarRow.width + 2 * pad
            height: win.sideToolbar ? Math.max(0, Math.min(contentHeight, toolbar.sideRoom - sideTop - 2)) : contentHeight
            contentWidth: width
            contentHeight: toolbarRow.height + 2 * pad
            interactive: win.sideToolbar && contentHeight > height + 0.5
            clip: interactive
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.VerticalFlick

            // Tabbing to a button scrolled out of sight brings it into view.
            function reveal(item) {
                if (!interactive || !item)
                    return
                let p = item
                while (p && p !== toolbarRow)
                    p = p.parent
                if (!p)
                    return
                const top = item.mapToItem(contentItem, 0, 0).y
                if (top - pad < contentY)
                    contentY = Math.max(0, top - pad)
                else if (top + item.height + pad > contentY + height)
                    contentY = Math.min(contentHeight - height, top + item.height + pad - height)
            }
            Connections {
                target: win
                function onActiveFocusItemChanged() { toolbarScroll.reveal(win.activeFocusItem) }
            }
            onHeightChanged: if (contentY > Math.max(0, contentHeight - height)) contentY = Math.max(0, contentHeight - height)

            // One row while the window is wide enough; narrower, the buttons wrap
            // onto more rows instead of running off its edge (#729). In the side
            // bar, one button wide: a column.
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
                x: toolbarScroll.pad
                y: toolbarScroll.pad
                width: win.sideToolbar ? 34
                    : Math.max(34, Math.min(oneRow, win.width - 32 - (gripHandle.visible ? gripHandle.width + 2 : 0)))
                spacing: 2

                IconButton {
                    id: copyShotBtn
                    iconPath: Icons.copy
                    iconColor: "white"
                    label: qsTr("Copy screenshot (Ctrl+Shift+C)")
                    onClicked: Mirror.screenshotClipboard(win.mirrorKey)
                }
                // Behind More in the compact toolbar, as are the others with `shown`.
                IconButton {
                    id: saveShotBtn
                    readonly property bool shown: true
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.camera
                    iconColor: "white"
                    label: qsTr("Save screenshot (Ctrl+S)")
                    onClicked: Mirror.screenshotFile(win.mirrorKey)
                }
                // The phone's files to drag onto the PC (D845).
                IconButton {
                    id: dragOutBtn
                    readonly property bool shown: win.phase === "showing" && win.info.online === true
                    readonly property bool on: dragTray.opened
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.download
                    iconColor: dragTray.opened ? Theme.primary : "white"
                    label: qsTr("Drag files to your PC")
                    onClicked: dragTray.toggle()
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
                    // One button wide in the side bar, smaller if it must be.
                    width: win.sideToolbar ? 34 : implicitWidth
                    height: 34
                    verticalAlignment: Text.AlignVCenter
                    horizontalAlignment: win.sideToolbar ? Text.AlignHCenter : Text.AlignLeft
                    fontSizeMode: win.sideToolbar ? Text.HorizontalFit : Text.FixedSize
                    minimumPixelSize: 8
                    leftPadding: win.sideToolbar ? 0 : 2
                    rightPadding: win.sideToolbar ? 0 : 6
                    role: "code"
                    size: win.sideToolbar ? 11 : 12
                    color: "white"
                    text: win.formatDuration(win.recordingElapsedSecs)
                }
                // Key mapping for games (#739): on in every layout, as it's played with.
                IconButton {
                    id: keysBtn
                    visible: win.keymapAvailable
                    iconPath: Icons.gamepad
                    iconColor: win.mappingOn || (toolbarMenu.opened && toolbarMenu.keysMenu) ? Theme.primary : "white"
                    label: qsTr("Key mapping")
                    Accessible.role: Accessible.ButtonMenu
                    onClicked: toolbarMenu.open(false, keysBtn, Theme.focusVisible(keysBtn), true)
                }
                IconButton {
                    id: darkBtn
                    readonly property bool shown: true
                    readonly property bool on: win.dark
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.moon
                    iconColor: win.dark ? Theme.primary : "white"
                    label: win.dark ? qsTr("Show the picture as it is") : qsTr("Dark picture: swap light and dark")
                    onClicked: Mirror.setDark(win.mirrorKey, !win.dark)
                }
                IconButton {
                    id: flexibleBtn
                    readonly property bool shown: win.info.app === true
                    readonly property bool on: win.flexible
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.resize
                    iconColor: win.flexible ? Theme.primary : "white"
                    label: qsTr("Flex mode")
                    onClicked: Mirror.setFlexible(win.mirrorKey, !win.flexible)
                }
                IconButton {
                    id: stayAwakeBtn
                    readonly property bool shown: win.info.canStayAwake !== false
                    readonly property bool on: win.info.stayAwake === true
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.coffee
                    iconColor: win.info.stayAwake === true ? Theme.primary : "white"
                    label: win.info.stayAwake === true
                        ? qsTr("Phone stays awake while mirroring (turn off)")
                        : qsTr("Keep phone awake while mirroring")
                    onClicked: Mirror.setStayAwake(win.mirrorKey, !(win.info.stayAwake === true))
                }
                IconButton {
                    id: screenOffBtn
                    readonly property bool shown: win.info.canScreenOff === true
                    readonly property bool on: win.info.screenOff === true
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.screenOff
                    iconColor: win.info.screenOff === true ? Theme.primary : "white"
                    // Off for this mirroring only; Settings keeps it off every time (#1424).
                    label: win.info.screenOff === true
                        ? (win.info.screenOffKept === true
                            ? qsTr("Turn phone screen back on for now. Keep phone screen off is on for this phone in Settings.")
                            : qsTr("Turn phone screen back on"))
                        : qsTr("Turn phone screen off while this mirror is open")
                    onClicked: Mirror.setScreenOff(win.mirrorKey, !(win.info.screenOff === true))
                }
                IconButton {
                    id: rotateBtn
                    // The phone's screen only, and with Elevated (the phone turns itself).
                    readonly property bool shown: win.canControl && !win.info.app
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.rotate
                    iconColor: "white"
                    label: win.frame.width > win.frame.height ? qsTr("Turn the phone to portrait") : qsTr("Turn the phone to landscape")
                    onClicked: Mirror.rotate(win.mirrorKey, !(win.frame.width > win.frame.height))
                }
                IconButton {
                    id: lockBtn
                    // The phone's screen only: an app window runs whether it's locked or not.
                    readonly property bool shown: win.canControl && !win.info.app
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.lock
                    iconColor: "white"
                    label: qsTr("Lock phone")
                    onClicked: Mirror.press(win.mirrorKey, "lock")
                }
                IconButton {
                    id: pinBtn
                    readonly property bool shown: !win.fullscreen
                    readonly property bool on: win.staysOnTop
                    visible: shown && !win.compactToolbar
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
                    readonly property bool shown: !win.fullscreen
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.eyeOff
                    iconColor: "white"
                    label: qsTr("Hide the toolbar (Ctrl+Shift+T)")
                    onClicked: win.setToolbarHidden(true)
                }
                IconButton {
                    id: moreBtn
                    visible: win.compactToolbar
                    iconPath: Icons.more
                    iconColor: toolbarMenu.opened && toolbarMenu.withActions ? Theme.primary : "white"
                    label: qsTr("More")
                    Accessible.role: Accessible.ButtonMenu
                    onClicked: toolbarMenu.open(true, moreBtn, Theme.focusVisible(moreBtn))
                }
            }
        }
    }

    // The phone's three navigation keys, whole screen only, in every layout.
    // Beside the toolbar when the window is wide enough, under it when it's
    // phone-narrow; beside the side bar's top or bottom, or down its strip.
    MirrorNavPill {
        id: navPill
        win: win
        toolbar: toolbar
        property alias backBtn: backBtn
        property alias homeBtn: homeBtn
        property alias recentsBtn: recentsBtn
        property alias navHover: navHover
        readonly property bool vertical: win.sideStrip > 0
        readonly property bool besideToolbar: win.sideToolbar || win.width >= toolbar.width + width + 30
        // Beside the toolbar on the window's inner side, or past it, away from the edge.
        x: vertical ? toolbar.x + (toolbar.width - width) / 2
            : besideToolbar
            ? (win.toolbarLeft ? toolbar.x + toolbar.width + 6 : toolbar.x - width - 6)
            : (win.toolbarLeft ? toolbar.x : toolbar.x + toolbar.width - width)
        y: vertical ? (win.toolbarBottom ? 6 : parent.height - height - 6)
            : win.sideToolbar ? (win.toolbarBottom ? toolbar.y + toolbar.height - height : toolbar.y)
            : besideToolbar ? toolbar.y
            : (win.toolbarBottom ? toolbar.y - height - 6 : toolbar.y + toolbar.height + 6)
        width: navRow.implicitWidth + 8
        height: navRow.implicitHeight + 6
        radius: 20
        color: Qt.rgba(0, 0, 0, 0.68)
        visible: toolbar.visible && win.navKeys
        opacity: toolbar.opacity

        HoverHandler { id: navHover }

        Grid {
            id: navRow
            anchors.centerIn: parent
            columns: navPill.vertical ? 1 : 3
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
                // HDC has no key for it (#541).
                visible: win.info.hdc !== true
                iconPath: Icons.apps
                iconColor: "white"
                label: qsTr("Recent apps")
                onClicked: Mirror.press(win.mirrorKey, "recents")
            }
        }
    }

    // A row of the toolbar's menu: an action, a choice of layout, or a switch.
    component ToolbarMenuRow: Item {
        id: row
        property string iconPath
        property string text
        property bool checkable: false
        property bool exclusive: false
        property bool checked: false
        readonly property bool isMenuRow: true
        signal triggered

        width: parent ? parent.width : 0
        height: 36
        activeFocusOnTab: true
        Accessible.role: exclusive ? Accessible.RadioButton : checkable ? Accessible.CheckBox : Accessible.MenuItem
        Accessible.name: text
        Accessible.checkable: checkable || exclusive
        Accessible.checked: checked
        Accessible.onPressAction: row.triggered()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                row.triggered()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusSm
            color: Qt.rgba(1, 1, 1, rowTap.pressed ? 0.14 : rowHover.hovered ? 0.08 : 0)
            border.width: Theme.focusVisible(row) ? 2 : 0
            border.color: Theme.primary
        }
        Icon {
            id: rowIcon
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            size: 18
            visible: row.iconPath.length > 0
            name: row.iconPath
            color: row.checked ? Theme.primary : Qt.rgba(1, 1, 1, 0.87)
        }
        Txt {
            anchors.left: parent.left
            anchors.leftMargin: row.iconPath.length > 0 ? 36 : 10
            anchors.right: rowCheck.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            elide: Text.ElideRight
            role: "body"
            color: "white"
            text: row.text
        }
        Icon {
            id: rowCheck
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            size: 18
            name: Icons.check
            color: Theme.primary
            opacity: row.checked ? 1 : 0
        }
        HoverHandler { id: rowHover; cursorShape: Qt.PointingHandCursor }
        TapHandler { id: rowTap; onTapped: row.triggered() }
    }

    // The compact toolbar's More (the buttons it leaves out), and the
    // toolbar's own menu from a right-click: how it lays out. A click
    // anywhere else, or Esc, closes it.
    MirrorToolbarMenu {
        id: toolbarMenu
        win: win
        video: video
        toolbarWakeTimer: toolbarWakeTimer
        keymapImport: keymapImport
        keymapExport: keymapExport
        saveShotBtn: saveShotBtn
        dragOutBtn: dragOutBtn
        darkBtn: darkBtn
        flexibleBtn: flexibleBtn
        stayAwakeBtn: stayAwakeBtn
        screenOffBtn: screenOffBtn
        rotateBtn: rotateBtn
        lockBtn: lockBtn
        pinBtn: pinBtn
        hideToolbarBtn: hideToolbarBtn
        property bool opened: false
        // More: the left-out buttons above the layouts.
        property bool withActions: false
        // Keys: key mapping's choices instead (#739).
        property bool keysMenu: false
        // What opened it, to put the keyboard back on when it closes.
        property Item opener: null
        // The opener's place in the window: the card sits beside it.
        property rect at: Qt.rect(0, 0, 0, 0)

        anchors.fill: parent
        visible: opened || menuFade.running
        z: 50

        // `keyboard`: opened from the keyboard, so the focused row shows it.
        // `keys`: key mapping's menu.
        function open(actions, from, keyboard, keys) {
            withActions = actions
            keysMenu = keys === true
            opener = from
            at = from ? from.mapToItem(toolbarMenu, 0, 0, from.width, from.height) : Qt.rect(0, 0, 0, 0)
            opened = true
            const reason = keyboard ? Qt.TabFocusReason : Qt.PopupFocusReason
            const first = menuCard.rows()[0]
            if (first)
                first.forceActiveFocus(reason)
            else
                menuCard.forceActiveFocus(reason)
        }
        function close(refocus) {
            if (!opened)
                return
            opened = false
            toolbarWakeTimer.restart()
            if (refocus === false)
                return
            if (opener && opener.visible && opener.activeFocusOnTab)
                opener.forceActiveFocus()
            else if (win.phase === "showing")
                video.forceActiveFocus()
        }
        // A row picked: the menu goes first, so what the row does (hiding
        // the toolbar, say) finds it closed.
        function pick(action) {
            close(true)
            action()
        }

        MouseArea {
            anchors.fill: parent
            enabled: toolbarMenu.opened
            acceptedButtons: Qt.AllButtons
            onPressed: toolbarMenu.close(true)
            onWheel: (wheel) => wheel.accepted = true
        }

        FocusScope {
            id: menuCard
            readonly property real room: toolbarMenu.height - 16
            readonly property rect at: toolbarMenu.at
            // Beside the opener, on the window's inner side, as far as the window allows.
            readonly property real wantX: win.sideToolbar
                ? (win.toolbarLeft ? at.x + at.width + 6 : at.x - width - 6)
                : (win.toolbarLeft ? at.x : at.x + at.width - width)
            readonly property real wantY: win.sideToolbar ? at.y
                : (win.toolbarBottom ? at.y - height - 6 : at.y + at.height + 6)
            x: Math.max(8, Math.min(toolbarMenu.width - width - 8, wantX))
            y: Math.max(8, Math.min(toolbarMenu.height - height - 8, wantY))
            width: Math.min(300, toolbarMenu.width - 16)
            height: Math.min(menuColumn.height + 12, room)
            opacity: toolbarMenu.opened ? 1 : 0
            scale: toolbarMenu.opened || Theme.reduceMotion ? 1 : 0.96
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { id: menuFade; duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
            Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
            Accessible.role: Accessible.PopupMenu
            Accessible.name: toolbarMenu.keysMenu ? qsTr("Key mapping")
                : toolbarMenu.withActions ? qsTr("More") : qsTr("Toolbar layout")

            // The rows the arrow keys move between, in order.
            function rows() {
                const out = []
                for (let i = 0; i < menuColumn.children.length; ++i) {
                    const c = menuColumn.children[i]
                    if (c.isMenuRow === true && c.visible)
                        out.push(c)
                }
                return out
            }
            function step(by) {
                const all = rows()
                if (all.length === 0)
                    return
                const at = all.indexOf(win.activeFocusItem)
                const next = all[at < 0 ? (by > 0 ? 0 : all.length - 1) : (at + by + all.length) % all.length]
                next.forceActiveFocus(Qt.TabFocusReason)
                const top = next.mapToItem(menuScroll.contentItem, 0, 0).y
                if (top < menuScroll.contentY)
                    menuScroll.contentY = top
                else if (top + next.height > menuScroll.contentY + menuScroll.height)
                    menuScroll.contentY = top + next.height - menuScroll.height
            }
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Escape) {
                    toolbarMenu.close(true)
                } else if (event.key === Qt.Key_Down) {
                    step(1)
                } else if (event.key === Qt.Key_Up) {
                    step(-1)
                } else if (event.key === Qt.Key_Home) {
                    step(0 - rows().length)
                } else {
                    return
                }
                event.accepted = true
            }
            onActiveFocusChanged: {
                // Tabbed out of it, or the window left: it closes.
                if (!activeFocus && toolbarMenu.opened)
                    Qt.callLater(() => { if (!menuCard.activeFocus) toolbarMenu.close(false) })
            }

            Rectangle {
                anchors.fill: parent
                radius: Theme.radiusLg
                color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
                border.width: 1
                border.color: Qt.rgba(1, 1, 1, 0.12)
            }
            // Clicks on the card are its own.
            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.AllButtons
            }

            Flickable {
                id: menuScroll
                anchors.fill: parent
                anchors.margins: 6
                contentHeight: menuColumn.height
                interactive: contentHeight > height
                clip: interactive
                boundsBehavior: Flickable.StopAtBounds

                Column {
                    id: menuColumn
                    width: menuScroll.width

                    Repeater {
                        model: toolbarMenu.withActions
                            ? [saveShotBtn, dragOutBtn, darkBtn, flexibleBtn, stayAwakeBtn, screenOffBtn, rotateBtn, lockBtn, pinBtn, hideToolbarBtn]
                            : []
                        delegate: ToolbarMenuRow {
                            required property var modelData
                            visible: modelData.shown
                            iconPath: modelData.iconPath
                            text: modelData.label
                            checkable: modelData.on !== undefined
                            checked: modelData.on === true
                            onTriggered: toolbarMenu.pick(() => modelData.clicked())
                        }
                    }
                    Rectangle {
                        visible: toolbarMenu.withActions
                        anchors.left: parent.left
                        anchors.leftMargin: 4
                        width: parent.width - 8
                        height: visible ? 1 : 0
                        color: Qt.rgba(1, 1, 1, 0.12)
                    }
                    // Key mapping (#739): on or off, which profile, and what to do with it.
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu
                        iconPath: Icons.gamepad
                        text: qsTr("Use key mapping (%1)").arg(win.keymap.switchLabel || "`")
                        checkable: true
                        checked: win.mappingOn
                        onTriggered: toolbarMenu.pick(() => win.toggleMapping())
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu
                        text: qsTr("Show keys on the picture")
                        checkable: true
                        checked: win.showKeys
                        onTriggered: toolbarMenu.pick(() => { win.showKeys = !win.showKeys })
                    }
                    Txt {
                        visible: toolbarMenu.keysMenu && (win.keymap.profiles || []).length > 0
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        width: parent.width - 20
                        // Padding, not a height made from implicitHeight: that
                        // height fed back into it (a binding loop).
                        topPadding: 10
                        role: "caption"
                        color: Qt.rgba(1, 1, 1, 0.6)
                        elide: Text.ElideRight
                        text: qsTr("Profiles")
                        Accessible.role: Accessible.Heading
                        Accessible.name: text
                    }
                    Repeater {
                        model: toolbarMenu.keysMenu ? (win.keymap.profiles || []) : []
                        delegate: ToolbarMenuRow {
                            required property var modelData
                            text: modelData.name
                            exclusive: true
                            checked: win.keymap.file === modelData.file
                            onTriggered: toolbarMenu.pick(() => Keymap.select(win.mirrorKey, modelData.file))
                        }
                    }
                    Rectangle {
                        visible: toolbarMenu.keysMenu
                        anchors.left: parent.left
                        anchors.leftMargin: 4
                        width: parent.width - 8
                        height: visible ? 1 : 0
                        color: Qt.rgba(1, 1, 1, 0.12)
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu
                        iconPath: Icons.plus
                        text: qsTr("New profile")
                        onTriggered: toolbarMenu.pick(() => win.newKeymap())
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu && win.hasKeymap
                        iconPath: Icons.edit
                        text: qsTr("Edit")
                        onTriggered: toolbarMenu.pick(() => win.startEditingKeys())
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu
                        text: qsTr("Import…")
                        onTriggered: toolbarMenu.pick(() => keymapImport.open())
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu && win.hasKeymap
                        iconPath: Icons.download
                        text: qsTr("Export…")
                        onTriggered: toolbarMenu.pick(() => keymapExport.open())
                    }
                    ToolbarMenuRow {
                        visible: toolbarMenu.keysMenu && win.hasKeymap
                        iconPath: Icons.trash
                        text: qsTr("Delete %1").arg(win.keymap.name || "")
                        onTriggered: toolbarMenu.pick(() => {
                            const name = win.keymap.name || ""
                            if (Keymap.remove(win.mirrorKey))
                                win.keymapNotice(qsTr("Deleted %1.").arg(name))
                        })
                    }
                    Item {
                        visible: !toolbarMenu.keysMenu
                        width: parent.width
                        height: visible ? (toolbarMenu.withActions ? 14 : 4) : 0
                    }
                    Txt {
                        visible: !toolbarMenu.keysMenu
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        width: parent.width - 20
                        bottomPadding: 6
                        role: "caption"
                        color: Qt.rgba(1, 1, 1, 0.6)
                        elide: Text.ElideRight
                        text: qsTr("Toolbar layout")
                        Accessible.role: Accessible.Heading
                        Accessible.name: text
                    }
                    Repeater {
                        model: toolbarMenu.keysMenu ? [] : [
                            { value: "top", label: qsTr("Top bar") },
                            { value: "side", label: qsTr("Side bar") },
                            { value: "compact", label: qsTr("Compact") }
                        ]
                        delegate: ToolbarMenuRow {
                            required property var modelData
                            text: modelData.label
                            exclusive: true
                            checked: win.toolbarLayout === modelData.value
                            onTriggered: toolbarMenu.pick(() => { Preferences.mirrorToolbarLayout = modelData.value })
                        }
                    }
                    ToolbarMenuRow {
                        visible: !win.fullscreen && !toolbarMenu.keysMenu
                        text: qsTr("Toolbar beside the picture")
                        checkable: true
                        checked: Preferences.mirrorToolbarOutside
                        onTriggered: toolbarMenu.pick(() => { Preferences.mirrorToolbarOutside = !Preferences.mirrorToolbarOutside })
                    }
                }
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
            iconSize: Theme.iconXs
            iconPath: Icons.soundOff
            iconColor: "white"
            label: qsTr("Play the phone's sound here")
            onClicked: Mirror.toggleSound()
        }
    }

    DropArea {
        id: mirrorDropArea
        anchors.fill: parent
        // Not while a file from this window's tray is being dragged out: it
        // would go straight back to the phone.
        enabled: win.phase === "showing" && win.info.online === true && !dragTray.dragging

        function localUrls(drag) {
            return drag.hasUrls && (drag.supportedActions & Qt.CopyAction)
                ? drag.urls.map(url => url.toString()).filter(url => /^file:\/\//i.test(url))
                : []
        }

        onEntered: (drag) => {
            if (localUrls(drag).length > 0)
                drag.accept(Qt.CopyAction)
            else
                drag.accepted = false
        }
        onPositionChanged: (drag) => drag.accept(Qt.CopyAction)
        onDropped: (drop) => {
            const urls = localUrls(drop)
            if (enabled && urls.length > 0 && Mirror.dropFiles(win.mirrorKey, urls))
                drop.accept(Qt.CopyAction)
            else
                drop.accepted = false
        }
    }

    Rectangle {
        anchors.fill: video
        visible: mirrorDropArea.enabled && mirrorDropArea.containsDrag
        color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.10)
        border.width: 2
        border.color: Theme.primary
    }

    // Brief confirmation pill for screenshots, recordings, file drops, and power toggles.
    MirrorNoticePill {
        id: noticePill
        win: win
        video: video
        hintBanner: hintBanner
        mirrorDropArea: mirrorDropArea
        objectName: "mirrorNoticePill"
        readonly property string pillText: mirrorDropArea.enabled && mirrorDropArea.containsDrag
            ? qsTr("Release to send files to %1").arg(win.deviceName.length > 0 ? win.deviceName : qsTr("phone"))
            : (win.localNotice || win.info.notice || "")
        readonly property real maxWidth: Math.max(48, win.picWidth - 24)
        TextMetrics {
            id: noticeMetrics
            font: noticeTxt.font
            text: noticePill.pillText
        }
        anchors.horizontalCenter: video.horizontalCenter
        anchors.bottom: hintBanner.visible ? hintBanner.top : parent.bottom
        anchors.bottomMargin: hintBanner.visible ? 8 : 16
        width: Math.min(maxWidth, Math.ceil(Math.max(noticeMetrics.width, noticeMetrics.advanceWidth)) + 28)
        height: noticeTxt.implicitHeight + 12
        radius: noticeTxt.lineCount > 1 ? Theme.radiusMd : height / 2
        color: Qt.rgba(0, 0, 0, 0.78)
        visible: opacity > 0
        opacity: pillText.length > 0 ? 1 : 0
        Accessible.role: Accessible.AlertMessage
        Accessible.name: pillText
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        Txt {
            id: noticeTxt
            objectName: "mirrorNoticeText"
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            role: "caption"
            color: "white"
            text: noticePill.pillText
        }
    }

    // The phone's files to drag onto the PC, and the chip for one it just
    // shared (D845). Over the picture, under the toolbar's menu.
    MirrorDragTray {
        id: dragTray
        anchors.fill: parent
        z: 40
        mirrorKey: win.mirrorKey
        deviceId: win.info.device || ""
        deviceName: win.deviceName
        // Above a toolbar laid over the picture's bottom edge.
        readonly property real toolbarRoom: win.toolbarBottom && win.strip === 0 && !win.sideToolbar
            ? toolbar.height + 12 : 0
        area: Qt.rect(video.x, video.y, video.width, video.height - toolbarRoom)
        // Closed: typing goes to the phone again.
        onOpenedChanged: if (!opened && win.phase === "showing") video.forceActiveFocus()
    }

    // How to control it, until the phone allows it.
    MirrorHintBanner {
        id: hintBanner
        win: win
        video: video
        property alias hintClose: hintClose
        property alias hintPulse: hintPulse
        LayoutMirroring.enabled: false
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 12
        anchors.leftMargin: 12 + (win.toolbarLeft ? win.sideStrip : 0)
        anchors.rightMargin: 12 + (win.toolbarLeft ? 0 : win.sideStrip)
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
            objectName: "mirrorHintText"
            anchors.left: parent.left
            anchors.right: notifyPhoneBtn.visible ? notifyPhoneBtn.left : hintClose.left
            anchors.margins: 10
            anchors.verticalCenter: parent.verticalCenter
            wrapMode: Text.WordWrap
            role: "bodySmall"
            color: "white"
            text: win.inputBlocked
                ? (win.deviceName.length > 0
                    ? qsTr("%1 runs on HarmonyOS, which doesn't let NectarLink control its screen. You can still view it.").arg(win.deviceName)
                    : qsTr("This phone runs on HarmonyOS, which doesn't let NectarLink control its screen. You can still view it."))
                  // Huawei's HDC tool can do it instead (#541).
                  + " " + qsTr("To control it through Huawei's HDC tool, see Settings › Control.")
                : qsTr("To control the phone, turn on Control from your PC in NectarLink's settings on the phone.")
        }
        Button {
            id: notifyPhoneBtn
            objectName: "mirrorNotifyPhone"
            anchors.right: hintClose.left
            anchors.rightMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            // Nothing to ask a phone that can't turn control on (#541).
            visible: !win.inputBlocked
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

    // Once, the first time key mapping turns on (#739): games may not allow it.
    MirrorKeymapWarning {
        id: keymapWarning
        win: win
        video: video
        anchors.fill: parent
        visible: win.keymapWarningOpen
        z: 60
        color: Qt.rgba(0, 0, 0, 0.5)
        onVisibleChanged: if (visible) warningOk.forceActiveFocus()
        // Clicks around the card are its own.
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onWheel: (wheel) => wheel.accepted = true
        }
        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 32, 360)
            height: warningColumn.implicitHeight + 32
            radius: Theme.radiusLg
            color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.12)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: warningText.text
            Column {
                id: warningColumn
                anchors.fill: parent
                anchors.margins: 16
                spacing: 16
                Txt {
                    id: warningText
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "body"
                    color: "white"
                    text: qsTr("Some online games don't allow key mapping and may treat it as cheating. Check the game's rules before using it there.")
                }
                Button {
                    id: warningOk
                    anchors.right: parent.right
                    size: "sm"
                    text: qsTr("OK")
                    onClicked: {
                        win.keymapWarningOpen = false
                        Keymap.setWarned()
                        win.turnMappingOn()
                        video.forceActiveFocus()
                    }
                    Keys.onEscapePressed: {
                        win.keymapWarningOpen = false
                        video.forceActiveFocus()
                    }
                }
            }
        }
    }

    // Before the picture: waiting for the phone, or why it ended.
    MirrorStatusOverlay {
        win: win
        video: video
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
                source: win.phase === "ended" ? (win.info.icon || "") : ""
                sourceSize: Qt.size(80, 80)
            }
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: win.phase === "ended" && !(win.info.app === true && (win.info.icon || "").length > 0)
                size: Theme.icon2xl
                name: Icons.mirror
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
