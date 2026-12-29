// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import app.nectarlink

// The main window: navigation rail, title bar and pages. Before any device
// is paired it shows the welcome (pairing) screen instead.
NativeWindow {
    id: window
    // Where a page's sheet goes while it's open: over the whole window (Sheet).
    readonly property Item sheetHost: window.contentItem

    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    // Closing goes through handleClose(): ask the first time, quit, or keep
    // running in the tray (#814). NativeWindow lets every close through once
    // the app or the session is ending.
    closeGuard: true
    onCloseBlocked: window.handleClose()

    // On screen once its first frame is there, not as an empty frame before.
    holdUntilDrawn: true
    // And with the first frame as it stays: Home, not the welcome page the
    // core's start would show first, and the phone's picture on it. Without
    // them after a while it shows as it is.
    readonly property bool coreStarting: AppController.status === "starting" && Preferences.walkthroughCompleted
    readonly property bool pictureLoading: currentPage !== null && currentPage.pictureLoading === true
    readyToShow: !coreStarting && (!pictureLoading || pictureWait.over)
    holdLimit: coreStarting ? 1500 : 1000
    Timer {
        id: pictureWait
        property bool over: false
        interval: 80
        onTriggered: over = true
    }
    Connections {
        target: window
        enabled: window.held && !window.coreStarting && !pictureWait.over
        function onFrameSwapped() { if (!pictureWait.running) pictureWait.start() }
    }
    onHeldChanged: {
        if (!held) {
            Theme.opening = false
        } else if (wantBackdrop) {
            // Nobody sees it settle.
            micaSettle.stop()
            micaVisible = true
        }
    }

    readonly property bool showWalkthrough: AppController.status === "ready" && !Preferences.walkthroughCompleted
    readonly property bool welcome: AppController.status !== "ready" || showWalkthrough
    property string page: AppController.currentPage.length > 0 ? AppController.currentPage : "home"
    property string pendingSettingsSection: ""
    // "Customize Home" asked for before Home was built.
    property bool pendingHomeCustomize: false
    // The top-level pages; anything else shows Home.
    readonly property var pageKeys: ["home", "notifications", "timeline", "chat", "messages", "calls",
        "photos", "apps", "deck", "guide", "settings"].concat(AdbCommands.enabled ? ["adb"] : [])
    readonly property string pageKey: pageKeys.indexOf(page) >= 0 ? page : "home"
    // Pages that send from their bottom right corner.
    readonly property bool chatShown: pageKey === "chat" || pageKey === "messages"
    // The page on screen, once it's built (null before).
    readonly property Item currentPage: pageHost.currentItem
    function pageSource(key) {
        const base = "qrc:/qt/qml/app/nectarlink/qml/pages/"
        switch (key) {
        case "notifications": return base + "NotificationsPage.qml"
        case "timeline": return base + "TimelinePage.qml"
        case "chat": return base + "ChatPage.qml"
        case "messages": return base + "MessagesPage.qml"
        case "calls": return base + "CallsPage.qml"
        case "photos": return base + "PhotosPage.qml"
        case "apps": return base + "AppsPage.qml"
        case "deck": return base + "DeckPage.qml"
        case "guide": return base + "FeaturesGuidePage.qml"
        case "adb": return base + "AdbPage.qml"
        case "settings": return base + "SettingsPage.qml"
        default: return base + "HomePage.qml"
        }
    }
    // A page was built (on a visit or ahead of one): connect it to the window.
    function wirePage(key, item) {
        if ("deviceId" in item)
            item.deviceId = Qt.binding(() => window.currentDeviceId)
        if ("deviceName" in item)
            item.deviceName = Qt.binding(() => window.currentDeviceName)
        if ("externalDeviceBar" in item)
            item.externalDeviceBar = true
        if (key === "notifications" && "deviceFilter" in item) {
            item.deviceFilter = window.notificationsDeviceFilter
            item.deviceFilterChanged.connect(() => {
                if (window.page === "notifications")
                    window.notificationsDeviceFilter = item.deviceFilter
            })
        }
        if (key === "settings" && window.pendingSettingsSection.length > 0 && "openTarget" in item) {
            item.openTarget(window.pendingSettingsSection)
            window.pendingSettingsSection = ""
        }
        if (key === "home" && window.pendingHomeCustomize && typeof item.startCustomize === "function") {
            window.pendingHomeCustomize = false
            Qt.callLater(() => item.startCustomize())
        }
        if (item.pairRequested)
            item.pairRequested.connect(window.openPairing)
        if (item.showMeRequested)
            item.showMeRequested.connect(window.navigateAndHighlight)
        if (item.restartWalkthroughRequested)
            item.restartWalkthroughRequested.connect(() => Preferences.restartWalkthrough())
        if (item.textRequested) {
            item.textRequested.connect((number, name) => {
                Messages.startChat(window.currentDeviceId, number, name)
                window.page = "messages"
            })
        }
    }
    // Pages hidden from the sidebar (#1608). They still open from the Command
    // Palette and links; the rail goes Home when the page on show is hidden.
    readonly property var hiddenRailPages: {
        let list = []
        try { list = JSON.parse(Preferences.hiddenRailPages || "[]") } catch (e) { list = [] }
        return Array.isArray(list) ? list : []
    }
    onPageChanged: {
        if (AppController.currentPage !== page) AppController.currentPage = page
        whatsNewLoader.hide()
        pendingQueueLoader.hide()
    }
    Connections {
        target: AppController
        function onCurrentPageChanged() {
            if (AppController.currentPage.length > 0 && window.page !== AppController.currentPage)
                window.page = AppController.currentPage
        }
        function onHighlightTargetChanged() {
            const targetId = AppController.highlightTarget
            if (!targetId || targetId.length === 0)
                return
            if (targetId.indexOf("__size__:") === 0) {
                const dims = targetId.substring("__size__:".length).split("x")
                if (dims.length === 2) {
                    window.width = parseInt(dims[0], 10)
                    window.height = parseInt(dims[1], 10)
                }
                AppController.clearHighlight()
                return
            }
            if (targetId.indexOf("__grab__:") === 0) {
                const outPath = targetId.substring("__grab__:".length)
                AppController.clearHighlight()
                if (outPath.length > 0) {
                    window.grabToFile(outPath)
                }
                return
            }
            window.applyHighlightNavigation(targetId)
        }
    }
    // adb commands turned off (#1733): their page is gone.
    Connections {
        target: AdbCommands
        function onEnabledChanged() {
            if (!AdbCommands.enabled && window.page === "adb")
                window.page = "home"
        }
    }
    Timer {
        id: highlightClearTimer
        interval: 2000
        onTriggered: AppController.clearHighlight()
    }
    function applyHighlightNavigation(targetId) {
        if (!targetId || targetId.length === 0)
            return
        highlightClearTimer.restart()
        if (targetId === "doctor:open") {
            Diagnostics.runDoctor()
            return
        }
        if (targetId.indexOf("settings:") === 0) {
            // Settings opens the section, and the row when the link names one
            // (settings:quit focuses Quit NectarLink).
            window.pendingSettingsSection = targetId
            window.page = "settings"
            const settings = pageHost.itemFor("settings")
            if (settings && "openTarget" in settings) {
                settings.openTarget(targetId)
                window.pendingSettingsSection = ""
            }
            return
        }
        if (targetId.indexOf("notifications:") === 0) {
            window.page = "notifications"
            return
        }
        if (targetId.indexOf("messages:") === 0) {
            window.page = "messages"
            return
        }
        if (targetId.indexOf("calls:") === 0) {
            window.page = "calls"
            return
        }
        if (targetId.indexOf("photos:") === 0) {
            window.page = "photos"
            return
        }
        if (targetId.indexOf("deck:") === 0) {
            window.page = "deck"
            return
        }
        if (targetId.indexOf("apps:") === 0) {
            window.page = "apps"
            return
        }
        if (targetId.indexOf("timeline:") === 0) {
            window.page = "timeline"
            return
        }
        window.page = "home"
    }
    function navigateAndHighlight(targetId) {
        if (!targetId || targetId.length === 0)
            return
        AppController.triggerHighlight(targetId)
        window.applyHighlightNavigation(targetId)
    }
    readonly property int currentDeviceIndex: DeviceList.count > 0
        ? Math.min(Math.max(0, AppController.currentDevice), DeviceList.count - 1) : 0
    // Notifications' optional "All phones" filter across paired devices.
    property string notificationsDeviceFilter: ""
    readonly property bool showDevicePillBar: DeviceList.count > 1
        && (window.page === "home" || window.page === "notifications" || window.page === "messages"
            || window.page === "calls" || window.page === "photos" || window.page === "apps"
            || window.page === "adb")
    Connections {
        target: DeviceList
        function onCountChanged() {
            if (DeviceList.count <= 1 || (window.notificationsDeviceFilter.length > 0
                    && DeviceList.rowOf(window.notificationsDeviceFilter) < 0)) {
                window.notificationsDeviceFilter = ""
                const notifications = pageHost.itemFor("notifications")
                if (notifications && "deviceFilter" in notifications)
                    notifications.deviceFilter = ""
            }
        }
    }
    // Read again whenever the rows change (revision): a reorder or a rename
    // keeps the count, and these calls alone wouldn't notice.
    readonly property string currentDeviceId: DeviceList.count > 0 && DeviceList.revision >= 0
        ? DeviceList.deviceIdAt(currentDeviceIndex) : ""
    readonly property string currentDeviceName: DeviceList.count > 0 && DeviceList.revision >= 0
        ? DeviceList.deviceNameAt(currentDeviceIndex) : ""

    // Devices pinned to the sidebar (#873) that are still paired, by ID, in
    // the user's order. Read again with the rows, so one that's unpaired or
    // paired again comes and goes.
    readonly property var railPinned: {
        let ids = []
        try { ids = JSON.parse(Preferences.railDevices || "[]") } catch (e) { ids = [] }
        if (!Array.isArray(ids) || DeviceList.count === 0 || DeviceList.revision < 0)
            return []
        return ids.filter((id, i) => typeof id === "string" && ids.indexOf(id) === i && DeviceList.rowOf(id) >= 0)
    }
    // Shows a device on the pages: from the rail's pins or the device list.
    function pickDevice(index) {
        AppController.currentDevice = index
        if (window.page === "notifications") {
            const pickedId = DeviceList.deviceIdAt(index)
            window.notificationsDeviceFilter = pickedId
            if (window.currentPage && "deviceFilter" in window.currentPage)
                window.currentPage.deviceFilter = pickedId
        }
    }

    // What's waiting on each device, and on all but the one shown.
    readonly property var deviceBadges: { try { return JSON.parse(HomeDiscovery.deviceBadges) } catch (e) { return ({}) } }
    readonly property int otherDevicesBadge: {
        let total = 0
        for (const id in deviceBadges) {
            if (id !== currentDeviceId)
                total += deviceBadges[id]
        }
        return total
    }

    // Never larger than the screen has room for: at 200 % a 1080p screen is
    // 960 x 540, less the taskbar.
    property size workRoom: Qt.size(Theme.layout.minWindow[0], Theme.layout.minWindow[1])
    minimumWidth: Math.min(Theme.layout.minWindow[0], workRoom.width)
    minimumHeight: Math.min(Theme.layout.minWindow[1], workRoom.height)
    // The room on the screen a rectangle is on, without the taskbar.
    function readWorkRoom(x, y, w, h) {
        let area = []
        try { area = JSON.parse(ClipboardOverlays.shelfWorkArea(Math.round(x), Math.round(y), Math.round(w), Math.round(h))) } catch (e) { area = [] }
        if (area.length === 4 && area[2] >= 320 && area[3] >= 320)
            workRoom = Qt.size(area[2], area[3])
    }
    readonly property string screenShape: Screen.name + " " + Screen.width + "x" + Screen.height + "@" + Screen.devicePixelRatio
    onScreenShapeChanged: if (visible) readWorkRoom(x, y, width, height)
    property string normalScreen: Preferences.windowScreen
    property int normalWidth: Math.max(minimumWidth, Preferences.windowWidth > 0 ? Preferences.windowWidth : 1120)
    property int normalHeight: Math.max(minimumHeight, Preferences.windowHeight > 0 ? Preferences.windowHeight : 740)
    property int normalX: Preferences.windowX
    property int normalY: Preferences.windowY
    property bool hasNormalPosition: Preferences.hasWindowPosition
    property bool restoringGeometry: true

    width: normalWidth
    height: normalHeight
    title: "NectarLink"

    function screenKey(s) {
        if (!s) return ""
        const parts = [s.manufacturer || "", s.model || "", s.serialNumber || ""].filter(function(p) { return p.length > 0 })
        if (parts.length > 0) return parts.join(":")
        return s.name || ""
    }

    function findScreen(ident) {
        const screens = Qt.application.screens
        if (!ident || ident.length === 0 || !screens || screens.length === 0) return null
        for (let i = 0; i < screens.length; ++i) {
            const s = screens[i]
            if (screenKey(s) === ident || s.name === ident) {
                return s
            }
        }
        return null
    }

    function primaryScreen() {
        const screens = Qt.application.screens
        if (screens && screens.length > 0) return screens[0]
        return window.screen ? window.screen : null
    }

    function screenOriginX(s) {
        return (s && s.virtualX !== undefined) ? s.virtualX : 0
    }

    function screenOriginY(s) {
        return (s && s.virtualY !== undefined) ? s.virtualY : 0
    }

    // A screen's own size. Its desktopAvailable* properties cover the whole
    // virtual desktop, which spans every monitor.
    function screenAvailWidth(s) {
        if (s && s.width > 0) return s.width
        return Screen.width > 0 ? Screen.width : 1920
    }

    function screenAvailHeight(s) {
        if (s && s.height > 0) return s.height
        return Screen.height > 0 ? Screen.height : 1080
    }

    function currentScreen() {
        const screens = Qt.application.screens
        if (screens && screens.length > 0) {
            const cx = window.x + Math.round(window.width / 2)
            const cy = window.y + Math.round(window.height / 2)
            for (let i = 0; i < screens.length; ++i) {
                const s = screens[i]
                const sx = screenOriginX(s)
                const sy = screenOriginY(s)
                const sw = screenAvailWidth(s)
                const sh = screenAvailHeight(s)
                if (cx >= sx && cx < sx + sw && cy >= sy && cy < sy + sh) {
                    return s
                }
            }
        }
        return window.screen ? window.screen : primaryScreen()
    }

    function updateNormalPositionFromWindow() {
        const s = currentScreen()
        const key = screenKey(s)
        if (key.length > 0) {
            normalScreen = key
        }
        normalX = window.x - screenOriginX(s)
        normalY = window.y - screenOriginY(s)
        hasNormalPosition = true
    }

    Timer {
        id: restoreCompleteTimer
        interval: 180
        onTriggered: {
            if (!Preferences.windowMaximized && window.visibility === Window.Windowed) {
                const s = findScreen(window.normalScreen) || primaryScreen()
                const targetGlobalX = screenOriginX(s) + window.normalX
                const targetGlobalY = screenOriginY(s) + window.normalY
                // In case showing changed it (see restoreAndBringToFront).
                if (window.width !== window.normalWidth) window.width = window.normalWidth
                if (window.height !== window.normalHeight) window.height = window.normalHeight
                if (window.hasNormalPosition) {
                    if (window.x !== targetGlobalX) window.x = targetGlobalX
                    if (window.y !== targetGlobalY) window.y = targetGlobalY
                } else if (window.visible) {
                    window.updateNormalPositionFromWindow()
                }
            }
            window.restoringGeometry = false
        }
    }

    Timer {
        id: geometrySaveTimer
        interval: 250
        onTriggered: window.saveWindowState()
    }

    // Note: On Wayland compositors, client-side global window coordinates (x, y) read as 0
    // and setting them is a no-op; only window dimensions, target screen, and maximized state take effect.
    function restoreAndBringToFront() {
        restoringGeometry = true
        const savedScreen = findScreen(Preferences.windowScreen)
        const targetScreen = savedScreen ? savedScreen : primaryScreen()
        const sx = screenOriginX(targetScreen)
        const sy = screenOriginY(targetScreen)
        readWorkRoom(sx, sy, screenAvailWidth(targetScreen), screenAvailHeight(targetScreen))
        const availW = Math.min(screenAvailWidth(targetScreen), Math.max(minimumWidth, workRoom.width))
        const availH = Math.min(screenAvailHeight(targetScreen), Math.max(minimumHeight, workRoom.height))

        const desiredW = Math.max(minimumWidth, Preferences.windowWidth > 0 ? Preferences.windowWidth : 1120)
        const desiredH = Math.max(minimumHeight, Preferences.windowHeight > 0 ? Preferences.windowHeight : 740)
        const minW = Math.min(minimumWidth, availW)
        const minH = Math.min(minimumHeight, availH)
        const fittedW = Math.max(minW, Math.min(desiredW, availW))
        const fittedH = Math.max(minH, Math.min(desiredH, availH))

        normalWidth = fittedW
        normalHeight = fittedH
        width = fittedW
        height = fittedH

        const targetKey = screenKey(targetScreen)
        if (targetKey.length > 0) {
            normalScreen = targetKey
        }

        if (savedScreen && Preferences.hasWindowPosition) {
            const maxRelX = Math.max(0, availW - fittedW)
            const maxRelY = Math.max(0, availH - fittedH)
            normalX = Math.max(0, Math.min(Preferences.windowX, maxRelX))
            normalY = Math.max(0, Math.min(Preferences.windowY, maxRelY))
            hasNormalPosition = true
        } else {
            normalX = Math.max(0, Math.round((availW - fittedW) / 2))
            normalY = Math.max(0, Math.round((availH - fittedH) / 2))
            hasNormalPosition = true
        }

        // NativeWindow's QML type doesn't expose `screen`; a position in
        // desktop coordinates puts the window on the right monitor anyway.
        x = sx + normalX
        y = sy + normalY

        bringToFront()
        // Again once shown: a size set before the first show comes out
        // taller by the title bar on Windows. This is also the size
        // un-maximizing returns to.
        width = fittedW
        height = fittedH
        x = sx + normalX
        y = sy + normalY
        if (Preferences.windowMaximized)
            showMaximized()
        // Where windows aren't held, it's on screen already.
        if (!held)
            Theme.opening = false
        restoreCompleteTimer.restart()
    }

    function saveWindowState() {
        geometrySaveTimer.stop()
        if (window.visible && !restoringGeometry) {
            const s = currentScreen()
            const key = screenKey(s)
            if (key.length > 0) {
                normalScreen = key
            }
            if (window.visibility === Window.Windowed
                && window.width >= window.minimumWidth && window.height >= window.minimumHeight) {
                normalX = window.x - screenOriginX(s)
                normalY = window.y - screenOriginY(s)
                hasNormalPosition = true
                normalWidth = Math.max(window.minimumWidth, window.width)
                normalHeight = Math.max(window.minimumHeight, window.height)
            }
        }
        Preferences.saveWindowGeometry(
            normalScreen,
            hasNormalPosition,
            normalX,
            normalY,
            normalWidth,
            normalHeight,
            window.shownMaximized
        )
    }
    // How it was before it was minimized or closed to the tray, which quitting
    // from there mustn't forget.
    property bool shownMaximized: Preferences.windowMaximized

    property bool resizing: resizeSettleTimer.running
    Timer {
        id: resizeSettleTimer
        interval: 140
    }
    onXChanged: if (visible && !restoringGeometry) geometrySaveTimer.restart()
    onYChanged: if (visible && !restoringGeometry) geometrySaveTimer.restart()
    onWidthChanged: {
        if (visible) {
            resizeSettleTimer.restart()
            if (!restoringGeometry)
                geometrySaveTimer.restart()
        }
    }
    onHeightChanged: {
        if (visible) {
            resizeSettleTimer.restart()
            if (!restoringGeometry)
                geometrySaveTimer.restart()
        }
    }
    // QWindow::visibilityChanged is a revisioned signal that NativeWindow's
    // QML type doesn't expose as a handler, so connect to it instead.
    Connections {
        target: window
        function onVisibilityChanged() {
            if (window.visibility === Window.Windowed || window.visibility === Window.Maximized)
                window.shownMaximized = window.visibility === Window.Maximized
            if (window.visible && !window.restoringGeometry
                && (window.visibility === Window.Windowed || window.visibility === Window.Maximized))
                geometrySaveTimer.restart()
        }
    }

    // Mica/Acrylic is applied by Windows a moment after it's requested. Showing
    // through before it's there reveals the bare desktop (a flash), so the
    // window turns translucent only once the backdrop is in place, and opaque again
    // before it is removed.
    // Which themes want it is Theme.backdropWanted. Windows 10 has no
    // backdrop: the window stays opaque there.
    readonly property bool wantBackdrop: Qt.platform.os === "windows" && systemBackdropSupported
        && Theme.backdropWanted
    property bool micaApplied: false
    property bool micaVisible: false
    // DirectWrite ClearType (Text.NativeRendering) uses dual-source RGB
    // subpixel blending, which assumes an opaque target and leaves yellow/cyan
    // colour fringes wherever Fluent's or Glass's translucent DWM backdrop
    // shows behind the rail, title bar or page layer. Use Qt's greyscale
    // rendering while that backdrop is visible; when Backdrop is Off (or on
    // Windows 10) the window is opaque and follows Theme.textRenderType.
    readonly property int textRenderType: window.micaVisible && (Theme.fluent || Theme.glass)
        ? Text.QtRendering : Theme.textRenderType
    backdrop: micaApplied
    acrylic: Theme.glass || (Theme.fluent && Preferences.fluentBackdrop === "acrylic")
    micaAlt: Theme.fluent && Preferences.fluentBackdrop === "mica_alt"
    Timer {
        id: micaSettle
        interval: 120
        onTriggered: window.micaVisible = window.wantBackdrop
    }
    Timer {
        id: micaRelease
        interval: Theme.fadeNormal + 60
        onTriggered: window.micaApplied = window.wantBackdrop
    }
    function followBackdrop() {
        if (window.wantBackdrop) {
            micaRelease.stop()
            micaApplied = true
            micaSettle.restart()
        } else {
            micaSettle.stop()
            micaVisible = false
            micaRelease.restart()
        }
    }
    onWantBackdropChanged: followBackdrop()
    Connections {
        target: window
        function onActiveChanged() {
            if (window.active) {
                Appearance.refreshToastsEnabled()
                if (!window.activeFocusItem && window.contentItem)
                    window.contentItem.forceActiveFocus()
            } else {
                whatsNewLoader.hide()
                pendingQueueLoader.hide()
            }
        }
        function onActiveFocusItemChanged() {
            if (!window.activeFocusItem && window.contentItem)
                Qt.callLater(() => {
                    if (!window.activeFocusItem && window.contentItem)
                        window.contentItem.forceActiveFocus()
                })
        }
    }
    Component.onCompleted: {
        // Later: the comb reads it as it's completed, before or after this.
        Qt.callLater(() => { Theme.combGrown = true })
        HomeDiscovery.watchBadges(window.currentDeviceId)
        HomeDiscovery.setCallsOpen(window.callsInView)
        HomeDiscovery.setNotificationsOpen(window.notificationsInView)
        followBackdrop()
        if (!window.activeFocusItem && window.contentItem)
            window.contentItem.forceActiveFocus()
    }
    darkFrame: Theme.dark
    surfaceColor: Theme.surface
    captionHeight: Theme.topBarHeight

    function openPairing() { pairingSheet.open() }

    // Window background: a tinted veil of the theme over Mica/Acrylic (so the
    // theme's seed color is rich and clear), opaque otherwise.
    readonly property color windowSurface: Theme.graphite || Theme.amoled || Theme.hive || Theme.fluent
        ? Theme.surface
        // The first-run pages are a page of their own: its tone (Bloom, light).
        : window.welcome && Theme.bloomLight ? Theme.tonedSurface
        : Qt.tint(
            Theme.surface,
            Qt.rgba(
                Theme.primaryContainer.r,
                Theme.primaryContainer.g,
                Theme.primaryContainer.b,
                Theme.isPhoneSeed ? (Theme.dark ? 0.22 : 0.30) : (Theme.dark ? 0.12 : 0.18)
            )
        )
    Rectangle {
        anchors.fill: parent
        // Fluent: the backdrop itself, as WinUI apps show it; its solid color without one.
        // Glass: airy optical wash over Desktop Acrylic so the sidebar and title bar feel
        // like vibrant native glass, deepening cleanly in AMOLED mode.
        color: window.micaVisible && (Theme.glass || !Theme.amoled)
            ? Qt.rgba(
                window.windowSurface.r,
                window.windowSurface.g,
                window.windowSurface.b,
                Theme.fluent ? 0
                    : (Theme.glass ? (Theme.amoled ? 0.34 : (Theme.dark ? 0.22 : 0.30))
                        : (Theme.graphite ? (Theme.dark ? 0.36 : 0.44)
                            : (Theme.dark ? 0.48 : 0.56)))
            )
            : window.windowSurface
        Behavior on color { enabled: !window.held; ColorAnimation { duration: Theme.fadeNormal } }
    }

    // Hive: the living comb behind everything, growing from the logo the first
    // time the window opens after NectarLink's start. It holds its frame while
    // the window isn't in front or is minimized.
    HiveBackdrop {
        id: hiveComb
        anchors.fill: parent
        visible: opacity > 0
        opacity: Theme.hive ? 1 : 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic }
        }
        animate: Theme.combMotion
        growIn: !Theme.combGrown
        growLater: Theme.opening
        ownClock: false
        time: Theme.combTime
        cell: Theme.comb.cell
        frameMs: Theme.comb.frameMs
        breathSeconds: Theme.comb.breathSeconds
        pulseSeconds: Theme.comb.pulseSeconds
        lineColor: Theme.combLine
        glowColor: Theme.combGlow
        // The center of the logo mark in the rail; the comb and its pulses
        // carry across the whole window.
        origin: Qt.point(LayoutMirroring.enabled ? width - Theme.railWidth / 2 : Theme.railWidth / 2,
                         Theme.topBarHeight / 2)
        reach: 2.4
        pulseReach: 1.05
    }

    // No graphics driver: the system or Qt draws in software, so motion stays off.
    Binding {
        target: Theme
        property: "softwareRendering"
        value: window.softwareRendering === true || !Theme.shaders
    }

    // The comb's clock runs while this window is in front and showing Hive.
    Binding {
        target: Theme
        property: "combClockRunning"
        value: window.active && window.visible
               && window.visibility !== Window.Minimized && window.visibility !== Window.Hidden
    }

    // Dynamic native GPU-blurred ambient layer when "Glass" theme mode is active.
    MainArtworkAmbient {
        id: artworkAmbient
        window: window
    }

    // Glass: a crisp 1 px overhead specular light catch along the top edge of the window.
    Rectangle {
        visible: Theme.glass
        z: 40
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 1
        color: Theme.dark ? Qt.rgba(1, 1, 1, 0.18) : Qt.rgba(1, 1, 1, 0.62)
    }

    // ---- Room for the rail and pages ----
    // A tiling window manager (Hyprland, Sway) sizes tiled windows itself and
    // can make this one smaller than its minimum. The rail and the pages then
    // keep the minimum size here and scroll, instead of overlapping each
    // other or running out of reach. Shift+wheel, a sideways swipe, or the bar
    // along the bottom moves it sideways.
    Flickable {
        id: shell
        anchors.fill: parent
        contentWidth: Math.max(width, window.minimumWidth)
        contentHeight: Math.max(height, window.minimumHeight)
        readonly property bool overflows: contentWidth > width + 0.5 || contentHeight > height + 0.5
        // Dragging would fight the pages' own scrolling; the wheel and the bar
        // move it instead.
        interactive: false
        boundsBehavior: Flickable.StopAtBounds
        clip: overflows
        // Mirrored, the rail is at the right end of the room: keep the view
        // that far from the right end as the window resizes, so the rail stays
        // in sight (#1251).
        readonly property bool rtl: LayoutMirroring.enabled
        property real gapToEnd: 0
        function keepEnd() {
            if (rtl)
                contentX = Math.max(0, contentWidth - width - gapToEnd)
        }
        onContentXChanged: if (rtl) gapToEnd = Math.max(0, contentWidth - width - contentX)
        onWidthChanged: keepEnd()
        onContentWidthChanged: keepEnd()
        onRtlChanged: {
            gapToEnd = 0
            contentX = rtl ? Math.max(0, contentWidth - width) : 0
        }

        // A handler here sits on the content item, which then takes every
        // button; the title bar's hit test on Linux skips it (#757).
        WheelHandler {
            target: null
            enabled: shell.overflows
            onWheel: (event) => {
                // Pages scroll first; what reaches here moves the room itself:
                // sideways, or up and down once a short window's page is at its end.
                const sideways = event.angleDelta.x !== 0 || event.pixelDelta.x !== 0
                    || (event.modifiers & Qt.ShiftModifier)
                if (sideways) {
                    const d = event.pixelDelta.x !== 0 ? event.pixelDelta.x
                        : event.pixelDelta.y !== 0 ? event.pixelDelta.y
                        : (event.angleDelta.x !== 0 ? event.angleDelta.x : event.angleDelta.y) / 120 * 80
                    const maxX = Math.max(0, shell.contentWidth - shell.width)
                    shell.contentX = Math.max(0, Math.min(maxX, shell.contentX - d))
                } else if (shell.contentHeight > shell.height + 0.5) {
                    const d = event.pixelDelta.y !== 0 ? event.pixelDelta.y : event.angleDelta.y / 120 * 80
                    const maxY = Math.max(0, shell.contentHeight - shell.height)
                    shell.contentY = Math.max(0, Math.min(maxY, shell.contentY - d))
                } else {
                    event.accepted = false
                }
            }
        }
    }

    // The sideways bar, shown only while the window is narrower than the rail
    // and pages need.
    Item {
        id: shellBar
        z: 50
        visible: shell.contentWidth > shell.width + 0.5
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 12
        readonly property real ratio: shell.width / shell.contentWidth
        Rectangle {
            id: shellThumb
            height: shellBarArea.containsMouse || shellDrag.active ? 8 : 5
            radius: height / 2
            y: shellBar.height - height - 2
            width: Math.max(40, shellBar.width * shellBar.ratio)
            x: {
                const maxX = shell.contentWidth - shell.width
                return maxX > 0 ? (shellBar.width - width) * (shell.contentX / maxX) : 0
            }
            color: Theme.surfaceContentVariant
            opacity: shellBarArea.containsMouse || shellDrag.active ? 0.75 : 0.5
            DragHandler {
                id: shellDrag
                target: null
                xAxis.enabled: true
                yAxis.enabled: false
                property real startX: 0
                onActiveChanged: if (active) startX = shell.contentX
                onTranslationChanged: {
                    const free = shellBar.width - shellThumb.width
                    if (free <= 0) return
                    const maxX = shell.contentWidth - shell.width
                    shell.contentX = Math.max(0, Math.min(maxX, startX + translation.x / free * maxX))
                }
            }
        }
        MouseArea {
            id: shellBarArea
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.NoButton
        }
    }

    // ---- Navigation rail ----
    NavRail {
        id: rail
        parent: shell.contentItem
        visible: !window.welcome
        // On the leading side: the right in a right-to-left language (#1251).
        // Without an anchor it stayed on the left while the pages, anchored to
        // it, mirrored to nothing.
        anchors.left: parent.left
        height: parent.height
        page: window.page
        hiddenPages: window.hiddenRailPages
        notificationsBadge: HomeDiscovery.notificationsBadge
        messagesBadge: HomeDiscovery.unreadMessagesBadge
        callsBadge: HomeDiscovery.missedCallsBadge
        currentDeviceIndex: window.currentDeviceIndex
        currentDeviceName: window.currentDeviceName
        otherDevicesBadge: window.otherDevicesBadge
        railPinned: window.railPinned
        deviceBadges: window.deviceBadges
        deviceMenuOpen: deviceMenu.opened
        onPageSelected: (key) => window.page = key
        onReorderSheetRequested: railPagesSheet.open()
        onDevicePicked: (row) => window.pickDevice(row)
        onDeviceMenuRequested: deviceMenu.open()
        onPairRequested: window.openPairing()
    }

    // ---- Title bar and pages ----
    Item {
        id: main
        parent: shell.contentItem
        visible: !window.welcome
        anchors.left: rail.right
        anchors.right: parent.right
        height: parent.height
        // The pages' rounded corner faces the rail: top right when mirrored.
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property real railCorner: Theme.fluent ? 8 : 18

        // Fluent: pages sit on one layer over Mica, rounded at the top left with
        // a hairline, as in WinUI's NavigationView. The title bar stays on Mica.
        Rectangle {
            visible: Theme.fluent
            x: main.rtl ? -1 : 0
            y: Theme.topBarHeight
            width: parent.width + 1
            height: parent.height - Theme.topBarHeight + 1
            topLeftRadius: main.rtl ? 0 : 8
            topRightRadius: main.rtl ? 8 : 0
            color: Theme.layerFill
            border.width: 1
            border.color: Theme.layerStroke
        }

        // Glass: an elevated frosted content sheet separated from the airier
        // vibrant rail and title bar by a crisp top-left specular bevel and dark keyline.
        Rectangle {
            visible: Theme.glass
            x: -1
            y: Theme.topBarHeight - 1
            width: parent.width + 2
            height: parent.height - Theme.topBarHeight + 2
            topLeftRadius: main.rtl ? 0 : 19
            topRightRadius: main.rtl ? 19 : 0
            color: "transparent"
            border.width: 1
            border.color: Theme.dark ? Qt.rgba(0, 0, 0, 0.30) : Qt.rgba(0, 0, 0, 0.08)
        }
        Rectangle {
            visible: Theme.glass
            x: main.rtl ? -1 : 0
            y: Theme.topBarHeight
            width: parent.width + 1
            height: parent.height - Theme.topBarHeight + 1
            topLeftRadius: main.rtl ? 0 : 18
            topRightRadius: main.rtl ? 18 : 0
            color: "transparent"
            border.width: 1
            border.color: Theme.dark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(1, 1, 1, 0.72)
        }

        MainTopBar {
            id: topBar
            window: window
            topBarActions: topBarActions
            anchors.left: parent.left
            width: parent.width - captionButtons.width
            Row {
                id: topBarActions
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4

                IconButton {
                    id: paletteTopBtn
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.search
                    text: qsTr("Commands")
                    label: Qt.platform.os !== "osx" && Preferences.commandPaletteHotkey.length > 0
                        ? qsTr("Command palette (%1)").arg(Preferences.commandPaletteHotkey)
                        : Format.withKeys(qsTr("Command palette (Ctrl+K)"))
                    onClicked: AppController.openCommandPalette()
                    Component.onCompleted: window.addCaptionHole(paletteTopBtn)
                }
                IconButton {
                    id: timelineTopBtn
                    anchors.verticalCenter: parent.verticalCenter
                    visible: (window.page === "home" || window.page === "timeline") && AppController.hasDevices
                    iconPath: Icons.history
                    text: qsTr("Timeline")
                    tonal: window.page === "timeline"
                    label: qsTr("Files, clips, links, photos, recordings and sessions")
                    onClicked: window.page = window.page === "timeline" ? "home" : "timeline"
                    Component.onCompleted: window.addCaptionHole(timelineTopBtn)
                }
                // Clears the chat's notes on this PC (#1195); the page asks first.
                IconButton {
                    id: clearChatTopBtn
                    objectName: "clearChat"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: window.page === "chat" && window.currentPage !== null
                             && window.currentPage.canClearChat === true
                    iconPath: Icons.trash
                    iconSize: 16
                    text: qsTr("Clear chat")
                    onClicked: window.currentPage.askClearChat()
                    Component.onCompleted: window.addCaptionHole(clearChatTopBtn)
                }
                // Arrange the cards on Home (#476); Ctrl+E too. While Home is
                // arranged, its own bar has Done.
                IconButton {
                    id: customizeTopBtn
                    objectName: "customizeHome"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: window.page === "home" && AppController.hasDevices && window.currentPage !== null
                             && window.currentPage.canCustomize === true && window.currentPage.editing !== true
                    iconPath: Icons.edit
                    iconSize: 16
                    text: qsTr("Customize")
                    label: Format.withKeys(qsTr("Customize Home (Ctrl+E)"))
                    onClicked: window.currentPage.startCustomize()
                    Component.onCompleted: window.addCaptionHole(customizeTopBtn)
                }
                // Reconnects and syncs with the phones (the title bar lets
                // clicks through here). Shows a count badge when items wait for
                // offline devices; clicking opens the pending sends panel (#1300).
                IconButton {
                    id: refresh
                    objectName: "syncButton"
                    anchors.verticalCenter: parent.verticalCenter
                    visible: AppController.hasDevices
                        && (window.page === "home" || TransferList.waitingCount > 0 || TransferList.hasFailedOrExpiredQueue)
                    iconPath: Icons.refresh
                    spins: true
                    badgeCount: TransferList.waitingCount
                    dot: TransferList.waitingCount === 0 && TransferList.hasFailedOrExpiredQueue
                    tonal: pendingQueueLoader.item ? pendingQueueLoader.item.opened : false
                    label: TransferList.waitingCount > 0
                        ? qsTr("Waiting to send (%1)").arg(TransferList.waitingCount)
                        : qsTr("Refresh")
                    onClicked: {
                        const hasPending = TransferList.waitingCount > 0 || TransferList.hasFailedOrExpiredQueue
                        const panelOpen = pendingQueueLoader.item && pendingQueueLoader.item.opened
                        if (hasPending || panelOpen) {
                            pendingQueueLoader.toggle()
                        } else {
                            AppController.syncNow()
                            if (!Theme.reduceMotion) spin.restart()
                        }
                    }
                    NumberAnimation {
                        id: spin
                        target: refresh
                        property: "iconRotation"
                        from: 0; to: 360
                        duration: 700
                        easing.type: Easing.OutCubic
                    }
                    Component.onCompleted: window.addCaptionHole(refresh)
                }
                // What's new (#461), last on the right; its dot shows after an
                // update that brought something not seen yet.
                IconButton {
                    id: whatsNewBtn
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.whatsNew
                    label: qsTr("What's new")
                    dot: Updater.whatsNewPending
                    tonal: whatsNewLoader.item ? whatsNewLoader.item.opened : false
                    onClicked: whatsNewLoader.toggle()
                    Component.onCompleted: window.addCaptionHole(whatsNewBtn)
                }
            }
        }

        Rectangle {
            id: pages
            anchors.top: topBar.bottom
            anchors.bottom: parent.bottom
            width: parent.width
            clip: true
            topLeftRadius: main.rtl ? 0 : main.railCorner
            topRightRadius: main.rtl ? main.railCorner : 0
            // Fluent: the WinUI layer behind this already draws layerFill + hairline over the backdrop.
            // Hive: lets the comb show faintly through, under opaque cards;
            // with Pure black, nothing between the cards but black and comb.
            color: Theme.fluent || Theme.hiveAmoled
                ? "transparent"
                : (Theme.hive
                    ? Qt.rgba(Theme.surfaceContainerLow.r, Theme.surfaceContainerLow.g, Theme.surfaceContainerLow.b, Theme.dark ? 0.50 : 0.58)
                    : (Theme.glass
                        ? Qt.rgba(Theme.surfaceContainerLow.r, Theme.surfaceContainerLow.g, Theme.surfaceContainerLow.b, Theme.amoled ? 0.44 : (Theme.dark ? 0.40 : 0.54))
                        : (Theme.amoled
                            ? "#07080C"
                            : (Theme.graphite
                                ? (window.micaVisible
                                    ? Qt.rgba(Theme.surfaceContainerLow.r, Theme.surfaceContainerLow.g, Theme.surfaceContainerLow.b, Theme.dark ? 0.52 : 0.60)
                                    : Theme.surfaceContainerLow)
                                // Bloom, light: the deeper tone the cards stand out on.
                                // Home has toned cards on the light page instead.
                                : Theme.bloomLight && window.page !== "home"
                                    ? Qt.rgba(Theme.tonedSurface.r, Theme.tonedSurface.g, Theme.tonedSurface.b, window.micaVisible ? 0.84 : 1)
                                    : Qt.rgba(Theme.surfaceContainerLow.r, Theme.surfaceContainerLow.g, Theme.surfaceContainerLow.b, window.micaVisible ? (Theme.dark ? 0.44 : 0.52) : (Theme.dark ? 0.56 : 0.68))))))
            Behavior on color { enabled: !window.held; ColorAnimation { duration: Theme.fadeNormal } }
            border.width: 0

            // Glass: gentle overhead reflection across the top edge of the frosted content sheet.
            Rectangle {
                visible: Theme.glass
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                height: 36
                topLeftRadius: pages.topLeftRadius
                topRightRadius: pages.topRightRadius
                gradient: Gradient {
                    GradientStop { position: 0.0; color: Qt.rgba(1, 1, 1, Theme.dark ? 0.05 : 0.24) }
                    GradientStop { position: 1.0; color: Qt.rgba(1, 1, 1, 0.0) }
                }
            }

            DevicePillBar {
                id: devicePillBar
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                visible: window.showDevicePillBar
                current: window.currentDeviceIndex
                showAllOption: window.page === "notifications"
                allSelected: window.page === "notifications" && window.notificationsDeviceFilter === ""
                selectedDeviceId: window.notificationsDeviceFilter
                onAllClicked: {
                    window.notificationsDeviceFilter = ""
                    if (window.currentPage && "deviceFilter" in window.currentPage)
                        window.currentPage.deviceFilter = ""
                }
                onPicked: (index, deviceId) => {
                    AppController.currentDevice = index
                    if (window.page === "notifications") {
                        window.notificationsDeviceFilter = deviceId
                        if (window.currentPage && "deviceFilter" in window.currentPage)
                            window.currentPage.deviceFilter = deviceId
                    }
                }
            }

            // Each page is kept once visited, while the window is open (see
            // PageHost): coming back to one is instant. The slow ones are built
            // one at a time in idle time after the first page shows, and the
            // two largest go again five minutes after they're left (Settings
            // takes about 100 MB, Photos about 55).
            PageHost {
                id: pageHost
                objectName: "pageHost"
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: devicePillBar.visible ? devicePillBar.bottom : parent.top
                anchors.bottom: parent.bottom
                live: !window.welcome && AppController.status === "ready"
                current: window.pageKey
                preload: ["settings", "home", "messages", "photos"]
                preloadDelay: 2000
                unload: ["settings", "photos"]
                sourceFor: key => window.pageSource(key)
                mark: (phase, pages) => AppController.markSwitch(phase, pages)
                onPageLoaded: (key, item) => window.wirePage(key, item)
            }
        }
    }

    CrashCard {
        eligible: AppController.status === "ready" && !window.showWalkthrough && window.visible
    }

    StarPrompt {
        eligible: !aside && AppController.status === "ready" && !window.showWalkthrough && window.active
        aside: window.chatShown
        onStarred: Links.open("repo")
        onSupported: Links.open("donate")
    }

    // Now and then after an update, an ask to come chat on Discord: never
    // while the star prompt or What's new is open, one ask at a time.
    DiscordPrompt {
        eligible: !aside && AppController.status === "ready" && !window.showWalkthrough && window.active
            && Preferences.starPromptDone
            && !(whatsNewLoader.item && whatsNewLoader.item.opened)
        aside: window.chatShown
        onJoined: Links.open("discord")
    }

    // ---- First run ----
    Loader {
        anchors.fill: parent
        active: AppController.status !== "ready"
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/pages/WelcomePage.qml" : ""
    }

    Loader {
        id: walkthroughLoader
        anchors.fill: parent
        active: window.showWalkthrough
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/pages/WalkthroughPage.qml" : ""
        onLoaded: {
            item.completed.connect(() => { window.page = "home" })
            item.openGuideRequested.connect(() => { window.page = "guide" })
        }
    }

    // ---- Overlays ----
    DeviceMenu {
        id: deviceMenu
        current: window.currentDeviceIndex
        badges: window.deviceBadges
        pinned: window.railPinned
        excluded: rail.shownPinnedIds
        folded: rail.foldedPinnedIds
        onPicked: (index) => window.pickDevice(index)
        onPairRequested: window.openPairing()
        onShareRequested: window.openWebShare()
    }
    // The rail's badges count for the device shown; the Calls page showing
    // is looking at its missed calls.
    onCurrentDeviceIdChanged: HomeDiscovery.watchBadges(window.currentDeviceId)
    // The Notifications page on screen is looking at what it shows (#1104).
    readonly property bool canBeSeen: !window.welcome && window.visible
        && window.visibility !== Window.Minimized && window.visibility !== Window.Hidden
    readonly property bool notificationsInView: canBeSeen && window.page === "notifications"
    onNotificationsInViewChanged: HomeDiscovery.setNotificationsOpen(window.notificationsInView)
    // And the Calls page at the calls it lists: one missed behind a minimized window still counts.
    readonly property bool callsInView: canBeSeen && window.page === "calls"
    onCallsInViewChanged: HomeDiscovery.setCallsOpen(window.callsInView)
    // An adb command that ends behind another window says so in a notification (#1804).
    readonly property bool inFront: active && canBeSeen
    onInFrontChanged: AdbCommands.setInFront(inFront)
    Component.onDestruction: {
        AdbCommands.setInFront(false)
        HomeDiscovery.setCallsOpen(false)
        HomeDiscovery.setNotificationsOpen(false)
    }
    // During setup the code shows on its pairing step (WalkthroughPage); one still
    // to compare when setup is skipped goes on here.
    function showPairingCode() {
        if (Pairing.state === "comparing" && !window.welcome && !pairingSheet.opened)
            pairingSheet.open()
    }
    onWelcomeChanged: window.showPairingCode()
    Connections {
        target: Pairing
        function onStateChanged() { window.showPairingCode() }
    }
    Sheet {
        id: pairingSheet
        cardWidth: 480
        onOpenedChanged: if (!opened) Pairing.cancel()
        Loader {
            id: pairingLoader
            width: parent.width
            active: pairingSheet.opened
            source: active ? "qrc:/qt/qml/app/nectarlink/qml/pages/PairingPanel.qml" : ""
            onLoaded: {
                item.width = Qt.binding(() => pairingLoader.width)
                item.running = Qt.binding(() => pairingSheet.opened)
                item.finished.connect(() => pairingSheet.close())
                item.cancelled.connect(() => pairingSheet.close())
            }
        }
    }

    // An AI agent asks the user to approve something (crate::agents).
    AgentConfirmSheet {}
    ShareToSheet {}
    WifiOfferSheet {}
    WifiShareSheet {}

    // Accessible reorder dialog opened from the sidebar's context menu (#1062).
    OnDemand {
        id: railPagesSheet
        RailPagesSheet {}
    }

    MainRingingSheet {
        id: ringingSheet
    }

    MainRemotePromptSheet {
        id: remotePromptSheet
    }

    MainPcMirrorPromptSheet {
        id: pcMirrorPromptSheet
    }

    MainPcAudioPromptSheet {
        id: pcAudioPromptSheet
    }

    MainContinuityPasteSheet {
        id: continuityPasteSheet
    }

    CaptionButtons {
        id: captionButtons
        window: window
        anchors.top: parent.top
        anchors.right: parent.right
    }

    // Pending offline sends (#1300): a small panel under the top bar's sync icon.
    Loader {
        id: pendingQueueLoader
        anchors.fill: parent
        z: 120
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/PendingQueuePanel.qml" : ""
        onLoaded: {
            item.anchorItem = refresh
            item.syncRequested.connect(() => {
                if (!Theme.reduceMotion) spin.restart()
            })
            item.open()
        }
        function toggle() {
            if (!active) active = true
            else if (item && item.opened) item.close()
            else if (item) item.open()
        }
        function hide() { if (item) item.close() }
    }

    // What's new (#461): a panel under the top bar's sparkle button. It
    // never opens by itself; the button's dot says there's something new.
    Loader {
        id: whatsNewLoader
        anchors.fill: parent
        z: 120
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/WhatsNewPanel.qml" : ""
        onLoaded: {
            item.anchorItem = whatsNewBtn
            item.open()
        }
        function toggle() {
            if (!active) active = true
            else if (item && item.opened) item.close()
            else if (item) item.open()
        }
        function hide() { if (item) item.close() }
    }
    Connections {
        target: Updater
        function onWhatsNewRequested() {
            if (!whatsNewLoader.item || !whatsNewLoader.item.opened) whatsNewLoader.toggle()
        }
    }

    // Share by QR code (#1229): from the device menu and the command palette.
    function openWebShare() {
        if (webShareLoader.active && webShareLoader.item)
            webShareLoader.item.open()
        else
            webShareLoader.active = true
    }
    Loader {
        id: webShareLoader
        anchors.fill: parent
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/WebShareSheet.qml" : ""
        onLoaded: item.open()
    }
    Connections {
        target: AppController
        function onWebShareRequested() { window.openWebShare() }
        // During setup, pairing is a step of its own.
        function onOpenPairingRequested() {
            if (window.showWalkthrough)
                Preferences.walkthroughStep = 3
            else if (!window.welcome)
                window.openPairing()
        }
    }
    Loader {
        id: doctorLoader
        anchors.fill: parent
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/DoctorSheet.qml" : ""
        onLoaded: item.open()
    }
    Loader {
        id: reportLoader
        anchors.fill: parent
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/ReportSheet.qml" : ""
        onLoaded: item.open()
    }
    Loader {
        id: yourReportsLoader
        anchors.fill: parent
        active: false
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/YourReportsSheet.qml" : ""
        onLoaded: item.open()
    }
    Connections {
        target: Report
        function onRequested() {
            if (reportLoader.active && reportLoader.item)
                reportLoader.item.open()
            else
                reportLoader.active = true
        }
        function onConversationsRequested() {
            if (reportLoader.active && reportLoader.item && reportLoader.item.opened)
                reportLoader.item.close()
            if (yourReportsLoader.active && yourReportsLoader.item)
                yourReportsLoader.item.open()
            else
                yourReportsLoader.active = true
        }
    }
    Connections {
        target: Diagnostics
        function onDoctorRequested() {
            if (doctorLoader.active && doctorLoader.item)
                doctorLoader.item.open()
            else
                doctorLoader.active = true
        }
    }

    // Quit (#814). Here only: phone screens and app windows send their keys to
    // the phone. StandardKey.Quit has nothing on Windows.
    Shortcut {
        sequences: Qt.platform.os === "osx" ? [StandardKey.Quit] : ["Ctrl+Q"]
        context: Qt.WindowShortcut
        onActivated: AppController.quitApp()
    }
    // Closes the window, as its close button does.
    Shortcut {
        sequences: [StandardKey.Close]
        context: Qt.WindowShortcut
        onActivated: window.close()
    }

    readonly property QuitFlow quitFlow: QuitFlow {}

    function handleClose() {
        // Closing again while the first-close question shows is a cancel.
        if (firstCloseSheet.opened) {
            firstCloseSheet.close()
            return
        }
        const action = quitFlow.closeAction({
            os: Qt.platform.os,
            trayAvailable: AppController.hasTray(),
            paired: AppController.hasDevices,
            closeToTray: Preferences.closeToTray,
            closeChoiceMade: Preferences.closeChoiceMade
        })
        if (action === "ask")
            firstCloseSheet.ask()
        else if (action === "quit")
            AppController.quitApp()
        else
            window.closeAfterAll()
    }

    // Closes for real: App.onMainClosed() keeps NectarLink in the tray.
    // handleClose() runs inside the close event that was held back, and Qt
    // ignores a close() made during that one, so close once it has returned.
    function closeAfterAll() {
        window.closeGuard = false
        Qt.callLater(() => window.close())
    }

    // App.askToQuit(): something live would stop, so ask here.
    function showQuitSheet(lines) {
        quitSheet.ask(lines)
        return true
    }

    QuitSheet { id: quitSheet }

    FirstCloseSheet {
        id: firstCloseSheet
        onKeepRunning: window.closeAfterAll()
        onQuit: AppController.quitApp()
    }

    Shortcut {
        sequences: ["Ctrl+K", "Ctrl+P"]
        onActivated: {
            if (AppController.commandPaletteOpen)
                AppController.closeCommandPalette()
            else
                AppController.openCommandPalette()
        }
    }

    Loader {
        id: commandPaletteLoader
        z: 150
        anchors.fill: parent
        active: AppController.commandPaletteOpen
        source: active ? "qrc:/qt/qml/app/nectarlink/qml/components/CommandPalette.qml" : ""
    }

    Toast {
        id: toast
        onActionTriggered: AppController.runClipSuggestion()
    }
    Connections {
        target: AppController
        function onToast(message) { toast.show(message) }
        function onToastWithAction(message, actionLabel) { toast.showWithAction(message, actionLabel) }
        // "Customize Home" in the command palette; a Home not built yet
        // starts arranging once it is.
        function onCustomizeHomeRequested() {
            window.page = "home"
            const home = pageHost.itemFor("home")
            if (home) {
                Qt.callLater(() => {
                    if (typeof home.startCustomize === "function")
                        home.startCustomize()
                })
            } else {
                window.pendingHomeCustomize = true
            }
        }
        function onPendingDialChanged() {
            if (AppController.pendingDial.length > 0 && window.page !== "calls")
                window.page = "calls"
        }
    }
}
