// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQuick.Effects
import app.nectarlink

// The main window: navigation rail, title bar and pages. Before any device
// is paired it shows the welcome (pairing) screen instead.
NativeWindow {
    id: window
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    // Closing goes through handleClose(): ask the first time, quit, or keep
    // running in the tray (#814). NativeWindow lets every close through once
    // the app or the session is ending.
    closeGuard: true
    onCloseBlocked: window.handleClose()

    readonly property bool showWalkthrough: AppController.status === "ready" && !Preferences.walkthroughCompleted
    readonly property bool welcome: AppController.status !== "ready" || showWalkthrough
    property string page: AppController.currentPage.length > 0 ? AppController.currentPage : "home"
    property string pendingSettingsSection: ""
    // "Customize Home" asked for before Home was built.
    property bool pendingHomeCustomize: false
    // The top-level pages; anything else shows Home.
    readonly property var pageKeys: ["home", "notifications", "timeline", "chat", "messages", "calls",
        "photos", "apps", "deck", "guide", "settings"]
    readonly property string pageKey: pageKeys.indexOf(page) >= 0 ? page : "home"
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
    onPageChanged: {
        if (AppController.currentPage !== page) AppController.currentPage = page
        whatsNewLoader.hide()
        AppController.setCallsOpen(page === "calls")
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
            AppController.runDoctor()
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
            || window.page === "calls" || window.page === "photos" || window.page === "apps")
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
    readonly property var deviceBadges: { try { return JSON.parse(AppController.deviceBadges) } catch (e) { return ({}) } }
    readonly property int otherDevicesBadge: {
        let total = 0
        for (const id in deviceBadges) {
            if (id !== currentDeviceId)
                total += deviceBadges[id]
        }
        return total
    }

    minimumWidth: Theme.layout.minWindow[0]
    minimumHeight: Theme.layout.minWindow[1]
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
        const availW = screenAvailWidth(targetScreen)
        const availH = screenAvailHeight(targetScreen)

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
            window.visibility === Window.Maximized
        )
    }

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
                AppController.refreshToastsEnabled()
                if (!window.activeFocusItem && window.contentItem)
                    window.contentItem.forceActiveFocus()
            } else {
                whatsNewLoader.hide()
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
        AppController.watchBadges(window.currentDeviceId)
        AppController.setCallsOpen(window.page === "calls")
        AppController.setNotificationsOpen(window.notificationsInView)
        followBackdrop()
        if (!window.activeFocusItem && window.contentItem)
            window.contentItem.forceActiveFocus()
    }
    darkFrame: Theme.dark
    captionHeight: Theme.topBarHeight

    function openPairing() { pairingSheet.open() }

    // Window background: a tinted veil of the theme over Mica/Acrylic (so the
    // theme's seed color is rich and clear), opaque otherwise.
    readonly property color windowSurface: Theme.graphite || Theme.amoled || Theme.hive || Theme.fluent
        ? Theme.surface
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
        Behavior on color { ColorAnimation { duration: Theme.fadeNormal } }
    }

    // Hive: the living comb behind everything, growing from the logo. It
    // holds its frame while the window isn't in front or is minimized.
    HiveBackdrop {
        id: hiveComb
        anchors.fill: parent
        visible: opacity > 0
        opacity: Theme.hive ? 1 : 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
        }
        animate: Theme.combMotion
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

    // No graphics driver: Windows draws in software, so motion stays off.
    Binding {
        target: Theme
        property: "softwareRendering"
        value: window.softwareRendering === true
    }

    // The comb's clock runs while this window is in front and showing Hive.
    Binding {
        target: Theme
        property: "combClockRunning"
        value: window.active && window.visible
               && window.visibility !== Window.Minimized && window.visibility !== Window.Hidden
    }

    // Dynamic native GPU-blurred ambient layer when "Glass" theme mode is active.
    Item {
        id: artworkAmbient
        anchors.fill: parent
        opacity: Theme.ambientBlurActive ? 1.0 : 0.0
        visible: opacity > 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
        }

        // Fixed-resolution 256x256 ambient mesh + blur so window resizing never
        // reallocates full-window GPU blur FBOs on every pixel. Loaded only while
        // the ambient backdrop shows and GPU rendering is active.
        // When Windows 11 Desktop Acrylic is active behind the window, keep the
        // mesh subtle so it tints the glass optically without fogging the live blur.
        Loader {
            anchors.fill: parent
            active: artworkAmbient.visible && !Theme.softwareRendering
            opacity: window.micaVisible
                ? (Theme.amoled ? 0.14 : (Theme.dark ? 0.22 : 0.18))
                : (Theme.amoled ? 0.45 : 0.72)
            Behavior on opacity {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 360; easing.type: Easing.OutCubic }
            }
            sourceComponent: Component {
                Item {
                    anchors.fill: parent

                    Item {
                        id: glassColorMesh
                        width: 256
                        height: 256
                        visible: false
                        layer.enabled: glassMeshBlur.visible && window.visible
                            && window.visibility !== Window.Minimized
                            && window.visibility !== Window.Hidden
                        layer.textureSize: Qt.size(256, 256)
                        layer.smooth: true

                        Rectangle {
                            width: 174; height: 174; radius: 87
                            x: -31; y: -42
                            color: Theme.primary
                            opacity: Theme.dark ? 0.56 : 0.44
                            Behavior on color { ColorAnimation { duration: 480 } }
                        }
                        Rectangle {
                            width: 154; height: 154; radius: 77
                            x: 123; y: 56
                            color: Theme.primaryContainer
                            opacity: Theme.dark ? 0.62 : 0.52
                            Behavior on color { ColorAnimation { duration: 480 } }
                        }
                        Rectangle {
                            width: 138; height: 138; radius: 69
                            x: 31; y: 128
                            color: Theme.secondaryContainer
                            opacity: Theme.dark ? 0.54 : 0.46
                            Behavior on color { ColorAnimation { duration: 480 } }
                        }
                        Rectangle {
                            width: 108; height: 108; radius: 54
                            x: 159; y: -15
                            color: Qt.lighter(Theme.primary, 1.35)
                            opacity: Theme.dark ? 0.34 : 0.28
                            Behavior on color { ColorAnimation { duration: 480 } }
                        }
                    }

                    MultiEffect {
                        id: glassMeshBlur
                        width: 256
                        height: 256
                        source: glassColorMesh
                        visible: Theme.glass
                        autoPaddingEnabled: false
                        blurEnabled: true
                        blurMax: 48
                        blur: 1.0
                        saturation: Theme.dark ? 0.42 : 0.30
                        transform: Scale {
                            xScale: artworkAmbient.width / 256
                            yScale: artworkAmbient.height / 256
                        }
                    }
                }
            }
        }

        // Translucent surface veil so UI cards and typography stay crisp over the blurred backdrop.
        Rectangle {
            anchors.fill: parent
            color: Qt.rgba(
                Theme.surface.r,
                Theme.surface.g,
                Theme.surface.b,
                Theme.glass
                    ? (window.micaVisible
                        ? (Theme.amoled ? 0.20 : (Theme.dark ? 0.12 : 0.16))
                        : (Theme.amoled ? 0.34 : (Theme.dark ? 0.24 : 0.28)))
                    : (Theme.dark ? 0.60 : 0.66)
            )
            Behavior on color {
                enabled: !Theme.reduceMotion
                ColorAnimation { duration: 360; easing.type: Easing.OutCubic }
            }
        }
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
    Rectangle {
        id: rail
        parent: shell.contentItem
        visible: !window.welcome
        // On the leading side: the right in a right-to-left language (#1251).
        // Without an anchor it stayed on the left while the pages, anchored to
        // it, mirrored to nothing.
        anchors.left: parent.left
        width: Theme.railWidth
        height: parent.height
        color: "transparent"
        property string hoveredNav: ""

        Rectangle {
            id: mark
            anchors.horizontalCenter: parent.horizontalCenter
            // Centered on the top bar, level with the page title and the window buttons.
            y: (Theme.topBarHeight - height) / 2
            width: 38; height: 38
            radius: Theme.radiusSm
            color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            PathIcon {
                anchors.centerIn: parent
                size: 22
                path: Icons.mark
                largePath: Icons.markLarge
                color: Theme.graphite ? Theme.surface : Theme.primaryContent
            }
        }
        Column {
            id: navColumn
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: mark.bottom
            anchors.topMargin: Theme.gutter
            // Up to 8 px between the items in a tall window, down to 2 px in a
            // short one (#912), keeping room for the device chip when that
            // still leaves 4 px. 10 px stays clear above the pair button.
            // In a very short window (near minWindow), items go compact so they
            // never collide with the pair button.
            readonly property int gaps: Math.max(1, children.length - 1)
            readonly property int fullItemHeight: Theme.fluent ? 52 : 54
            readonly property bool compactItems: pairButton.y - y - 10 < children.length * fullItemHeight + gaps * 2
            readonly property int roomForGaps: {
                const items = children.length > 0 ? children.length * children[0].implicitHeight : 0
                return Math.max(0, pairButton.y - y - 10 - items)
            }
            readonly property int chipRoom: DeviceList.count > 0
                ? deviceChip.height + deviceChip.anchors.bottomMargin + 8 : 0
            spacing: {
                if (deviceStack.active) {
                    // Pinned devices (#873) come first: room for them with
                    // their names if the gaps keep 2 px (a long one on two
                    // lines if it can, #1066), else without; the gaps get
                    // what's left.
                    const room = roomForGaps + 10 - deviceStack.anchors.topMargin - deviceStack.anchors.bottomMargin
                    for (const named of [deviceStack.tallNeed, deviceStack.fullNeed]) {
                        const withNames = Math.floor((room - named) / gaps)
                        if (withNames >= 2)
                            return Math.min(8, withNames)
                    }
                    return Math.max(2, Math.min(8, Math.floor((room - deviceStack.compactNeed) / gaps)))
                }
                const withChip = Math.floor((roomForGaps - chipRoom) / gaps)
                if (withChip >= 4)
                    return Math.min(8, withChip)
                return Math.max(2, Math.min(8, Math.floor(roomForGaps / gaps)))
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.home
                text: qsTr("Home")
                selected: window.page === "home" || window.page === "timeline" || window.page === "chat"
                activeHover: rail.hoveredNav === "home"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "home"
                    else if (rail.hoveredNav === "home") rail.hoveredNav = ""
                }
                onClicked: window.page = "home"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.bell
                text: qsTr("Notifications", "Side rail label; keep it short")
                badge: AppController.notificationsBadge
                selected: window.page === "notifications"
                activeHover: rail.hoveredNav === "notifications"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "notifications"
                    else if (rail.hoveredNav === "notifications") rail.hoveredNav = ""
                }
                onClicked: window.page = "notifications"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.messages
                text: qsTr("Messages")
                badge: AppController.unreadMessagesBadge
                selected: window.page === "messages"
                activeHover: rail.hoveredNav === "messages"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "messages"
                    else if (rail.hoveredNav === "messages") rail.hoveredNav = ""
                }
                onClicked: window.page = "messages"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.call
                text: qsTr("Calls")
                badge: AppController.missedCallsBadge
                selected: window.page === "calls"
                activeHover: rail.hoveredNav === "calls"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "calls"
                    else if (rail.hoveredNav === "calls") rail.hoveredNav = ""
                }
                onClicked: window.page = "calls"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.photo
                text: qsTr("Photos")
                selected: window.page === "photos"
                activeHover: rail.hoveredNav === "photos"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "photos"
                    else if (rail.hoveredNav === "photos") rail.hoveredNav = ""
                }
                onClicked: window.page = "photos"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.apps
                text: qsTr("Apps")
                selected: window.page === "apps"
                activeHover: rail.hoveredNav === "apps"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "apps"
                    else if (rail.hoveredNav === "apps") rail.hoveredNav = ""
                }
                onClicked: window.page = "apps"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.deck
                text: qsTr("Deck")
                selected: window.page === "deck"
                activeHover: rail.hoveredNav === "deck"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "deck"
                    else if (rail.hoveredNav === "deck") rail.hoveredNav = ""
                }
                onClicked: window.page = "deck"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.book
                text: qsTr("Guide")
                selected: window.page === "guide"
                activeHover: rail.hoveredNav === "guide"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "guide"
                    else if (rail.hoveredNav === "guide") rail.hoveredNav = ""
                }
                onClicked: window.page = "guide"
            }
            NavItem {
                compact: navColumn.compactItems
                iconPath: Icons.settings
                text: qsTr("Settings")
                selected: window.page === "settings"
                activeHover: rail.hoveredNav === "settings"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "settings"
                    else if (rail.hoveredNav === "settings") rail.hoveredNav = ""
                }
                onClicked: window.page = "settings"
            }
        }
        // The device the pages show: click to pick another.
        FocusScope {
            id: deviceChip
            // Only where it fits under the pages: a short window has no room (the
            // pages switch devices too).
            visible: DeviceList.count > 0 && !deviceStack.active
                && navColumn.y + navColumn.height + 8 + height + anchors.bottomMargin <= pairButton.y
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: pairButton.top
            anchors.bottomMargin: 14
            width: Theme.railWidth - 8
            height: chipIcon.height + chipName.height + 8
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: window.otherDevicesBadge > 0
                ? qsTr("Device: %1. Switch device, %n new on the others", "", window.otherDevicesBadge).arg(window.currentDeviceName)
                : qsTr("Device: %1. Switch device").arg(window.currentDeviceName)
            Accessible.onPressAction: deviceMenu.open()
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    deviceMenu.open()
                    event.accepted = true
                }
            }
            Rectangle {
                id: chipIcon
                anchors.horizontalCenter: parent.horizontalCenter
                width: 40; height: 40
                radius: width / 2
                color: chipMouse.containsMouse || deviceMenu.opened ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                border.width: Theme.focusVisible(deviceChip) ? 2 : 1
                border.color: Theme.focusVisible(deviceChip) ? Theme.primary : Theme.outlineVariant
                Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
                // The row of the device shown gives its kind and whether it's online.
                Repeater {
                    model: DeviceList
                    delegate: Item {
                        required property int index
                        required property string kind
                        required property bool online
                        visible: index === window.currentDeviceIndex
                        anchors.fill: parent
                        Icon {
                            anchors.centerIn: parent
                            size: Theme.iconLg
                            name: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                            color: Theme.surfaceContent
                        }
                        StatusDot {
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.rightMargin: -2
                            anchors.bottomMargin: -2
                            online: parent.online
                        }
                    }
                }
            }
            // What's waiting on the other devices: a reason to click.
            Badge {
                readonly property real ltrX: chipIcon.x + chipIcon.width - width / 2 - 2
                x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
                y: chipIcon.y - 4
                count: window.otherDevicesBadge
            }
            Txt {
                id: chipName
                anchors.top: chipIcon.bottom
                anchors.topMargin: 4
                anchors.horizontalCenter: parent.horizontalCenter
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: window.currentDeviceName
                role: "caption"
                muted: true
                elide: Text.ElideRight
            }
            MouseArea {
                id: chipMouse
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Theme.controlCursor
                onClicked: deviceMenu.open()
            }
        }
        // With devices pinned (#873), they stand here in place of the chip:
        // each one a click away, More for the rest.
        RailDeviceStack {
            id: deviceStack
            readonly property bool active: window.railPinned.length > 0
            visible: active
            anchors.top: navColumn.bottom
            anchors.topMargin: 8
            anchors.bottom: pairButton.top
            anchors.bottomMargin: 14
            anchors.horizontalCenter: parent.horizontalCenter
            width: Theme.railWidth
            pinnedIds: active ? window.railPinned : []
            currentIndex: window.currentDeviceIndex
            badges: window.deviceBadges
            menuOpen: deviceMenu.opened
            onPicked: (row) => window.pickDevice(row)
            onMoreRequested: deviceMenu.open()
            // The last pin was unpinned from the keyboard: the chip is back.
            onFocusReleased: if (deviceChip.visible) deviceChip.forceActiveFocus(Qt.TabFocusReason)
        }
        IconButton {
            id: pairButton
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 18
            iconPath: Icons.plus
            label: qsTr("Pair a new device")
            tonal: true
            onClicked: window.openPairing()
        }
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

        Item {
            id: topBar
            anchors.left: parent.left
            width: parent.width - captionButtons.width
            height: Theme.topBarHeight
            IconButton {
                id: backToHome
                anchors.left: parent.left
                anchors.leftMargin: Theme.contentPadding - 6
                anchors.verticalCenter: parent.verticalCenter
                visible: window.page === "timeline" || window.page === "chat"
                iconPath: Icons.back
                label: qsTr("Back to Home")
                onClicked: window.page = "home"
                Component.onCompleted: window.addCaptionHole(backToHome)
            }
            Txt {
                id: pageTitle
                anchors.left: backToHome.visible ? backToHome.right : parent.left
                anchors.leftMargin: backToHome.visible ? 6 : Theme.contentPadding
                anchors.verticalCenter: parent.verticalCenter
                text: window.page === "home" ? qsTr("Home")
                    : window.page === "notifications" ? qsTr("Notifications")
                    : window.page === "timeline" ? qsTr("Timeline")
                    : window.page === "chat" ? qsTr("Chat with %1").arg(window.currentDeviceName)
                    : window.page === "messages" ? qsTr("Messages")
                    : window.page === "calls" ? qsTr("Calls")
                    : window.page === "photos"
                        ? (window.currentPage && window.currentPage.showingFiles === true ? qsTr("Files") : qsTr("Photos"))
                    : window.page === "apps" ? qsTr("Apps")
                    : window.page === "deck" ? qsTr("Deck")
                    : window.page === "guide" ? qsTr("Features guide")
                    : qsTr("Settings")
                role: "headline"
                size: 20
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }
            // Screen sharing: a live pill in the title bar, so the page never shifts. It sits
            // centered, and slides aside rather than overlap the title or the actions.
            Rectangle {
                id: sharingPill
                readonly property bool shown: AppController.pcMirrorActive
                readonly property bool rtl: LayoutMirroring.enabled
                readonly property real titleEnd: rtl ? parent.width - pageTitle.x : pageTitle.x + pageTitle.width
                readonly property real actionsStart: rtl ? parent.width - topBarActions.x - topBarActions.width : topBarActions.x
                readonly property real room: actionsStart - titleEnd - 32
                readonly property real offset: Math.max(titleEnd + 16,
                    Math.min((parent.width - width) / 2, actionsStart - width - 16))
                readonly property bool camera: AppController.pcMirrorCamera
                readonly property string fullText: camera
                    ? (AppController.pcMirrorDeviceName.length > 0
                        ? qsTr("Sharing webcam with %1").arg(AppController.pcMirrorDeviceName)
                        : qsTr("Sharing webcam"))
                    : AppController.pcMirrorDeviceName.length > 0
                        ? qsTr("Sharing screen with %1").arg(AppController.pcMirrorDeviceName)
                        : qsTr("Sharing screen")

                height: 34
                width: Math.max(0, Math.min(14 + 10 + 8 + sharingLabel.implicitWidth + 12 + stopSharing.width + 4, room))
                radius: height / 2
                x: rtl ? parent.width - width - offset : offset
                anchors.verticalCenter: parent.verticalCenter
                visible: (shown || opacity > 0) && room > 120
                opacity: shown ? 1 : 0
                scale: shown ? 1 : 0.94
                color: Theme.errorContainer
                border.width: 1
                border.color: Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, Theme.dark ? 0.45 : 0.30)
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 240; easing.type: Easing.OutBack } }

                Accessible.role: Accessible.StatusBar
                Accessible.name: fullText

                // Live dot with a slow halo, like a recording light. It steps
                // at 30 frames a second: a soft glow needs no more, and an
                // animation would redraw the whole window at the display's rate.
                Item {
                    id: liveDot
                    width: 10; height: 10
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    Rectangle {
                        id: halo
                        objectName: "sharingHalo"
                        anchors.centerIn: parent
                        width: 10; height: 10; radius: 5
                        color: Theme.error
                        // 0 to 1 over each 1.4 s pulse, eased out (cubic).
                        property real phase: 0
                        readonly property real eased: 1 - Math.pow(1 - phase, 3)
                        opacity: haloClock.running ? 0.45 * (1 - eased) : 0
                        scale: 1 + 1.4 * eased
                        Timer {
                            id: haloClock
                            interval: 33
                            repeat: true
                            running: sharingPill.shown && sharingPill.visible
                                && window.visible
                                && window.visibility !== Window.Minimized
                                && window.visibility !== Window.Hidden
                                && !Theme.reduceMotion && Qt.application.state === Qt.ApplicationActive
                            onTriggered: halo.phase = (Date.now() % 1400) / 1400
                        }
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: 8; height: 8; radius: 4
                        color: Theme.error
                    }
                }
                Txt {
                    id: sharingLabel
                    anchors.left: liveDot.right
                    anchors.leftMargin: 8
                    anchors.right: stopSharing.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    text: sharingPill.fullText
                    role: "label"
                    color: Theme.errorContainerContent
                    elide: Text.ElideRight
                }
                Button {
                    id: stopSharing
                    anchors.right: parent.right
                    anchors.rightMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    size: "sm"
                    variant: "tonal"
                    text: qsTr("Stop")
                    Accessible.name: sharingPill.camera
                        ? qsTr("Stop sharing this PC's webcam")
                        : qsTr("Stop sharing this PC's screen")
                    onClicked: AppController.stopPcMirror()
                    Component.onCompleted: window.addCaptionHole(stopSharing)
                }
            }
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
                        : qsTr("Command palette (Ctrl+K)")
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
                    label: qsTr("Customize Home (Ctrl+E)")
                    onClicked: window.currentPage.startCustomize()
                    Component.onCompleted: window.addCaptionHole(customizeTopBtn)
                }
                // Reconnects and syncs with the phones (the title bar lets
                // clicks through here).
                IconButton {
                    id: refresh
                    anchors.verticalCenter: parent.verticalCenter
                    visible: window.page === "home" && AppController.hasDevices
                    iconPath: Icons.refresh
                    spins: true
                    label: qsTr("Refresh")
                    onClicked: {
                        AppController.syncNow()
                        if (!Theme.reduceMotion) spin.restart()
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
                    dot: AppController.whatsNewPending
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
                                : Qt.rgba(Theme.surfaceContainerLow.r, Theme.surfaceContainerLow.g, Theme.surfaceContainerLow.b, window.micaVisible ? (Theme.dark ? 0.44 : 0.52) : (Theme.dark ? 0.56 : 0.68))))))
            Behavior on color { ColorAnimation { duration: Theme.fadeNormal } }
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
            // PageHost): coming back to one is instant. Settings and Home are
            // built in idle time after the first page shows.
            PageHost {
                id: pageHost
                objectName: "pageHost"
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: devicePillBar.visible ? devicePillBar.bottom : parent.top
                anchors.bottom: parent.bottom
                live: !window.welcome && AppController.status === "ready"
                current: window.pageKey
                preload: ["settings", "home"]
                sourceFor: key => window.pageSource(key)
                onPageLoaded: (key, item) => window.wirePage(key, item)
            }
        }
    }

    CrashCard {
        eligible: AppController.status === "ready" && !window.showWalkthrough && window.visible
    }

    StarPrompt {
        eligible: AppController.status === "ready" && !window.showWalkthrough && window.active
        onStarred: Links.open("repo")
        onSupported: Links.open("donate")
    }

    // Now and then after an update, an ask to come chat on Discord: never
    // while the star prompt or What's new is open, one ask at a time.
    DiscordPrompt {
        eligible: AppController.status === "ready" && !window.showWalkthrough && window.active
            && Preferences.starPromptDone
            && !(whatsNewLoader.item && whatsNewLoader.item.opened)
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
            if ("deviceId" in item)
                item.deviceId = Qt.binding(() => window.currentDeviceId)
            if ("deviceName" in item)
                item.deviceName = Qt.binding(() => window.currentDeviceName)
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
        excluded: deviceStack.active ? deviceStack.shownIds : []
        folded: deviceStack.active ? deviceStack.foldedIds : []
        onPicked: (index) => window.pickDevice(index)
        onPairRequested: window.openPairing()
        onShareRequested: window.openWebShare()
    }
    // The rail's badges count for the device shown; the Calls page showing
    // is looking at its missed calls.
    onCurrentDeviceIdChanged: AppController.watchBadges(window.currentDeviceId)
    // The Notifications page on screen is looking at what it shows (#1104).
    readonly property bool notificationsInView: !window.welcome && window.page === "notifications"
        && window.visible && window.visibility !== Window.Minimized && window.visibility !== Window.Hidden
    onNotificationsInViewChanged: AppController.setNotificationsOpen(window.notificationsInView)
    Component.onDestruction: {
        AppController.setCallsOpen(false)
        AppController.setNotificationsOpen(false)
    }
    Connections {
        target: Pairing
        function onStateChanged() {
            if (Pairing.state === "comparing" && !window.welcome && !pairingSheet.opened) {
                pairingSheet.open()
            }
        }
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

    Sheet {
        id: ringingSheet
        opened: AppController.ringingFrom.length > 0
        dismissable: false
        cardWidth: 380
        Column {
            width: parent.width
            spacing: 16
            Avatar { anchors.horizontalCenter: parent.horizontalCenter; width: 56; height: 56; iconPath: Icons.ring; emphasized: true }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("%1 is ringing this PC").arg(AppController.ringingFrom)
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Button {
                anchors.horizontalCenter: parent.horizontalCenter
                text: qsTr("Stop ringing")
                onClicked: AppController.stopRinging()
            }
        }
    }

    Sheet {
        id: remotePromptSheet
        opened: AppController.remotePromptDeviceId.length > 0
        cardWidth: 420
        onOpenedChanged: {
            if (!opened && AppController.remotePromptDeviceId.length > 0)
                AppController.dismissRemotePrompt()
        }
        Column {
            width: parent.width
            spacing: 16
            Avatar {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 56; height: 56
                iconPath: Icons.phone
                emphasized: true
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("Allow %1 to control this PC?").arg(AppController.remotePromptDeviceName)
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("%1 wants to use this PC's mouse and keyboard. You can change this in Settings.").arg(AppController.remotePromptDeviceName)
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Not now")
                    onClicked: AppController.dismissRemotePrompt()
                }
                Button {
                    text: qsTr("Allow")
                    onClicked: AppController.allowRemoteInput(AppController.remotePromptDeviceId)
                }
            }
        }
    }

    Sheet {
        id: pcMirrorPromptSheet
        opened: AppController.pcMirrorPromptDeviceId.length > 0
        cardWidth: 460
        onOpenedChanged: {
            if (!opened && AppController.pcMirrorPromptDeviceId.length > 0)
                AppController.dismissPcMirrorPrompt()
        }
        Column {
            width: parent.width
            spacing: 16
            Avatar {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 56; height: 56
                iconPath: AppController.pcMirrorPromptCamera ? Icons.video : Icons.mirror
                emphasized: true
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: AppController.pcMirrorPromptCamera
                    ? qsTr("Allow %1 to view this PC's webcam?").arg(AppController.pcMirrorPromptDeviceName)
                    : qsTr("Allow %1 to view this PC's screen?").arg(AppController.pcMirrorPromptDeviceName)
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: AppController.pcMirrorPromptCamera
                    ? qsTr("%1 wants to see the video from this PC's webcam. It can only watch: no sound, no control.").arg(AppController.pcMirrorPromptDeviceName)
                    : qsTr("%1 wants to view this PC's screen. Control needs Remote mouse, keyboard & Deck in Settings.").arg(AppController.pcMirrorPromptDeviceName)
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Not now")
                    onClicked: AppController.dismissPcMirrorPrompt()
                }
                Button {
                    variant: "tonal"
                    text: qsTr("Allow")
                    onClicked: AppController.allowPcMirrorOnce(AppController.pcMirrorPromptDeviceId)
                }
                Button {
                    text: qsTr("Allow for this device")
                    onClicked: AppController.allowPcMirrorDevice(AppController.pcMirrorPromptDeviceId)
                }
            }
        }
    }

    Sheet {
        id: pcAudioPromptSheet
        opened: AppController.pcAudioPromptDeviceId.length > 0
        cardWidth: 460
        onOpenedChanged: {
            if (!opened && AppController.pcAudioPromptDeviceId.length > 0)
                AppController.dismissPcAudioPrompt()
        }
        Column {
            width: parent.width
            spacing: 16
            Avatar {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 56; height: 56
                iconPath: Icons.speaker
                emphasized: true
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("Play this PC's sound on %1?").arg(AppController.pcAudioPromptDeviceName)
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: qsTr("%1 asked to play everything this PC plays, calls included, on itself.").arg(AppController.pcAudioPromptDeviceName)
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Not now")
                    onClicked: AppController.dismissPcAudioPrompt()
                }
                Button {
                    variant: "tonal"
                    text: qsTr("Allow")
                    onClicked: AppController.allowPcAudioOnce(AppController.pcAudioPromptDeviceId)
                }
                Button {
                    text: qsTr("Allow for this device")
                    onClicked: AppController.allowPcAudioDevice(AppController.pcAudioPromptDeviceId)
                }
            }
        }
    }

    Sheet {
        id: continuityPasteSheet
        opened: AppController.continuityPastePromptVisible
        cardWidth: 440
        onOpenedChanged: {
            if (!opened && AppController.continuityPastePromptVisible)
                AppController.dismissContinuityPaste()
        }
        Column {
            width: parent.width
            spacing: 16
            Avatar {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 56; height: 56
                iconPath: Icons.camera
                emphasized: true
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: AppController.continuityPastePromptTitle.length > 0
                    ? AppController.continuityPastePromptTitle
                    : qsTr("Photo ready on clipboard")
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: AppController.continuityPastePromptBody
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Keep on clipboard")
                    onClicked: AppController.dismissContinuityPaste()
                }
                Button {
                    text: qsTr("Paste into active window")
                    onClicked: AppController.confirmContinuityPaste()
                }
            }
        }
    }

    CaptionButtons {
        id: captionButtons
        window: window
        anchors.top: parent.top
        anchors.right: parent.right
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
        target: AppController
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
        target: AppController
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
