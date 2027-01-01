// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // The phone's whole desktop, with its apps as windows in it, rather than one app.
    readonly property bool phoneDesktop: info.desktop === true
    // What this window shows, for the taskbar: the app, or the phone's screen.
    readonly property string taskbarKey: !info.device ? ""
        : info.app ? (info.appKey || info.pkg || "") : "#screen"
    // How the taskbar opens it again once it's pinned (#465, #1829): the
    // command, the name and the icon, or nothing where there's no such thing.
    readonly property var taskbar: {
        const relaunch = taskbarKey.length > 0 && !phoneDesktop ? Mirror.relaunch(info.device, taskbarKey) : ""
        if (relaunch.length === 0)
            return ({})
        const r = JSON.parse(relaunch)
        r.name = r.name || (info.title || info.pkg).replace(/^@+/, "")
        return r
    }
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
    // The mouse is a mouse to the phone's apps, not a finger (#1856): set in
    // Settings, and only where the phone takes one. Key mapping has fingers of
    // its own, and Android takes one of the two at a time.
    // A desktop's windows and menus are made for a mouse, whatever the setting says.
    readonly property bool realMouse: (Preferences.mirrorMouse || phoneDesktop) && canControl && info.mouse === true
        && phase === "showing" && !mappingOn
    onRealMouseChanged: pointer.letGo()

    // The user's own keys for the phone's buttons (#1857): what `event` presses there, or "".
    function phoneButton(event) {
        const keys = Format.comboOf(event)
        if (keys.length === 0)
            return ""
        const own = { back: Preferences.mirrorBackHotkey, home: Preferences.mirrorHomeHotkey,
                      recents: Preferences.mirrorRecentsHotkey, notifications: Preferences.mirrorNotificationsHotkey }
        return Object.keys(own).find((name) => {
            const set = Format.parseKeys(own[name])
            return set !== null && !set.typing && set.text === keys
        }) || ""
    }
    function pressPhoneButton(name) {
        // An app's own window has neither.
        if (info.app === true && (name === "recents" || name === "notifications")) {
            localNotice = qsTr("Works in the phone's screen, not in an app's window.")
            localNoticeTimer.restart()
            return
        }
        Mirror.press(mirrorKey, name)
    }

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
    // Beside a picture in a window whose size isn't ours, the theme shows; a full screen is black.
    color: Qt.platform.os === "linux" && windowPlacement.given && !fullscreen && phase === "showing"
        ? Theme.surface : "black"
    // Smaller than this a phone takes a desktop for a phone's screen.
    minimumWidth: phoneDesktop ? 640 : 240
    minimumHeight: phoneDesktop ? 400 : 240
    // The title bar and its buttons are named, not left to the default:
    // Windows gives a window them only when its flags are Qt.Window and
    // nothing else, so keep on top alone took them away, and with them
    // the only place to drag the window from (#1613).
    readonly property int framedFlags: Qt.Window | Qt.WindowTitleHint | Qt.WindowSystemMenuHint
        | Qt.WindowMinMaxButtonsHint | Qt.WindowCloseButtonHint
    flags: framedFlags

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
            rememberGeometry()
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
    // Display scaling for the monitor holding this window.
    readonly property real dpr: Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1
    onDprChanged: {
        if (flexible && sized && readyForResize && phase === "showing" && !fullscreenGeometry)
            resizeTimer.restart()
    }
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

    function sendResize() {
        if (!flexible || !sized || fullscreenGeometry || phase !== "showing")
            return
        Mirror.resize(mirrorKey, Math.max(0, Math.round(picWidth)), Math.max(0, Math.round(picHeight)), dpr)
    }

    // The place and size the next window opens at. Not a maximized or tiled one:
    // that isn't a size anybody chose.
    function rememberGeometry() {
        if (!windowPlacement.isGiven() && visibility !== Window.Minimized)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
    }

    // The window has the size it's staying at: remember it, and tell the phone.
    function sizeSettled() {
        resizeTimer.stop()
        if (!info.app || !sized || fullscreenGeometry)
            return
        rememberGeometry()
        if (phase === "showing")
            sendResize()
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
            Mirror.resize(mirrorKey, Math.max(0, Math.round(picWidth)), Math.max(0, Math.round(picHeight)), dpr)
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
                win.rememberGeometry()
        }
    }

    // The phone's screen keeps the phone's shape (#358): a moment after a
    // resize, the side moved less follows the one moved more, so no black bars
    // show beside the picture. Maximized, tiled or full screen, it's left alone.
    property real lastWidth: 0
    property real lastHeight: 0
    Timer {
        id: screenResizeTimer
        interval: 250
        repeat: false
        onTriggered: {
            if (win.info.app || !win.sized || win.frame.width <= 0)
                return
            if (windowPlacement.keepsSize() || win.fullscreenGeometry) {
                win.lastWidth = win.width
                win.lastHeight = win.height
                return
            }
            const aspect = win.frame.width / win.frame.height
            const picW = win.picWidth
            const picH = win.picHeight
            const byWidth = Math.abs(win.width - win.lastWidth) / Math.max(1, win.lastWidth)
                          >= Math.abs(win.height - win.lastHeight) / Math.max(1, win.lastHeight)
            const released = windowPlacement.released
            windowPlacement.released = false
            win.fitScreen(released ? Math.max(picW, picH)
                                  : byWidth ? Math.max(picW, picW / aspect)
                                  : Math.max(picH, picH * aspect))
            win.rememberGeometry()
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
        windowPlacement.resize(Math.max(minimumWidth, Math.round(frame.width * scale) + sideStrip),
                               Math.max(minimumHeight, Math.round(frame.height * scale) + strip))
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
        window: win
        view: video
        // Out of its tile, the phone's screen takes its shape again.
        onReleasedChanged: if (released && win.sized && !win.info.app) screenResizeTimer.restart()
    }
    function placeOnScreen(px, py, w, h) {
        const spot = windowPlacement.spot(px, py, w, h, Qt.application.screens, Screen)
        x = spot.x
        y = spot.y
    }

    onActiveChanged: {
        Mirror.setInFront(win.mirrorKey, win.active)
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
        // Tiled or maximized since it opened: it stays as it is, and an app's
        // display takes that size.
        if (!sized && windowPlacement.keepsSize()) {
            lastWidth = width
            lastHeight = height
            sized = true
            Qt.callLater(() => {
                win.readyForResize = true
                win.sendResize()
            })
            return
        }
        if (!sized && info.app && (info.savedWidth || 0) >= 240 && (info.savedHeight || 0) >= 240) {
            readyForResize = false
            const w = Math.max(240, Math.min(Math.round(availW * 0.95), info.savedWidth))
            const h = Math.max(240, Math.min(Math.round(availH * 0.95), info.savedHeight))
            windowPlacement.resize(w, h)
            if (info.savedX !== null && info.savedX !== undefined && info.savedY !== null && info.savedY !== undefined) {
                placeOnScreen(info.savedX, info.savedY, w, h)
            }
            sized = true
            Qt.callLater(() => {
                win.readyForResize = true
                win.sendResize()
            })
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
        if (sized && (windowPlacement.keepsSize() || fullscreenGeometry))
            return
        // An app that only runs one way up turned the phone's display (#126):
        // the window takes the app's shape, and its usual resize tells the
        // phone the matching size.
        if (sized && info.app && (frame.width > frame.height) !== (picWidth > picHeight)) {
            if (!followTurn(Date.now()))
                return
            const turnedW = Math.max(240, Math.min(Math.round(availW * 0.95), picHeight + sideStrip))
            const turnedH = Math.max(240, Math.min(Math.round(availH * 0.95), picWidth + strip))
            windowPlacement.resize(turnedW, turnedH)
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
            windowPlacement.resize(Math.max(240, Math.round(h * shape) + sideStrip),
                                   Math.max(240, Math.round(h) + strip))
            rememberGeometry()
            Qt.callLater(() => { win.readyForResize = true })
            return
        }
        const maxH = availH * 0.85
        const maxW = availW * 0.85
        const scale = Math.min((maxH - strip) / frame.height, (maxW - sideStrip) / frame.width, 1)
        if (!sized) {
            readyForResize = false
            windowPlacement.resize(Math.round(frame.width * scale) + sideStrip, Math.round(frame.height * scale) + strip)
            sized = true
            if (info.app)
                rememberGeometry()
            Qt.callLater(() => {
                win.readyForResize = true
                win.sendResize()
            })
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
        ? (navKeys && !navPill.besideToolbar ? 96 : 52) : 0
    // The side bar's strip beside the picture instead, with the navigation
    // keys at its other end. The window is that much wider.
    readonly property real sideStrip: toolbarOutside && sideToolbar ? 52 : 0
    // The part of the window the phone's picture has.
    readonly property real picWidth: width - sideStrip
    readonly property real picHeight: height - strip
    property real lastStrip: 0
    property real lastSideStrip: 0
    Component.onCompleted: {
        windowPlacement.opensAt(width, height)
        lastStrip = strip
        lastSideStrip = sideStrip
        Keymap.open(mirrorKey, keymapApp)
    }
    onStripChanged: {
        const grew = strip - lastStrip
        lastStrip = strip
        if (sized && !windowPlacement.keepsSize() && !fullscreenGeometry)
            windowPlacement.resize(width, Math.max(minimumHeight, height + grew))
    }
    onSideStripChanged: {
        const grew = sideStrip - lastSideStrip
        lastSideStrip = sideStrip
        if (sized && !windowPlacement.keepsSize() && !fullscreenGeometry)
            windowPlacement.resize(Math.max(minimumWidth, width + grew), height)
    }

    readonly property bool staysOnTop: win.flags & Qt.WindowStaysOnTopHint

    function toggleStayOnTop() {
        win.flags = win.staysOnTop
            ? win.framedFlags
            : win.framedFlags | Qt.WindowStaysOnTopHint
    }

    onClosing: {
        if (info.app && sized && !fullscreenGeometry)
            rememberGeometry()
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
        windowIcon: win.taskbar.picture || win.info.icon || ""
        layer.enabled: Theme.shaders && win.dark && win.visible && win.visibility !== Window.Minimized && frameSize.width > 0
        layer.effect: ShaderEffect {
            fragmentShader: "qrc:/shaders/darken.frag.qsb"
        }
        // A taskbar button of its own; the phone's screen has one too, where a pin works.
        windowAppId: win.taskbarKey.length === 0 ? ""
            : win.info.app ? "Nectarlink.App." + win.info.device.slice(0, 8) + "." + win.taskbarKey
            : (win.taskbar.appId || "")
        windowRelaunch: win.taskbar.command ? JSON.stringify(win.taskbar) : ""
        focus: true
        // Keys let go while something else has the keyboard never come back here (#739).
        onActiveFocusChanged: {
            if (!activeFocus)
                pointer.letGo()
        }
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
                    // Dragging, it goes on outside until the button comes up.
                    if (pointer.mouseButtons === 0)
                        pointer.mouseLeaves()
                }
            }
            onPointChanged: {
                if (win.realMouse && hovered && pointer.enabled && pointer.mouseButtons === 0)
                    pointer.moveMouse(video.at(point.position.x, point.position.y))
            }
        }

        // The mouse: left is a finger, right is Back (or a long press, in
        // Settings), middle is Home. Shift+click is a long press too (#341).
        // As a real mouse (#1856), each button is itself; the side button is Back.
        MouseArea {
            id: pointer
            anchors.fill: parent
            // Not `enabled`: the wheel still zooms under the frost.
            enabled: win.phase === "showing" && !win.resizing && !win.editingKeys
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton | Qt.BackButton | Qt.ForwardButton
            cursorShape: win.canControl && !win.realMouse ? Qt.PointingHandCursor : Qt.ArrowCursor
            property bool down: false
            property double lastMove: 0
            // Buttons key mapping holds as fingers (#739), until they're let go.
            property int mappedButtons: 0
            // The finger's last place on the phone's screen.
            property var lastPoint: ({ x: 0, y: 0 })

            // The buttons the real mouse holds on the phone, and whether it's over the picture there.
            property int mouseButtons: 0
            property bool mouseThere: false
            function mouseButton(button) {
                return button === Qt.LeftButton ? 1 : button === Qt.RightButton ? 2 : button === Qt.MiddleButton ? 4 : 0
            }
            function sendMouse(p, dx, dy) {
                mouseTimer.stop()
                lastMove = Date.now()
                lastPoint = p
                mouseThere = true
                Mirror.mouse(win.mirrorKey, p.x, p.y, mouseButtons, dx, dy, false)
            }
            // About 60 moves a second, and always the last one: it stops there.
            function moveMouse(p) {
                if (!p.inside && mouseButtons === 0) {
                    mouseLeaves()
                } else if (Date.now() - lastMove >= 16) {
                    sendMouse(p, 0, 0)
                } else {
                    mouseTimer.to = p
                    if (!mouseTimer.running)
                        mouseTimer.start()
                }
            }
            function mouseLeaves() {
                mouseTimer.stop()
                mouseButtons = 0
                if (!mouseThere)
                    return
                mouseThere = false
                Mirror.mouse(win.mirrorKey, lastPoint.x, lastPoint.y, 0, 0, 0, true)
            }
            Timer {
                id: mouseTimer
                property var to
                interval: 16
                onTriggered: if (win.realMouse) pointer.sendMouse(to, 0, 0)
            }

            // The press ends without its release (the lock screen, an
            // administrator's prompt, another window): no finger stays down
            // on the phone.
            function letGo() {
                if (win.mappingOn)
                    Keymap.lift(win.mirrorKey)
                mappedButtons = 0
                mouseLeaves()
                if (down) {
                    down = false
                    Mirror.touch(win.mirrorKey, "up", lastPoint.x, lastPoint.y)
                }
            }
            onCanceled: letGo()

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
                // A finger on this PC's touchscreen stays a finger.
                if (win.realMouse && mouse.source === Qt.MouseEventNotSynthesized) {
                    if (mouse.button === Qt.BackButton)
                        Mirror.press(win.mirrorKey, "back")
                    if (!p.inside || mouseButton(mouse.button) === 0)
                        return
                    mouseButtons |= mouseButton(mouse.button)
                    sendMouse(p, 0, 0)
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
                lastPoint = p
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
                if (mouseButtons !== 0) {
                    moveMouse(video.at(mouse.x, mouse.y))
                    return
                }
                if (!down || !win.canControl) return
                // About 60 a second is plenty for a finger.
                const now = Date.now()
                if (now - lastMove < 16) return
                lastMove = now
                const p = video.at(mouse.x, mouse.y)
                lastPoint = p
                Mirror.touch(win.mirrorKey, "move", p.x, p.y)
            }
            onReleased: (mouse) => {
                if (mappedButtons & mouse.button) {
                    mappedButtons &= ~mouse.button
                    Keymap.keyUp(win.mirrorKey, Keymap.buttonName(mouse.button), false)
                    return
                }
                if (mouseButtons & mouseButton(mouse.button)) {
                    const at = video.at(mouse.x, mouse.y)
                    mouseButtons &= ~mouseButton(mouse.button)
                    sendMouse(at, 0, 0)
                    if (mouseButtons === 0 && !at.inside)
                        mouseLeaves()
                    return
                }
                if (!down) return
                down = false
                // Also when control was lost meanwhile: the finger is still down.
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
                if (p.inside && win.realMouse)
                    sendMouse(p, -wheel.angleDelta.x / 120, -wheel.angleDelta.y / 120)
                else if (p.inside)
                    Mirror.scroll(win.mirrorKey, p.x, p.y, -wheel.angleDelta.x / 120, -wheel.angleDelta.y / 120)
            }
        }

        // The keyboard: shortcuts for screenshots and recording work even
        // without remote control; text and navigation keys go to the phone.
        Keys.onPressed: (event) => {
            if (win.phase !== "showing")
                return
            // The user's own keys for the phone's buttons (#1857), before a game's:
            // they always have Ctrl, Alt or the like with them.
            const own = win.canControl && video.preedit.length === 0 ? win.phoneButton(event) : ""
            if (own.length > 0) {
                if (!event.isAutoRepeat)
                    win.pressPhoneButton(own)
                event.accepted = true
                return
            }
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
                if (keys[event.key] === "enter")
                    enterQuestion.entered(event.modifiers)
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
    FilePicker {
        id: keymapImport
        what: "import_keymap"
        title: qsTr("Import a key mapping")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Key mappings (*.json)")]
        onAccepted: Keymap.importFile(win.mirrorKey, selectedFile.toString())
    }
    FilePicker {
        id: keymapExport
        what: "export_keymap"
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
            layer.enabled: Theme.shaders && win.dark && frost.visible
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
        localNotice = hidden ? Format.withKeys(qsTr("Toolbar hidden. Ctrl+Shift+T shows it again.")) : ""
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
            ? parent.height - height - 12 - (hintBanner.wanted ? hintBanner.height + 12 : 0)
            : 12
        // The side bar's height at most: past it, its buttons scroll. In its
        // strip, the navigation keys keep their room at the other end.
        readonly property real sideRoom: win.sideStrip > 0
            ? parent.height - 12 - (win.navKeys ? navPill.height + 6 : 0)
            : parent.height - 24 - (win.toolbarBottom && hintBanner.wanted ? hintBanner.height + 12 : 0)
        x: restX
        y: restY
        width: win.sideToolbar ? toolbarScroll.width + 4 : toolbarScroll.x + toolbarScroll.width + 4
        height: win.sideToolbar ? toolbarScroll.sideTop + toolbarScroll.height + 2
            : Math.max(gripHandle.visible ? gripHandle.height : 0, toolbarScroll.height) + 6
        radius: 20
        color: Theme.overlayFill
        visible: win.phase === "showing" && video.frameSize.width > 0 && !win.editingKeys
            && (win.fullscreen ? win.fullscreenToolbarHovered || fullscreenToolbarTimer.running
                              : !Preferences.hideMirrorToolbar)
        onVisibleChanged: if (!visible) toolbarMenu.close(false)
        // One of its buttons, or of the navigation keys beside it.
        readonly property bool toolbarHasFocus: {
            for (let item = win.activeFocusItem; item; item = item.parent) {
                if (item === toolbar || item === navPill)
                    return true
            }
            return false
        }
        // Only while it's wanted: it sits over the app's own top bar (#340).
        // Recording and a dark phone screen show in the window's title instead.
        opacity: win.fullscreen || win.strip > 0 || win.sideStrip > 0 || topZoneHover.hovered || toolbarHover.hovered
            || navPill.navHover.hovered || toolbarWakeTimer.running || toolbarHasFocus || gripDrag.active || toolbarMenu.opened ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }

        HoverHandler { id: toolbarHover }

        // A finger doesn't hover: its first tap on the hidden bar shows it,
        // rather than press a button nobody can see.
        MouseArea {
            anchors.fill: parent
            z: 1
            enabled: toolbar.opacity === 0
            onPressed: toolbarWakeTimer.restart()
        }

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
            // From where it was let go of; as the window changes size, at once.
            barGlide.moves = pillGlide.moves = true
            toolbar.x = Qt.binding(() => toolbar.restX)
            toolbar.y = Qt.binding(() => toolbar.restY)
            barGlide.moves = pillGlide.moves = false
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
                    // The side bar has Save beside it, with the camera.
                    iconPath: win.sideToolbar ? Icons.copy : Icons.camera
                    iconColor: "white"
                    label: Format.withKeys(qsTr("Copy screenshot (Ctrl+Shift+C)"))
                    onClicked: Mirror.screenshotClipboard(win.mirrorKey)
                }
                // Behind More in the top and compact toolbars, as are the
                // others with `shown`; the side bar has room for them all.
                IconButton {
                    id: saveShotBtn
                    readonly property bool shown: true
                    visible: shown && win.sideToolbar
                    iconPath: Icons.camera
                    iconColor: "white"
                    label: Format.withKeys(qsTr("Save screenshot (Ctrl+S)"))
                    onClicked: Mirror.screenshotFile(win.mirrorKey)
                }
                // The phone's files to drag onto the PC (D845).
                IconButton {
                    id: dragOutBtn
                    readonly property bool shown: win.phase === "showing" && win.info.online === true
                    readonly property bool on: dragTray.opened
                    visible: shown && !win.compactToolbar
                    iconPath: Icons.download
                    lit: dragTray.opened
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: qsTr("Drag files to your PC")
                    onClicked: dragTray.toggle()
                }
                IconButton {
                    id: recordBtn
                    iconPath: win.info.recording === true ? Icons.stopSquare : Icons.record
                    lit: win.info.recording === true
                    iconColor: lit ? Theme.errorOnDark : Theme.overlayInk
                    label: win.info.recording === true ? Format.withKeys(qsTr("Stop recording (Ctrl+R)")) : Format.withKeys(qsTr("Record video (Ctrl+R)"))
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
                    lit: win.mappingOn || (toolbarMenu.opened && toolbarMenu.keysMenu)
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: qsTr("Key mapping")
                    Accessible.role: Accessible.ButtonMenu
                    onClicked: toolbarMenu.open(false, keysBtn, Theme.focusVisible(keysBtn), true)
                }
                IconButton {
                    id: darkBtn
                    // A shader swaps them.
                    readonly property bool shown: Theme.shaders
                    readonly property bool on: win.dark
                    visible: shown && win.sideToolbar
                    iconPath: Icons.moon
                    lit: win.dark
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: win.dark ? qsTr("Show the picture as it is") : qsTr("Dark picture: swap light and dark")
                    onClicked: Mirror.setDark(win.mirrorKey, !win.dark)
                }
                IconButton {
                    id: flexibleBtn
                    readonly property bool shown: win.info.app === true && !win.phoneDesktop
                    readonly property bool on: win.flexible
                    visible: shown && win.sideToolbar
                    iconPath: Icons.resize
                    lit: win.flexible
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: qsTr("Flex mode")
                    onClicked: Mirror.setFlexible(win.mirrorKey, !win.flexible)
                }
                IconButton {
                    id: stayAwakeBtn
                    readonly property bool shown: win.info.canStayAwake !== false
                    readonly property bool on: win.info.stayAwake === true
                    visible: shown && win.sideToolbar
                    iconPath: Icons.coffee
                    lit: win.info.stayAwake === true
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    label: win.info.stayAwake === true
                        ? qsTr("Phone stays awake while mirroring (turn off)")
                        : qsTr("Keep phone awake while mirroring")
                    onClicked: Mirror.setStayAwake(win.mirrorKey, !(win.info.stayAwake === true))
                }
                IconButton {
                    id: screenOffBtn
                    readonly property bool shown: win.info.canScreenOff === true
                    readonly property bool on: win.info.screenOff === true
                    visible: shown && win.sideToolbar
                    iconPath: Icons.screenOff
                    lit: win.info.screenOff === true
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
                    // Off for this mirroring only; Settings keeps it off every time (#1424).
                    label: win.info.screenOff === true
                        ? (win.info.screenOffKept === true
                            ? qsTr("Turn phone screen back on for now")
                            : qsTr("Turn phone screen back on"))
                        : qsTr("Turn phone screen off while this mirror is open")
                    onClicked: Mirror.setScreenOff(win.mirrorKey, !(win.info.screenOff === true))
                }
                IconButton {
                    id: rotateBtn
                    // The phone's screen only, and with Elevated (the phone turns itself).
                    readonly property bool shown: win.canControl && !win.info.app
                    visible: shown && win.sideToolbar
                    iconPath: Icons.rotate
                    iconColor: "white"
                    label: win.frame.width > win.frame.height ? qsTr("Turn the phone to portrait") : qsTr("Turn the phone to landscape")
                    onClicked: Mirror.rotate(win.mirrorKey, !(win.frame.width > win.frame.height))
                }
                IconButton {
                    id: lockBtn
                    // The phone's screen only: an app window runs whether it's locked or not.
                    readonly property bool shown: win.canControl && !win.info.app
                    visible: shown && win.sideToolbar
                    iconPath: Icons.lock
                    iconColor: "white"
                    label: qsTr("Lock phone")
                    onClicked: Mirror.press(win.mirrorKey, "lock")
                }
                IconButton {
                    id: pinBtn
                    readonly property bool shown: !win.fullscreen
                    readonly property bool on: win.staysOnTop
                    visible: shown && win.sideToolbar
                    iconPath: Icons.pin
                    lit: win.staysOnTop
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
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
                    readonly property bool shown: win.info.sound === true || (Mirror.muted && !win.info.app)
                    // In the top bar only while muted, so the way back is in sight.
                    visible: shown && (win.sideToolbar || win.compactToolbar || Mirror.muted)
                    iconPath: Mirror.muted ? Icons.soundOff : Icons.speaker
                    iconColor: "white"
                    label: Mirror.muted ? qsTr("Play the phone's sound here") : qsTr("Play the sound on the phone")
                    onClicked: Mirror.toggleSound()
                }
                IconButton {
                    id: hideToolbarBtn
                    readonly property bool shown: !win.fullscreen
                    visible: shown && win.sideToolbar
                    iconPath: Icons.eyeOff
                    iconColor: "white"
                    label: Format.withKeys(qsTr("Hide the toolbar (Ctrl+Shift+T)"))
                    onClicked: win.setToolbarHidden(true)
                }
                IconButton {
                    id: moreBtn
                    visible: !win.sideToolbar
                    iconPath: Icons.more
                    lit: toolbarMenu.opened && toolbarMenu.withActions
                    iconColor: lit ? Theme.primaryOnDark : Theme.overlayInk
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
    Glide { id: barGlide; item: toolbar; moves: false }
    Glide { id: pillGlide; item: navPill; moves: false }
    MirrorNavPill {
        id: navPill
        win: win
        toolbar: toolbar
    }

    // The toolbar's More (the buttons the row leaves out), and the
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
        soundBtn: soundBtn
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
    }

    // Once, ever: whether Enter should send.
    MirrorEnterQuestion {
        id: enterQuestion
        win: win
        video: video
        topRoom: !win.toolbarBottom && win.strip === 0 && !win.sideToolbar && toolbar.visible
            ? toolbar.height + 12 : 0
    }

    // Once, the first time key mapping turns on (#739): games may not allow it.
    MirrorKeymapWarning {
        id: keymapWarning
        win: win
        video: video
    }

    // Before the picture: waiting for the phone, or why it ended.
    MirrorStatusOverlay {
        win: win
        video: video
    }
}
