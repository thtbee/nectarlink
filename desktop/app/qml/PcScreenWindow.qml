// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Another PC's screen, to look at. The bar has a strip of its own above the
// picture, and what there is to say goes in it, so nothing of the other
// screen is covered; full screen is the picture alone. Closing the window
// ends the view.
Window {
    id: win
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    required property string mirrorKey
    // The bar has a fixed size: its text keeps the design size (#733).
    readonly property bool fixedText: true
    readonly property var info: {
        try {
            return JSON.parse(Mirror.windows).find(w => w.key === mirrorKey) || ({})
        } catch (e) {
            return ({})
        }
    }
    readonly property var pc: info.pc || ({})
    readonly property var screens: pc.screens || []
    readonly property string deviceName: info.name || ""
    readonly property string phase: info.phase || ""
    // Covered: what comes isn't surely the monitor that was chosen here.
    readonly property bool showing: phase === "showing" && video.frameSize.width > 0 && pc.covered !== true
    readonly property string away: showing || (pc.monitor === true && fullscreen) ? (pc.away || "") : ""
    readonly property alias menuOpen: menu.opened
    // One of the other PC's screens is a monitor here: it fills one of this PC's.
    readonly property bool asMonitor: pc.monitor === true
    // Nothing of a locked PC stays on it, as on any monitor.
    readonly property bool dark: asMonitor && away === "locked"

    // One line: why the picture stands still comes before a passing word.
    readonly property string notice: away === "locked" ? qsTr("%1 is locked. Unlock it there to go on.").arg(deviceName)
        : away === "secure" ? qsTr("Windows is asking for permission on %1. Answer it there to go on.").arg(deviceName)
        : showing ? (info.notice || localNotice) : ""
    // A word of this window's own, for a moment.
    property string localNotice: ""
    Timer {
        id: localNoticeTimer
        interval: 5000
        onTriggered: win.localNotice = ""
    }

    Component.onCompleted: placement.opensAt(width, height)
    visible: true
    title: [deviceName.length > 0 ? qsTranslate("MirrorWindow", "%1 · NectarLink").arg(deviceName) : "NectarLink",
            info.recording === true ? qsTranslate("MirrorWindow", "Recording") : ""].filter(t => t.length > 0).join(" · ")
    // Beside a picture in a window whose size isn't ours, the theme shows; a full screen is black.
    color: Qt.platform.os === "linux" && placement.given && !fullscreen && showing ? Theme.surface : "black"
    minimumWidth: 480
    minimumHeight: 300 + strip
    width: 1120
    height: 630 + strip
    // Named, as MirrorWindow does: keep on top alone would take the title bar (#1613).
    readonly property int framedFlags: Qt.Window | Qt.WindowTitleHint | Qt.WindowSystemMenuHint
        | Qt.WindowMinMaxButtonsHint | Qt.WindowCloseButtonHint
    flags: framedFlags
    readonly property bool staysOnTop: win.flags & Qt.WindowStaysOnTopHint
    function toggleStayOnTop() {
        win.flags = win.staysOnTop ? win.framedFlags : win.framedFlags | Qt.WindowStaysOnTopHint
    }

    onClosing: {
        if (sized && !fullscreenGeometry)
            rememberGeometry()
        Mirror.stop(mirrorKey)
    }

    // ---- Full screen ----
    readonly property bool fullscreen: visibility === Window.FullScreen
    // Its geometry settles a moment after leaving it.
    readonly property bool fullscreenGeometry: fullscreen || restoreTimer.running
    property int lastWindowedVisibility: Window.Windowed
    property rect boundsBefore: Qt.rect(0, 0, 0, 0)
    Timer { id: restoreTimer; interval: 300 }
    onVisibilityChanged: {
        if (visibility === Window.Windowed || visibility === Window.Maximized)
            lastWindowedVisibility = visibility
    }
    onFullscreenChanged: {
        menu.close()
        shapeTimer.stop()
        moveTimer.stop()
        if (!fullscreen) {
            restoreTimer.restart()
            localNotice = ""
        } else if (asMonitor)
            monitorTimer.restart()
        video.forceActiveFocus()
    }
    function toggleFullscreen() {
        const wayland = Qt.platform.pluginName.startsWith("wayland")
        if (fullscreen) {
            const bounds = boundsBefore
            restoreTimer.restart()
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
            boundsBefore = Qt.rect(x, y, width, height)
        if (wayland)
            video.setWindowFullscreen(true)
        else
            showFullScreen()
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
    Shortcut {
        sequence: "F11"
        enabled: win.fullscreen || win.showing
        autoRepeat: false
        onActivated: win.toggleFullscreen()
    }
    Shortcut {
        sequence: "Escape"
        enabled: win.fullscreen && !menu.opened
        autoRepeat: false
        onActivated: win.toggleFullscreen()
    }

    // ---- As a monitor ----
    // It fills the monitor it was on last time, once the first picture is there and
    // once it's turned on; left with Esc, it stays a window until the next time.
    property bool filled: false
    function fillMonitor() {
        if (!asMonitor || filled || !sized || !showing)
            return
        filled = true
        if (fullscreen) {
            monitorTimer.restart()
            return
        }
        const there = placement.screenFor(info.monitorScreen || "", Qt.application.screens)
        const from = Qt.rect(x, y, width, height)
        if (there && there.name !== Screen.name) {
            win.screen = there
            x = there.virtualX + Math.max(0, Math.round((there.width - width) / 2))
            y = there.virtualY + Math.max(0, Math.round((there.height - height) / 2))
        }
        toggleFullscreen()
        // The first thing to know about it, as nothing else is on the screen.
        localNotice = qsTr("Esc leaves full screen")
        localNoticeTimer.restart()
        // Out of full screen, the window is back where it was.
        if (boundsBefore.width > 0)
            boundsBefore = from
    }
    function toggleMonitor() {
        if (asMonitor) {
            Mirror.setMonitor(mirrorKey, "", 0, 0)
            if (fullscreen)
                toggleFullscreen()
        } else {
            sayMonitor()
        }
    }
    // The monitor it fills, in its own pixels. Qt's size is in whole logical ones,
    // so at 150% it can be a pixel off: monitors have even sides.
    function sayMonitor() {
        const even = (side) => 2 * Math.round(side * Screen.devicePixelRatio / 2)
        Mirror.setMonitor(mirrorKey, placement.screenKey(win.screen || Screen), even(Screen.width), even(Screen.height))
    }
    onAsMonitorChanged: {
        filled = false
        Qt.callLater(fillMonitor)
    }
    onSizedChanged: Qt.callLater(fillMonitor)
    onShowingChanged: Qt.callLater(fillMonitor)
    readonly property string screenShape: Screen.name + " " + Screen.width + "x" + Screen.height + "@" + Screen.devicePixelRatio
    onScreenShapeChanged: if (asMonitor && fullscreen) monitorTimer.restart()
    // A monitor doesn't go dark while it's looked at: only without a picture, with its
    // PC locked or waiting for a permission, or out of full screen this computer's own
    // time counts again.
    readonly property bool keepsScreenOn: asMonitor && fullscreen && showing && away.length === 0
    onKeepsScreenOnChanged: Mirror.keepScreenOn(mirrorKey, keepsScreenOn)
    // Once the window has settled on its monitor.
    Timer {
        id: monitorTimer
        interval: 400
        onTriggered: if (win.asMonitor && win.fullscreen) win.sayMonitor()
    }

    // ---- Size and place ----
    readonly property real strip: fullscreen ? 0 : 44
    readonly property size frame: video.frameSize
    // It has the size of a picture; before the first one it keeps its own.
    property bool sized: false
    property bool settingSize: false
    property real lastWidth: 0
    property real lastHeight: 0
    WindowPlacement {
        id: placement
        window: win
        view: video
        // Out of its tile, it takes the picture's shape again.
        onReleasedChanged: if (released && win.sized) shapeTimer.restart()
    }
    function placeOnScreen(px, py, w, h) {
        const spot = placement.spot(px, py, w, h, Qt.application.screens, Screen)
        x = spot.x
        y = spot.y
    }
    // The picture `wanted` wide (or as wide as this screen has room for), in its
    // own shape, so no bars show beside it.
    function fitPicture(wanted) {
        const roomW = (Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920) * 0.95
        const roomH = (Screen.desktopAvailableHeight > 0 ? Screen.desktopAvailableHeight : 1080) * 0.92 - strip
        const shape = frame.width / frame.height
        // The window's smallest size, in the picture's shape.
        const least = Math.max(minimumWidth, (minimumHeight - strip) * shape)
        const picture = Math.min(Math.max(wanted, least), roomW, roomH * shape)
        settingSize = true
        placement.resize(Math.max(minimumWidth, Math.round(picture)),
                         Math.max(minimumHeight, Math.round(picture / shape) + strip))
        lastWidth = width
        lastHeight = height
        Qt.callLater(() => { win.settingSize = false })
    }
    function rememberGeometry() {
        if (!placement.isGiven() && visibility !== Window.Minimized)
            Mirror.saveGeometry(mirrorKey, x, y, width, height)
    }
    onFrameChanged: {
        if (frame.width <= 0 || frame.height <= 0)
            return
        if (!sized && placement.keepsSize()) {
            // Tiled or maximized since it opened: it stays as it is.
            lastWidth = width
            lastHeight = height
            sized = true
        } else if (!sized) {
            const saved = info.savedWidth || 0
            const room = Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920
            // Never wider than the picture is, which would only blur it.
            fitPicture(saved >= 240 ? saved : Math.min(room * 0.75, frame.width / Math.max(1, Screen.devicePixelRatio)))
            if (saved >= 240 && info.savedX !== null && info.savedX !== undefined
                    && info.savedY !== null && info.savedY !== undefined)
                placeOnScreen(info.savedX, info.savedY, width, height)
            sized = true
        } else if (!placement.keepsSize() && !fullscreenGeometry) {
            // Another of its screens, in another shape: as large as the one before,
            // so a wide one after an upright one isn't tiny.
            const shape = frame.width / frame.height
            if (Math.abs(width / (height - strip) - shape) > 0.02)
                fitPicture(Math.sqrt(width * (height - strip) * shape))
        }
    }
    onWidthChanged: if (sized && !settingSize && !fullscreenGeometry) shapeTimer.restart()
    onHeightChanged: if (sized && !settingSize && !fullscreenGeometry) shapeTimer.restart()
    onXChanged: if (sized && !settingSize && !fullscreenGeometry) moveTimer.restart()
    onYChanged: if (sized && !settingSize && !fullscreenGeometry) moveTimer.restart()
    // A moment after a resize the side moved less follows the one moved more.
    Timer {
        id: shapeTimer
        interval: 250
        onTriggered: {
            if (win.fullscreenGeometry || win.frame.height <= 0)
                return
            if (placement.keepsSize()) {
                win.lastWidth = win.width
                win.lastHeight = win.height
                return
            }
            const byWidth = Math.abs(win.width - win.lastWidth) / Math.max(1, win.lastWidth)
                >= Math.abs(win.height - win.lastHeight) / Math.max(1, win.lastHeight)
            const shape = win.frame.width / win.frame.height
            const released = placement.released
            placement.released = false
            win.fitPicture(released ? Math.sqrt(win.width * (win.height - win.strip) * shape)
                                    : byWidth ? win.width : (win.height - win.strip) * shape)
            win.rememberGeometry()
        }
    }
    Timer {
        id: moveTimer
        interval: 300
        onTriggered: win.rememberGeometry()
    }

    // ---- Recording ----
    property int recordingSecs: 0
    readonly property string recordingTime: {
        const two = (n) => (n < 10 ? "0" : "") + n
        return two(Math.floor(recordingSecs / 60)) + ":" + two(recordingSecs % 60)
    }
    Timer {
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: win.info.recording === true && win.visible && win.visibility !== Window.Minimized
        onTriggered: win.recordingSecs = Math.max(0, Math.floor((Date.now() - (win.info.recordingStartedMs || Date.now())) / 1000))
    }

    VideoView {
        id: video
        objectName: "pcScreenVideo"
        anchors.fill: parent
        anchors.topMargin: win.strip
        stream: win.mirrorKey
        focus: true
        // Behind its lock screen, the last picture stays, but doesn't pass for now.
        opacity: win.away.length > 0 ? 0.35 : 1
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal } }

        TapHandler {
            acceptedButtons: Qt.LeftButton
            onTapped: video.forceActiveFocus()
        }
        // A monitor has one pointer, the other PC's: this computer's goes away once it rests.
        HoverHandler {
            id: ownPointer
            property bool rests: false
            cursorShape: rests && win.asMonitor && win.fullscreen ? Qt.BlankCursor : Qt.ArrowCursor
            onPointChanged: {
                rests = false
                restTimer.restart()
            }
        }
        Timer {
            id: restTimer
            interval: 2000
            onTriggered: ownPointer.rests = true
        }
    }

    PcScreenBar {
        id: stripBar
        objectName: "pcScreenStrip"
        anchors.left: parent.left
        anchors.right: parent.right
        visible: !win.fullscreen && win.showing
        height: win.strip
        win: win
        notice: win.notice
        onMenuRequested: (from, byKeyboard) => menu.open(from, byKeyboard)
    }

    // Full screen: the bar comes down once the pointer rests at the top edge.
    Item {
        anchors.left: parent.left
        anchors.right: parent.right
        height: 4
        z: 20
        visible: win.fullscreen && win.showing
        HoverHandler { id: edge }
    }
    readonly property bool barWanted: fullscreen && showing
        && (edge.hovered || floatingBar.hovered || floatingBar.holdsFocus || menu.opened)
    property bool barDown: false
    onBarWantedChanged: barTimer.restart()
    Timer {
        id: barTimer
        interval: win.barWanted ? 200 : 600
        onTriggered: win.barDown = win.barWanted
    }
    PcScreenBar {
        id: floatingBar
        objectName: "pcScreenFloatingBar"
        floating: true
        z: 21
        x: (parent.width - width) / 2
        y: barPlace.value
        // One picture on its way; the video under it stays as it is.
        layer.enabled: barPlace.running
        layer.smooth: true
        width: implicitWidth
        height: implicitHeight
        visible: win.fullscreen && win.showing && y > -height
        win: win
        onMenuRequested: (from, byKeyboard) => menu.open(from, byKeyboard)
    }
    MotionSpring {
        id: barPlace
        target: win.barDown ? 0 : -floatingBar.height
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
        enabled: !Theme.reduceMotion
    }
    // The same one notice, clear of the other PC's taskbar.
    Rectangle {
        id: fullscreenNoticePill
        objectName: "pcScreenFullscreenNotice"
        z: 16
        readonly property bool wanted: win.fullscreen && win.notice.length > 0
        // What it says as it goes.
        property string said: ""
        Connections {
            target: win
            function onNoticeChanged() { if (win.notice.length > 0) fullscreenNoticePill.said = win.notice }
        }
        visible: wanted || opacity > 0
        opacity: wanted ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 72 + (copyHint.wanted ? copyHint.height + 12 : 0)
        width: Math.min(parent.width - 48, fullscreenNotice.implicitWidth + 32)
        height: 34
        radius: Theme.pill(height)
        color: Qt.rgba(0, 0, 0, 0.78)
        Accessible.role: Accessible.AlertMessage
        Accessible.name: win.notice
        Txt {
            id: fullscreenNotice
            anchors.centerIn: parent
            width: Math.min(implicitWidth, parent.width - 32)
            role: "body"
            color: "white"
            text: win.notice || fullscreenNoticePill.said
        }
    }

    PcScreenStatus {
        objectName: "pcScreenStatus"
        anchors.fill: parent
        visible: !win.showing
        win: win
    }

    // Over the picture, or over what would stand there without one: a monitor is
    // black at once rather than fades.
    Rectangle {
        objectName: "pcScreenDark"
        anchors.fill: parent
        anchors.topMargin: win.strip
        z: 10
        color: "black"
        visible: win.dark
    }

    // This monitor only copies a screen. Said once for each PC, and gone when closed.
    PcScreenCopyHint {
        id: copyHint
        objectName: "pcScreenCopyHint"
        z: 15
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 72
        readonly property bool wanted: win.pc.copyHint === true && win.showing && !win.dark
        visible: wanted || opacity > 0
        enabled: wanted
        opacity: wanted ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion && !win.dark; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        win: win
    }

    PcScreenMenu {
        id: menu
        objectName: "pcScreenMenu"
        win: win
    }
}
