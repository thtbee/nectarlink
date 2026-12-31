// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The main window's title bar, one line: back to Home, the page's title, the
// devices, the screen sharing pill and the action buttons. When it's tight,
// Commands loses its text first, then the devices fold, and the title elides
// last. Nothing in it wraps or overlaps.
Item {
    id: bar
    required property NativeWindow window
    // The devices, on the pages that are about one.
    readonly property bool showDevices: DeviceList.count > 1
        && ["home", "notifications", "messages", "calls", "photos", "apps", "adb"].indexOf(window.page) >= 0
    property int currentDevice: 0
    // Notifications has All first, and filters.
    readonly property bool filtersDevices: window.page === "notifications"
    property string deviceFilter: ""
    property alias pendingOpen: actions.pendingOpen
    property alias whatsNewOpen: actions.whatsNewOpen
    property alias refreshButton: actions.refreshButton
    property alias whatsNewButton: actions.whatsNewButton
    signal devicePicked(int index, string deviceId)
    signal allDevicesPicked()
    signal moreDevicesRequested(Item source, var entries, bool fromKeyboard)
    signal pendingToggled()
    signal whatsNewToggled()

    function spinRefresh() { actions.spinRefresh() }
    // What was picked in the menu for the devices that didn't fit.
    function pickDevice(key) { devices.pick(key) }

    // Where things go, from the leading edge. All from the widths things want,
    // never from the ones they were given, so no step waits for another.
    readonly property real titleStart: backToHome.visible ? Theme.contentPadding + backToHome.width : Theme.contentPadding
    readonly property real titleWidth: Math.ceil(pageTitle.implicitWidth)
    readonly property int endMargin: 6
    readonly property bool tight: titleStart + titleWidth
        + (showDevices ? 12 + devices.naturalWidth : 0)
        + (sharingPill.shown ? 16 + sharingPill.fullWidth : 0)
        + 16 + actions.wideWidth + endMargin > width
    // Long words, larger text and the sharing pill in the smallest window:
    // Clear chat's text goes too, before the title has no room at all.
    readonly property bool iconsOnly: tight && roomBeside(actions.tightWidth) < 60
    readonly property real actionsWidth: iconsOnly ? actions.leastWidth : tight ? actions.tightWidth : actions.wideWidth
    readonly property real actionsStart: width - endMargin - actionsWidth
    // For the title and the devices.
    readonly property real middle: roomBeside(actionsWidth) - (sharingPill.keepsWords ? sharingPill.wordsWidth : 0)
    function roomBeside(buttons) {
        return width - endMargin - buttons - 16 - titleStart - (sharingPill.shown ? 16 + sharingPill.leastWidth : 0)
    }

    // The pages' keys, top to bottom in the side bar.
    property var order: []
    // Another page: its title comes from the way it is in the side bar, and the
    // devices go along to where it ends. Everything else is in its place: the
    // window moves its pages meanwhile, so this isn't left to a Glide.
    property string _titled: ""
    property real _devicesAt: 0
    readonly property bool turning: titleTurn.running || titleFade.running
    function turn() {
        // One that isn't in the side bar is just under Home, as in PageHost.
        const place = key => order.indexOf(key) >= 0 ? order.indexOf(key) : 0.5
        const from = place(_titled), to = place(window.page)
        const known = _titled.length > 0
        _titled = window.page
        const devicesWere = _devicesAt
        _devicesAt = devices.visible ? devices.x : 0
        if (!known || !visible)
            return
        titleTurn.value = Theme.reduceMotion ? 0 : (to < from ? -Theme.rowTravel : Theme.rowTravel)
        titleTurn.kick()
        titleFade.restart()
        if (devices.visible && devicesWere > 0 && devicesWere !== devices.x && !Theme.reduceMotion) {
            devicesTurn.value += devicesWere - devices.x
            devicesTurn.kick()
        }
    }
    Connections {
        target: bar.window
        function onPageChanged() { Qt.callLater(bar.turn) }
    }
    Component.onCompleted: {
        _titled = window.page
        _devicesAt = devices.visible ? devices.x : 0
    }
    MotionSpring {
        id: titleTurn
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
    }
    NumberAnimation {
        id: titleFade
        target: titleBox
        property: "opacity"
        from: 0
        to: 1
        duration: Theme.reduceMotion ? Theme.fadeFast : Theme.fadeNormal
        easing.type: Easing.OutCubic
    }
    MotionSpring {
        id: devicesTurn
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
    }

    height: Theme.topBarHeight
    IconButton {
        id: backToHome
        objectName: "backToHome"
        compact: true
        anchors.left: parent.left
        anchors.leftMargin: Theme.contentPadding - 6
        anchors.verticalCenter: parent.verticalCenter
        visible: window.page === "timeline" || window.page === "chat"
        iconPath: Icons.back
        label: qsTranslate("MainWindow", "Back to Home")
        onClicked: window.page = "home"
        Component.onCompleted: window.addCaptionHole(backToHome)
    }
    Picture {
        id: titleBox
        on: bar.turning && !Theme.reduceMotion
        anchors.left: backToHome.visible ? backToHome.right : parent.left
        anchors.leftMargin: backToHome.visible ? 6 : Theme.contentPadding
        anchors.verticalCenter: parent.verticalCenter
        width: Math.max(0, Math.min(bar.titleWidth, bar.middle - (bar.showDevices ? 12 + devices.width : 0)))
        height: pageTitle.height
        transform: Translate { y: titleTurn.value }
    }
    Txt {
        id: pageTitle
        objectName: "pageTitle"
        parent: titleBox.place
        width: titleBox.width
        elide: Text.ElideRight
        text: window.page === "home" ? qsTranslate("MainWindow", "Home")
            : window.page === "notifications" ? qsTranslate("MainWindow", "Notifications")
            : window.page === "timeline" ? qsTranslate("MainWindow", "Timeline")
            : window.page === "chat" ? qsTranslate("MainWindow", "Chat with %1").arg(window.currentDeviceName)
            : window.page === "messages" ? qsTranslate("MainWindow", "Messages")
            : window.page === "calls" ? qsTranslate("MainWindow", "Calls")
            : window.page === "photos"
                ? (window.currentPage && window.currentPage.showingFiles === true ? qsTranslate("MainWindow", "Files") : qsTranslate("MainWindow", "Photos"))
            : window.page === "apps" ? qsTranslate("MainWindow", "Apps")
            : window.page === "deck" ? qsTranslate("MainWindow", "Deck")
            : window.page === "adb" ? qsTranslate("MainWindow", "adb commands")
            : window.page === "guide" ? qsTranslate("MainWindow", "Features guide")
            : qsTranslate("MainWindow", "Settings")
        role: "headline"
        size: 17
        weight: Theme.graphiteType && !Theme.fontPicked ? 400 : 600
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    DevicePillBar {
        id: devices
        anchors.left: titleBox.right
        anchors.leftMargin: 12
        transform: Translate { x: devicesTurn.value }
        layer.enabled: devicesTurn.running && !activeFocus
        layer.smooth: true
        layer.textureSize: Qt.size(Math.round(width * Screen.devicePixelRatio), Math.round(height * Screen.devicePixelRatio))
        onXChanged: noteX()
        onVisibleChanged: noteX()
        // Where they are, but for what another page moves: turn needs to know
        // where they were.
        function noteX() {
            if (bar._titled === bar.window.page)
                bar._devicesAt = visible ? x : 0
        }
        anchors.verticalCenter: parent.verticalCenter
        visible: bar.showDevices
        room: Math.max(leastWidth, bar.middle - bar.titleWidth - 12)
        width: implicitWidth
        height: implicitHeight
        current: bar.currentDevice
        showAllOption: bar.filtersDevices
        allSelected: bar.filtersDevices && bar.deviceFilter === ""
        selectedDeviceId: bar.deviceFilter
        onPicked: (index, deviceId) => bar.devicePicked(index, deviceId)
        onAllClicked: bar.allDevicesPicked()
        onMoreRequested: (source, entries, fromKeyboard) => bar.moreDevicesRequested(source, entries, fromKeyboard)
    }
    // Screen sharing: a live pill in the title bar, so the page never shifts. It sits
    // centered, and slides aside rather than overlap the title or the actions.
    Rectangle {
        id: sharingPill
        objectName: "sharingPill"
        readonly property bool shown: Prompts.pcMirrorActive
        readonly property bool rtl: LayoutMirroring.enabled
        readonly property real titleEnd: bar.titleStart + pageTitle.width + (bar.showDevices ? 12 + devices.width : 0)
        readonly property real room: bar.actionsStart - titleEnd - 32
        readonly property real offset: Math.max(titleEnd + 16,
            Math.min((parent.width - width) / 2, bar.actionsStart - width - 16))
        // The light and Stop alone, for a title bar with no room for the text.
        readonly property real leastWidth: 14 + 10 + 8 + stopSharing.width + 4
        readonly property real fullWidth: Math.ceil(leastWidth + sharingWhole.implicitWidth + 12)
        // Without the device's name. The devices fold for it, the title isn't cut for it.
        readonly property real wordsWidth: Math.ceil(sharingWords.implicitWidth + 12)
        readonly property bool keepsWords: shown && bar.roomBeside(bar.actionsWidth) - wordsWidth
            >= bar.titleWidth + (bar.showDevices ? 12 + devices.leastWidth : 0)
        readonly property string shortText: camera ? qsTranslate("MainWindow", "Sharing webcam") : qsTranslate("MainWindow", "Sharing screen")
        readonly property bool camera: Prompts.pcMirrorCamera
        readonly property string fullText: camera
            ? (Prompts.pcMirrorDeviceName.length > 0
                ? qsTranslate("MainWindow", "Sharing webcam with %1").arg(Prompts.pcMirrorDeviceName)
                : qsTranslate("MainWindow", "Sharing webcam"))
            : Prompts.pcMirrorDeviceName.length > 0
                ? qsTranslate("MainWindow", "Sharing screen with %1").arg(Prompts.pcMirrorDeviceName)
                : qsTranslate("MainWindow", "Sharing screen")

        height: 34
        width: fullWidth <= room ? fullWidth : Math.max(leastWidth, Math.min(leastWidth + wordsWidth, room))
        radius: height / 2
        x: rtl ? parent.width - width - offset : offset
        anchors.verticalCenter: parent.verticalCenter
        visible: shown || opacity > 0
        opacity: shown ? 1 : 0
        scale: shown ? 1 : 0.94
        color: Theme.errorContainer
        border.width: 1
        border.color: Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, Theme.dark ? 0.45 : 0.30)
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        Lively on scale {}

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
        Txt { id: sharingWhole; visible: false; role: "label"; text: sharingPill.fullText }
        Txt { id: sharingWords; visible: false; role: "label"; text: sharingPill.shortText }
        Txt {
            id: sharingLabel
            objectName: "sharingLabel"
            anchors.left: liveDot.right
            anchors.leftMargin: 8
            anchors.right: stopSharing.left
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            // Rather none than "Sh…".
            visible: width >= Math.min(60, implicitWidth)
            text: width >= sharingWhole.implicitWidth ? sharingPill.fullText : sharingPill.shortText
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
            text: qsTranslate("MainWindow", "Stop")
            Accessible.name: sharingPill.camera
                ? qsTranslate("MainWindow", "Stop sharing this PC's webcam")
                : qsTranslate("MainWindow", "Stop sharing this PC's screen")
            onClicked: Prompts.stopPcMirror()
            Component.onCompleted: window.addCaptionHole(stopSharing)
        }
    }
    MainTopBarActions {
        id: actions
        objectName: "topBarActions"
        anchors.right: parent.right
        anchors.rightMargin: bar.endMargin
        anchors.verticalCenter: parent.verticalCenter
        window: bar.window
        tight: bar.tight
        iconsOnly: bar.iconsOnly
        onPendingToggled: bar.pendingToggled()
        onWhatsNewToggled: bar.whatsNewToggled()
    }
}
