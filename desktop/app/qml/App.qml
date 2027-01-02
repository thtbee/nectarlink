// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQml
import QtQml.Models
import app.nectarlink

// Application root. The main window exists only while it's open: closing it
// destroys it (freeing its GPU resources) and NectarLink keeps running in
// the tray. A tray click, a second launch or a ringing request reopens it.
QtObject {
    id: app

    // The title bars Windows draws (a phone's screen, the camera) take the
    // page's colour. A high contrast theme keeps the system's.
    readonly property QtObject titleBars: QtObject {
        function hex(c) { return Theme.contrast ? "" : String(Qt.rgba(c.r, c.g, c.b, 1)) }
        readonly property string surface: hex(Theme.surface)
        readonly property string text: hex(Theme.surfaceContent)
        function apply() { Appearance.tintTitleBars(surface, text) }
        onSurfaceChanged: Qt.callLater(apply)
        onTextChanged: Qt.callLater(apply)
        Component.onCompleted: apply()
    }

    readonly property var mainWindow: mainLoader.item
    readonly property Loader mainLoader: Loader {
        active: false
        source: "qrc:/qt/qml/app/nectarlink/qml/MainWindow.qml"
        onLoaded: {
            item.closeRequested.connect(app.onMainClosed)
            item.restoreAndBringToFront()
        }
    }
    // Opened again after its core stopped, NectarLink opens the way it was.
    readonly property bool mainOnScreen: Boolean(mainLoader.item) && mainLoader.item.visible
        && mainLoader.item.visibility !== Window.Minimized
    onMainOnScreenChanged: AppController.noteMainWindow(mainOnScreen)
    readonly property LaserDot laserDot: LaserDot {}
    property var islandWindow: null
    readonly property Component islandWindowComponent: Component {
        // The main window's frames move the Island's clock while it's open.
        IslandWindow { mainWindow: app.mainWindow }
    }

    // The floating pill, or on a Mac the Island in the menu bar, whose card
    // opens from this window too (IslandWindow.qml).
    function syncIslandWindow() {
        if (Preferences.nectarIsland || (Qt.platform.os === "osx" && Preferences.menuBarStatus && !Preferences.hideTrayIcon)) {
            if (!app.islandWindow) {
                const w = islandWindowComponent.createObject(app)
                if (w) {
                    app.islandWindow = w
                } else {
                    console.warn("IslandWindow createObject failed:", islandWindowComponent.errorString())
                }
            }
        } else {
            if (app.islandWindow) {
                app.islandWindow.destroy()
                app.islandWindow = null
            }
        }
    }

    // NectarLink's own pop-ups for phone notifications, while there are any.
    property var ownPopupsWindow: null
    readonly property Component ownPopupsWindowComponent: Component {
        OwnPopupsWindow {}
    }
    function syncOwnPopups() {
        const any = OwnPopups.items.length > 2
        if (any && !app.ownPopupsWindow) {
            app.ownPopupsWindow = ownPopupsWindowComponent.createObject(app)
            if (!app.ownPopupsWindow)
                console.warn("OwnPopupsWindow createObject failed:", ownPopupsWindowComponent.errorString())
            else
                app.ownPopupsWindow.writingChanged.connect(app.syncOwnPopups)
        // Not over a reply being written: that's there until it's closed.
        } else if (!any && app.ownPopupsWindow && !app.ownPopupsWindow.writing) {
            app.ownPopupsWindow.destroy()
            app.ownPopupsWindow = null
            if (!app.mainWindow)
                trayTrimTimer.restart()
        }
    }

    readonly property ShelfHost shelfHost: ShelfHost {
        onReleased: app.trayTrimTimer.restart()
    }
    // While it's open.
    readonly property var shelfWindow: shelfHost.window

    readonly property var shelfControls: JSON.parse(Preferences.shelfControls || "{}")
    property rect shelfEdgeZone: Qt.rect(0, 0, 0, 0)
    property bool shelfEdgeInside: true
    property bool openingShelfFromEdge: false

    function updateShelfEdge() {
        const sample = JSON.parse(ClipboardOverlays.shelfEdgeSample() || "[]")
        let inZone = false
        let inShelf = false
        if (sample.length === 6 && sample[2] > 0 && sample[3] > 0) {
            const [x, y, width, height, pointerX, pointerY] = sample
            const thickness = Math.min(width, shelfControls.edgeThickness)
            const span = Math.max(1, Math.round(height * shelfControls.edgeHeight / 100))
            shelfEdgeZone = Qt.rect(shelfControls.edgeLeft ? x : x + width - thickness,
                y + Math.round((height - span) * shelfControls.edgeOffset / 100), thickness, span)
            function contains(rect) {
                return pointerX >= rect.x && pointerX < rect.x + rect.width
                    && pointerY >= rect.y && pointerY < rect.y + rect.height
            }
            inZone = contains(shelfEdgeZone)
            inShelf = Boolean(shelfWindow && contains(shelfWindow))
            if (inZone && !shelfEdgeInside && !ClipboardOverlays.shelfOpen) {
                openingShelfFromEdge = true
                ClipboardOverlays.openShelfFromEdge()
                openingShelfFromEdge = false
            }
            shelfEdgeInside = inZone
        } else {
            shelfEdgeZone = Qt.rect(0, 0, 0, 0)
            // Require a fresh entry after a fullscreen app or game.
            shelfEdgeInside = true
        }
        if (!inZone && !inShelf && shelfWindow && shelfWindow.edgeCanDismiss)
            shelfWindow.dismiss()
    }

    readonly property Timer shelfEdgeTimer: Timer {
        interval: 120
        repeat: true
        running: Qt.platform.os === "windows" && Boolean(app.shelfControls.edgeEnabled)
        onTriggered: app.updateShelfEdge()
        onRunningChanged: {
            if (!running) {
                app.shelfEdgeZone = Qt.rect(0, 0, 0, 0)
                app.shelfEdgeInside = true
                if (app.shelfWindow && app.shelfWindow.edgeCanDismiss)
                    app.shelfWindow.dismiss()
            }
        }
    }

    readonly property ShelfEdgeIndicator shelfEdgeIndicator: ShelfEdgeIndicator {
        zone: app.shelfEdgeZone
        style: app.shelfControls.edgeIndicator || "off"
        shelfOpen: ClipboardOverlays.shelfOpen
    }

    readonly property BesideZonePreview besideZonePreview: BesideZonePreview {}

    function showBesideZonePreview(deviceId) {
        let layout = {}
        let all = {}
        try { layout = JSON.parse(Preferences.besideLayout() || "{}") } catch (e) {}
        try { all = JSON.parse(Preferences.besideOptions || "{}") } catch (e) {}
        besideZonePreview.show(deviceId, layout, all[deviceId] || {})
    }

    function syncShelfWindow() {
        if (ClipboardOverlays.shelfOpen) {
            trayTrimTimer.stop()
            shelfHost.open(app.openingShelfFromEdge ? app.shelfEdgeZone : Qt.rect(0, 0, 0, 0),
                Boolean(app.shelfControls.edgeLeft))
        } else {
            shelfHost.close()
            if (!app.mainWindow && Object.keys(app.openMirrors).length === 0 && !ClipboardOverlays.mediaFlyoutOpen && !ClipboardOverlays.edgeDropOpen
                    && !Webcam.windowOpen)
                trayTrimTimer.restart()
        }
    }

    property var mediaFlyoutWindow: null
    readonly property Component mediaFlyoutWindowComponent: Component {
        MediaFlyoutWindow {}
    }

    function syncMediaFlyoutWindow() {
        if (ClipboardOverlays.mediaFlyoutOpen) {
            trayTrimTimer.stop()
            if (!app.mediaFlyoutWindow) {
                const w = mediaFlyoutWindowComponent.createObject(app, {
                    initialNoActivate: ClipboardOverlays.mediaFlyoutNoActivate
                })
                if (w) {
                    w.openAppRequested.connect(app.showMain)
                    app.mediaFlyoutWindow = w
                } else {
                    console.warn("MediaFlyoutWindow createObject failed:", mediaFlyoutWindowComponent.errorString())
                }
            }
        } else {
            if (app.mediaFlyoutWindow) {
                app.mediaFlyoutWindow.destroy()
                app.mediaFlyoutWindow = null
            }
            if (!app.mainWindow && Object.keys(app.openMirrors).length === 0 && !ClipboardOverlays.shelfOpen && !ClipboardOverlays.edgeDropOpen
                    && !Webcam.windowOpen)
                trayTrimTimer.restart()
        }
    }

    // The phone's camera in a window of its own (Discussion 941), while
    // Webcam.windowOpen says so.
    property var cameraWindow: null
    readonly property Component cameraWindowComponent: Component {
        CameraWindow {}
    }

    function syncCameraWindow() {
        if (Webcam.windowOpen) {
            trayTrimTimer.stop()
            if (!app.cameraWindow) {
                const w = cameraWindowComponent.createObject(app)
                if (w) {
                    app.cameraWindow = w
                } else {
                    console.warn("CameraWindow createObject failed:", cameraWindowComponent.errorString())
                }
            }
        } else {
            if (app.cameraWindow) {
                app.cameraWindow.destroy()
                app.cameraWindow = null
            }
            if (!app.mainWindow && Object.keys(app.openMirrors).length === 0 && !ClipboardOverlays.shelfOpen && !ClipboardOverlays.mediaFlyoutOpen
                    && !ClipboardOverlays.edgeDropOpen)
                trayTrimTimer.restart()
        }
    }

    property var edgeDropWindow: null
    readonly property Component edgeDropWindowComponent: Component {
        EdgeDropWindow {}
    }

    function syncEdgeDropWindow() {
        if (ClipboardOverlays.edgeDropOpen) {
            trayTrimTimer.stop()
            if (!app.edgeDropWindow) {
                const w = edgeDropWindowComponent.createObject(app)
                if (w) {
                    app.edgeDropWindow = w
                } else {
                    console.warn("EdgeDropWindow createObject failed:", edgeDropWindowComponent.errorString())
                }
            }
        } else {
            if (app.edgeDropWindow) {
                app.edgeDropWindow.destroy()
                app.edgeDropWindow = null
            }
            if (!app.mainWindow && Object.keys(app.openMirrors).length === 0 && !ClipboardOverlays.shelfOpen && !ClipboardOverlays.mediaFlyoutOpen
                    && !Webcam.windowOpen)
                trayTrimTimer.restart()
        }
    }

    // A window for each phone screen or app being mirrored, and for each other
    // PC's screen. Keyed by
    // `mirrorKey`, so a window lives as long as its mirroring.
    property var openMirrors: ({})
    readonly property Component mirrorWindowComponent: Component {
        MirrorWindow {}
    }
    readonly property Component pcScreenWindowComponent: Component {
        PcScreenWindow {}
    }

    function syncMirrorWindows() {
        let keys = []
        const pcs = {}
        try {
            for (const w of JSON.parse(Mirror.windows)) {
                keys.push(w.key)
                pcs[w.key] = Boolean(w.pc)
            }
        } catch (e) {}
        const current = app.openMirrors
        for (const k of Object.keys(current)) {
            if (keys.indexOf(k) < 0) {
                if (current[k])
                    current[k].destroy()
                delete current[k]
            }
        }
        for (const key of keys) {
            if (!current[key]) {
                const component = pcs[key] ? pcScreenWindowComponent : mirrorWindowComponent
                const w = component.createObject(app, { mirrorKey: key })
                if (w) {
                    current[key] = w
                } else {
                    console.warn("MirrorWindow createObject failed:", component.errorString())
                }
            }
        }
        if (!app.mainWindow && Object.keys(current).length === 0 && !ClipboardOverlays.shelfOpen && !ClipboardOverlays.mediaFlyoutOpen && !ClipboardOverlays.edgeDropOpen
                && !Webcam.windowOpen)
            trayTrimTimer.restart()
    }
    readonly property bool startMinimized: Qt.application.arguments.indexOf("--minimized") >= 0
        || Qt.application.arguments.indexOf("--send-to") >= 0
        // A pin or shortcut of a phone's app or screen opens only that window (#1829).
        || /^open-(app|screen):/.test(Qt.application.arguments[Qt.application.arguments.indexOf("--task") + 1])

    function allWindowsIdle() {
        return !app.mainWindow
            && Object.keys(app.openMirrors).length === 0
            && !ClipboardOverlays.shelfOpen
            && !ClipboardOverlays.mediaFlyoutOpen
            && !ClipboardOverlays.edgeDropOpen
            && !Webcam.windowOpen
            && (!app.islandWindow || !app.islandWindow.visible)
    }

    readonly property Connections islandVisibility: Connections {
        target: app.islandWindow
        function onVisibleChanged() {
            if (app.islandWindow && !app.islandWindow.visible && app.allWindowsIdle())
                app.trayTrimTimer.restart()
        }
    }

    readonly property Timer trayTrimTimer: Timer {
        interval: 350
        onTriggered: {
            if (app.allWindowsIdle()) {
                gc()
                AppController.trimWorkingSet()
            }
        }
    }

    readonly property Timer linuxIdleTrimTimer: Timer {
        interval: 5 * 60 * 1000
        repeat: true
        running: Qt.platform.os === "linux" && app.allWindowsIdle()
        onTriggered: {
            if (app.allWindowsIdle())
                AppController.trimWorkingSet()
        }
    }

    // A phone that connects while the app sits in the tray brings its texts,
    // photos and pictures; a minute later, once that's done, the same release
    // as after closing the window (about 45 MB).
    readonly property int onlineDevices: {
        let n = 0
        for (let i = 0; DeviceList.revision >= 0 && i < DeviceList.count; i++) {
            if (DeviceList.roleAt(i, "online"))
                n++
        }
        return n
    }
    property int onlineBefore: 0
    onOnlineDevicesChanged: {
        if (onlineDevices > onlineBefore && !mainWindow)
            settledTimer.restart()
        onlineBefore = onlineDevices
    }
    readonly property Timer settledTimer: Timer {
        interval: 60000
        onTriggered: app.trayTrimTimer.restart()
    }

    // Setup's choices for a phone that wasn't there yet.
    readonly property FirstPhoneSharing firstPhoneSharing: FirstPhoneSharing {}

    function showMain() {
        if (ClipboardOverlays.mediaFlyoutOpen)
            ClipboardOverlays.closeMediaFlyout(false)
        finishClosing()
        AppController.setDockVisible(true)
        trayTrimTimer.stop()
        if (!mainLoader.active || !mainLoader.item) {
            AppController.noteMainAsked()
            Theme.opening = true
            mainLoader.active = false
            mainLoader.active = true
        } else {
            mainLoader.item.bringToFront()
        }
    }

    // A tray click set to Show or hide window (#914, #992): hides the main
    // window when it's showing, the way closing it does, else shows it. Where
    // closing would quit, it's minimized instead.
    function toggleMain() {
        const win = mainLoader.active ? mainLoader.item : null
        if (win && win.visible && win.visibility !== Window.Minimized) {
            if (Preferences.closeToTray && AppController.hasTray())
                win.closeAfterAll()
            else
                win.showMinimized()
        } else {
            showMain()
        }
    }

    // Every Quit (#814): at once when nothing live would stop, otherwise the
    // main window opens to ask. Without a window to ask in, it quits.
    readonly property QuitFlow quitFlow: QuitFlow {}
    function askToQuit() {
        app.quitFlow.ask((lines) => {
            app.showMain()
            return app.mainWindow ? app.mainWindow.showQuitSheet(lines) : false
        })
    }

    // The main window closed for good: MainWindow.handleClose() already chose
    // to keep running, or NectarLink is on its way out.
    function onMainClosed() {
        if (mainLoader.active && mainLoader.item)
            mainLoader.item.saveWindowState()
        // Asked to quit, the Dock's Quit, logout: the app ends on its own.
        if (AppController.isQuitting())
            return
        // Nowhere to keep running (no tray on this Linux desktop).
        if (!Preferences.closeToTray || !AppController.hasTray()) {
            AppController.quitNow()
            return
        }
        // On macOS the Dock icon goes too when the menu bar icon is shown;
        // with the menu bar icon hidden, keep the Dock icon so the app stays reachable.
        if (!Preferences.hideTrayIcon)
            AppController.setDockVisible(false)
        // Unload after the close event has finished.
        closingMain = true
        Qt.callLater(finishClosing)
    }

    // The closed main window is still to be unloaded. Opened again before that, it goes
    // first: the one that opens is a new one, and stays.
    property bool closingMain: false
    function finishClosing() {
        if (!closingMain)
            return
        closingMain = false
        if (mainLoader.item)
            mainLoader.item.releaseAndTeardown()
        mainLoader.active = false
        trayTrimTimer.restart()
    }

    Component.onCompleted: {
        Mirror.windowsChanged.connect(app.syncMirrorWindows)
        Mirror.focusRequested.connect(key => {
            const window = app.openMirrors[key]
            if (window)
                window.bringToFront()
        })
        Preferences.nectarIslandChanged.connect(app.syncIslandWindow)
        Preferences.menuBarStatusChanged.connect(app.syncIslandWindow)
        Preferences.hideTrayIconChanged.connect(() => {
            if (Preferences.hideTrayIcon)
                AppController.setDockVisible(true)
            app.syncIslandWindow()
        })
        Preferences.besideZonePreviewRequested.connect(app.showBesideZonePreview)
        Preferences.besidePlacesChanged.connect(() => app.besideZonePreview.hide())
        app.syncMirrorWindows()
        app.syncShelfWindow()
        app.syncMediaFlyoutWindow()
        app.syncCameraWindow()
        app.syncEdgeDropWindow()
        app.syncIslandWindow()
        OwnPopups.itemsChanged.connect(app.syncOwnPopups)
        app.syncOwnPopups()
        if (!startMinimized) {
            showMain()
        } else {
            if (!Preferences.hideTrayIcon)
                AppController.setDockVisible(false)
            trayTrimTimer.restart()
        }
    }

    // Qt follows the system color scheme unless told otherwise; the window
    // frame and Mica tint must follow the app's theme instead.
    readonly property Binding colorScheme: Binding {
        target: Qt.styleHints
        property: "colorScheme"
        value: Theme.dark ? Qt.ColorScheme.Dark : Qt.ColorScheme.Light
    }

    readonly property Connections controller: Connections {
        target: AppController
        function onActivateRequested() { app.showMain() }
        function onToggleMainRequested() { app.toggleMain() }
        function onQuitAsked() { app.askToQuit() }
        function onQuitRequested() {
            if (mainLoader.active && mainLoader.item)
                mainLoader.item.saveWindowState()
            Qt.quit()
        }
    }

    readonly property Connections overlays: Connections {
        target: ClipboardOverlays
        function onShelfOpenChanged() {
            app.syncShelfWindow()
        }
        function onMediaFlyoutOpenChanged() {
            app.syncMediaFlyoutWindow()
        }
        function onEdgeDropOpenChanged() {
            app.syncEdgeDropWindow()
        }
    }

    // A ringing PC or a phone asking to control it brings the window up.
    readonly property Connections prompts: Connections {
        target: Prompts
        function onRingingFromChanged() {
            if (Prompts.ringingFrom.length > 0) {
                app.showMain()
                if (app.mainWindow)
                    app.mainWindow.flash()
            }
        }
        function onRemotePromptDeviceIdChanged() {
            if (Prompts.remotePromptDeviceId.length > 0) {
                app.showMain()
                if (app.mainWindow)
                    app.mainWindow.flash()
            }
        }
    }

    readonly property Connections cameraWindowRequests: Connections {
        target: Webcam
        function onWindowOpenChanged() { app.syncCameraWindow() }
        function onWindowRaiseRequested() {
            if (app.cameraWindow)
                app.cameraWindow.bringToFront()
        }
    }
}
