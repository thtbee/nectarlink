// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQuick.Dialogs
import QtQuick.Shapes
import app.nectarlink

// Home: the paired phone at a glance (status, battery, power level) and
// quick actions. Actions reflect the capability matrix: what isn't
// available shows what unlocks it.
Item {
    id: page
    property bool active: true
    property bool externalDeviceBar: false
    property int current: AppController.currentDevice
    Connections {
        target: AppController
        function onCurrentDeviceChanged() {
            if (page.current !== AppController.currentDevice)
                page.current = AppController.currentDevice
        }
    }
    // The device shown, for dropped files.
    property string currentDeviceId
    property string currentDeviceName
    property bool currentCanReceive: false
    signal pairRequested

    // Arranging the phone shown (#476): its controller and grid, set by its page.
    property HomeLayoutController arrange: null
    property HomeGrid arrangeGrid: null
    readonly property bool editing: arrange !== null && arrange.editing
    // Where the open card menu and the Undo on the toast send what's picked.
    property HomeLayoutController menuController: null
    property string menuCardId: ""
    property bool menuFromKeyboard: false
    property string toastDevice: ""
    property string toastUndo: ""

    // A phone's Home is shown (another PC's page isn't arranged yet).
    readonly property bool canCustomize: arrange !== null && arrange.deviceId.length > 0
                                         && arrange.deviceId === currentDeviceId
    // Customize Home: the top bar's button, the command palette and Ctrl+E.
    function startCustomize() {
        if (canCustomize)
            arrange.startEditing()
    }
    function toggleCustomize() {
        if (canCustomize)
            arrange.toggleEditing()
    }
    // The paired phones' IDs ("Use for all phones" shows with 2 or more).
    function phoneIds() {
        const ids = []
        for (let i = 0; i < DeviceList.count; i++) {
            if (!page.isPc(DeviceList.roleAt(i, "kind"), DeviceList.roleAt(i, "os")))
                ids.push(DeviceList.deviceIdAt(i))
        }
        return ids
    }
    function showHomeToast(controller, message, undo) {
        toastDevice = controller.deviceId
        toastUndo = undo
        homeToast.showWithAction(message, qsTr("Undo"))
    }
    function openCardMenu(controller, cardId, source, x, y, fromKeyboard) {
        menuController = controller
        menuCardId = cardId
        menuFromKeyboard = fromKeyboard
        controller.menuCard = cardId
        cardMenu.openAt(source, x, y, controller.menuEntries(cardId), fromKeyboard)
    }

    readonly property var localsendPeers: {
        if (!AppController.localsendEnabled || !AppController.localsendPeersJson || AppController.localsendPeersJson.length === 0)
            return []
        try {
            return JSON.parse(AppController.localsendPeersJson)
        } catch (e) {
            return []
        }
    }

    // The send queue as a model that's updated in place, so its rows keep
    // their delegates (and their animations) as progress comes in. Items
    // whose transfer already has a row under Transfers are left out: one
    // row per file.
    ListModel { id: sendQueueModel }
    property int sendQueueWaiting: 0

    function syncSendQueue() {
        let items = []
        try {
            items = TransferList.sendQueue && TransferList.sendQueue.length > 0
                ? JSON.parse(TransferList.sendQueue) : []
        } catch (e) {
            items = []
        }
        const rows = items
            .filter(item => !(item.status === "sending" && item.live))
            .map(item => ({
                queueId: String(item.id || ""),
                kind: String(item.kind || ""),
                icon: String(item.icon || ""),
                title: String(item.title || ""),
                status: String(item.status || "waiting"),
                reason: String(item.reason || ""),
                deviceName: String(item.deviceName || ""),
                overBluetooth: item.overBluetooth === true,
                totalBytes: Number(item.totalBytes || 0),
                progress: Number(item.progress || 0)
            }))
        const ids = rows.map(row => row.queueId)
        for (let r = sendQueueModel.count - 1; r >= 0; r--) {
            if (ids.indexOf(sendQueueModel.get(r).queueId) < 0)
                sendQueueModel.remove(r)
        }
        for (let i = 0; i < rows.length; i++) {
            let at = -1
            for (let r = i; r < sendQueueModel.count; r++) {
                if (sendQueueModel.get(r).queueId === rows[i].queueId) { at = r; break }
            }
            if (at < 0) {
                sendQueueModel.insert(i, rows[i])
            } else {
                if (at !== i) sendQueueModel.move(at, i, 1)
                sendQueueModel.set(i, rows[i])
            }
        }
        sendQueueWaiting = rows.filter(row => row.status === "waiting" || row.status === "sending").length
    }

    Connections {
        target: TransferList
        function onSendQueueChanged() { page.syncSendQueue() }
    }
    Component.onCompleted: syncSendQueue()

    function formatQueueSize(bytes) {
        if (!bytes || bytes <= 0) return ""
        if (bytes < 1024) return qsTr("%1 B").arg(Math.round(bytes))
        const units = [qsTr("%1 KB"), qsTr("%1 MB"), qsTr("%1 GB"), qsTr("%1 TB")]
        let value = bytes / 1024
        let unit = 0
        while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++ }
        return units[unit].arg(value < 10 ? Qt.locale().toString(value, "f", 1) : Math.round(value))
    }

    // Every file and folder picker here opens through this (#1328).
    readonly property PickerOpener pickers: PickerOpener {}

    FileDialog {
        id: localsendFilePicker
        property string targetDeviceId: ""
        title: qsTr("Send files via LocalSend")
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            if (targetDeviceId.length > 0 && selectedFiles.length > 0)
                TransferList.send(targetDeviceId, selectedFiles.map(url => url.toString()))
        }
    }

    visible: active
    readonly property bool resizing: Window.window && Window.window.resizing ? true : false
    // The pointer moving over Home wakes the Try Hive sample comb (hiveInvite).
    // Only a real move: a frame redrawn under a still pointer doesn't count.
    HoverHandler {
        enabled: hiveInvite.visible
        property point last
        onPointChanged: {
            const at = point.scenePosition
            if (Math.abs(at.x - last.x) + Math.abs(at.y - last.y) >= 1) {
                last = at
                hiveSampleAwake.restart()
            }
        }
    }

    onCurrentChanged: {
        if (current >= DeviceList.count) current = 0
        if (AppController.currentDevice !== current)
            AppController.currentDevice = current
    }
    onCurrentDeviceIdChanged: AppController.watchHomeSummary(visible ? currentDeviceId : "")
    onVisibleChanged: AppController.watchHomeSummary(visible ? currentDeviceId : "")
    Component.onDestruction: {
        AppController.watchHomeSummary("")
    }
    Connections {
        target: DeviceList
        function onCountChanged() {
            if (page.current >= DeviceList.count)
                page.current = Math.max(0, DeviceList.count - 1)
        }
    }

    function relativeTime(unixSeconds) {
        if (!unixSeconds)
            return qsTr("never")
        const minutes = Math.round((Date.now() / 1000 - unixSeconds) / 60)
        if (minutes < 1) return qsTr("just now")
        if (minutes < 60) return qsTr("%n min ago", "", minutes)
        const hours = Math.round(minutes / 60)
        if (hours < 24) return qsTr("%n h ago", "", hours)
        return new Date(unixSeconds * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat)
    }

    function formatChargeEta(minutes) {
        if (!minutes || minutes <= 0)
            return ""
        if (minutes < 60)
            return qsTr("~%1 min to full").arg(minutes)
        const h = Math.floor(minutes / 60)
        const m = minutes % 60
        return m > 0 ? qsTr("~%1h %2m to full").arg(h).arg(m) : qsTr("~%1h to full").arg(h)
    }

    ScrollRail { flick: homeFlick }
    Flickable {
        id: homeFlick
        anchors.fill: parent
        contentHeight: column.height + Theme.contentPadding * 2
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: column
            readonly property real maxContentWidth: 1680
            width: Math.min(parent.width - Theme.contentPadding * 2, maxContentWidth)
            x: Math.round((parent.width - width) / 2)
            y: Theme.contentPadding
            spacing: Theme.gutter

            // Gentle "What's new" banner for returning or upgraded users.
            Card {
                id: whatsNewCard
                width: column.width
                visible: Preferences.walkthroughCompleted && !Preferences.whatsNewDismissed && !page.editing
                padding: 16
                Item {
                    width: parent.width
                    height: Math.max(whatsNewTextCol.implicitHeight, whatsNewBtnRow.implicitHeight)
                    Column {
                        id: whatsNewTextCol
                        anchors.left: parent.left
                        anchors.right: whatsNewBtnRow.left
                        anchors.rightMargin: 16
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 4
                        Txt {
                            width: parent.width
                            role: "title"
                            text: qsTr("New: Features guide")
                            wrapMode: Text.WordWrap
                        }
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            text: qsTr("See what each feature needs and where to find it.")
                            wrapMode: Text.WordWrap
                        }
                    }
                    Row {
                        id: whatsNewBtnRow
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 8
                        Button {
                            variant: "text"
                            size: "sm"
                            text: qsTr("Dismiss")
                            onClicked: Preferences.whatsNewDismissed = true
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.book
                            text: qsTr("Open features guide")
                            onClicked: {
                                Preferences.whatsNewDismissed = true
                                AppController.currentPage = "guide"
                            }
                        }
                    }
                }
            }

            // A one-time invitation to try Hive, after the What's new card.
            Card {
                id: hiveInvite
                width: column.width
                visible: Preferences.walkthroughCompleted && Preferences.whatsNewDismissed
                         && !Preferences.hiveInviteDismissed && !Theme.hive && !page.editing
                padding: 14
                // The sample comb plays for a while after the card shows, the
                // window comes to the front or the pointer moves over Home, then
                // holds its frame: an idle Home doesn't redraw 30 times a second.
                readonly property bool windowActive: page.Window.window !== null && page.Window.window.active
                onVisibleChanged: if (visible) hiveSampleAwake.restart()
                Component.onCompleted: if (visible) hiveSampleAwake.restart()
                onWindowActiveChanged: if (windowActive) hiveSampleAwake.restart()
                Timer {
                    id: hiveSampleAwake
                    objectName: "hiveSampleAwake"
                    interval: 10000
                }
                Item {
                    width: parent.width
                    height: Math.max(hiveSample.height, hiveInviteText.implicitHeight, hiveInviteButtons.implicitHeight)

                    // A small window onto the comb, in Hive's own colors.
                    Rectangle {
                        id: hiveSample
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: 56; height: 56
                        radius: 14
                        color: Theme.dark ? "#121214" : "#FFF8F3"
                        border.width: 1
                        border.color: Theme.dark ? Qt.rgba(1.0, 0.73, 0.37, 0.24) : Qt.rgba(0.54, 0.32, 0.0, 0.20)
                        HiveBackdrop {
                            objectName: "hiveSampleComb"
                            anchors.fill: parent
                            corner: parent.radius
                            growIn: false
                            animate: !Theme.reduceMotion && !AppController.powerSaver
                            paused: !hiveSampleAwake.running || !hiveInvite.windowActive || Theme.softwareRendering
                            cell: 9
                            lineColor: Theme.dark ? Qt.rgba(1.0, 0.73, 0.37, 0.28) : Qt.rgba(0.54, 0.32, 0.0, 0.16)
                            glowColor: Theme.dark ? Qt.rgba(1.0, 0.62, 0.18, 0.70) : Qt.rgba(1.0, 0.72, 0.37, 0.75)
                            origin: Qt.point(width / 2, height / 2)
                        }
                        PathIcon {
                            anchors.centerIn: parent
                            size: 22
                            path: Icons.mark
                            largePath: Icons.markLarge
                            color: Theme.brandMark
                        }
                    }
                    Column {
                        id: hiveInviteText
                        anchors.left: hiveSample.right
                        anchors.leftMargin: 14
                        anchors.right: hiveInviteButtons.left
                        anchors.rightMargin: 16
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 4
                        Txt {
                            width: parent.width
                            role: "title"
                            text: qsTr("Try Hive, the new theme")
                            wrapMode: Text.WordWrap
                        }
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            text: qsTr("Honey on charcoal or warm wax, with a living honeycomb behind the app. Change it any time in Settings › Appearance.")
                            wrapMode: Text.WordWrap
                        }
                    }
                    Row {
                        id: hiveInviteButtons
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 8
                        Button {
                            variant: "text"
                            size: "sm"
                            text: qsTr("Not now")
                            onClicked: Preferences.hiveInviteDismissed = true
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.sparkle
                            text: qsTr("Try Hive")
                            onClicked: {
                                Preferences.hiveInviteDismissed = true
                                Preferences.theme = "hive"
                            }
                        }
                    }
                }
            }

            // Card shown when no phone is paired yet (for example after skipping first-run setup).
            Card {
                width: column.width
                visible: DeviceList.count === 0
                padding: 20
                Item {
                    width: parent.width
                    height: Math.max(noDeviceTextCol.implicitHeight, noDeviceBtnRow.implicitHeight)
                    Column {
                        id: noDeviceTextCol
                        anchors.left: parent.left
                        anchors.right: noDeviceBtnRow.left
                        anchors.rightMargin: 16
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 4
                        Txt {
                            width: parent.width
                            role: "title"
                            text: qsTr("No phone paired yet")
                            wrapMode: Text.WordWrap
                        }
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            text: qsTr("Pair your Android phone over Wi-Fi or USB.")
                            wrapMode: Text.WordWrap
                        }
                    }
                    Row {
                        id: noDeviceBtnRow
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 8
                        Button {
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.book
                            text: qsTr("Features guide")
                            onClicked: AppController.currentPage = "guide"
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.compass
                            text: qsTr("Setup walkthrough")
                            onClicked: Preferences.restartWalkthrough()
                        }
                        Button {
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTr("Pair a phone")
                            onClicked: page.pairRequested()
                        }
                    }
                }
            }

            // Device switcher (only when no shell-wide device bar is shown).
            Row {
                spacing: 8
                visible: !page.externalDeviceBar && DeviceList.count > 1
                Repeater {
                    model: DeviceList
                    delegate: Chip {
                        required property int index
                        required property string name
                        required property string kind
                        interactive: true
                        text: name
                        iconPath: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                        selected: index === page.current
                        onClicked: page.current = index
                    }
                }
            }

            // Keep role bindings on cheap loaders; only the selected row owns a grid.
            Repeater {
                model: DeviceList
                delegate: Loader {
                    id: deviceRow
                    required property int index
                    required property string deviceId
                    required property string name
                    required property string rawName
                    required property bool hasNickname
                    required property string kind
                    required property string osVersion
                    required property string model
                    required property bool online
                    required property string path
                    required property int rttMs
                    required property int battery
                    required property bool charging
                    required property string batteryPlugged
                    required property int batteryFullIn
                    required property int batteryUnplugAt
                    required property int batteryPlugInAt
                    required property int cellBars
                    required property string cellType
                    required property int wifiBars
                    required property string power
                    required property real lastSeen
                    required property real pairedAt
                    required property string accent
                    required property string screen
                    required property bool reconnect
                    required property string proximity
                    required property string proximityReason
                    required property bool notifyHeldAway
                    required property string os
                    active: index === page.current
                    visible: active
                    width: column.width
                    sourceComponent: page.isPc(kind, os) ? pcPage : phonePage
                    Component {
                        id: phonePage
                        DeviceHome {
                            deviceId: deviceRow.deviceId
                            name: deviceRow.name
                            rawName: deviceRow.rawName
                            hasNickname: deviceRow.hasNickname
                            kind: deviceRow.kind
                            osVersion: deviceRow.osVersion
                            model: deviceRow.model
                            online: deviceRow.online
                            path: deviceRow.path
                            rttMs: deviceRow.rttMs
                            battery: deviceRow.battery
                            charging: deviceRow.charging
                            batteryPlugged: deviceRow.batteryPlugged
                            batteryFullIn: deviceRow.batteryFullIn
                            batteryUnplugAt: deviceRow.batteryUnplugAt
                            batteryPlugInAt: deviceRow.batteryPlugInAt
                            cellBars: deviceRow.cellBars
                            cellType: deviceRow.cellType
                            wifiBars: deviceRow.wifiBars
                            power: deviceRow.power
                            lastSeen: deviceRow.lastSeen
                            pairedAt: deviceRow.pairedAt
                            accent: deviceRow.accent
                            screen: deviceRow.screen
                            reconnect: deviceRow.reconnect
                            proximity: deviceRow.proximity
                            proximityReason: deviceRow.proximityReason
                            notifyHeldAway: deviceRow.notifyHeldAway
                        }
                    }
                    Component {
                        id: pcPage
                        PcHome {
                            deviceId: deviceRow.deviceId
                            name: deviceRow.name
                            kind: deviceRow.kind
                            os: deviceRow.os
                            online: deviceRow.online
                            path: deviceRow.path
                            rttMs: deviceRow.rttMs
                            battery: deviceRow.battery
                            charging: deviceRow.charging
                            lastSeen: deviceRow.lastSeen
                            reconnect: deviceRow.reconnect
                        }
                    }
                }
            }

            Card {
                width: column.width
                visible: DeviceList.count === 0 && TransferList.count > 0
                Column {
                    width: parent.width
                    spacing: 8
                    Item {
                        width: parent.width
                        height: Math.max(standaloneTransfersHeader.height, standaloneClearTransfers.height)
                        Txt {
                            id: standaloneTransfersHeader
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            role: "label"
                            muted: true
                            text: qsTr("Transfers")
                        }
                        Button {
                            id: standaloneClearTransfers
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            visible: TransferList.count > TransferList.active
                            variant: "text"
                            size: "sm"
                            text: qsTr("Clear finished")
                            onClicked: TransferList.clearFinished()
                        }
                    }
                    Column {
                        id: standaloneTransferList
                        width: parent.width
                        Repeater {
                            model: TransferList
                            delegate: TransferItem { width: standaloneTransferList.width }
                        }
                    }
                }
            }

            LocalSendCard {
                width: column.width
                visible: DeviceList.count === 0 && AppController.localsendEnabled && page.localsendPeers.length > 0
            }
        }
    }

    // Files dragged onto the page are sent to the device on screen.
    // Holding Shift while dropping a single document hands it off so it opens
    // with the default app upon arrival.
    DropArea {
        id: drop
        anchors.fill: parent
        // Not while Home is arranged: a file dropped then does nothing.
        enabled: page.currentCanReceive && !page.editing
        onEntered: (drag) => drag.accepted = drag.hasUrls
        onDropped: (drag) => {
            if (drag.hasUrls) {
                const urls = drag.urls.map(url => url.toString())
                if ((drag.modifiers & Qt.ShiftModifier) && urls.length === 1)
                    TransferList.sendHandoff(page.currentDeviceId, urls)
                else
                    TransferList.send(page.currentDeviceId, urls)
                drag.accept(Qt.CopyAction)
            }
        }
    }
    Rectangle {
        anchors.fill: parent
        anchors.margins: Theme.contentPadding / 2
        radius: Theme.radiusXl
        visible: opacity > 0
        opacity: drop.containsDrag ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        color: Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.92)
        border.width: 2
        border.color: Theme.primary
        Column {
            anchors.centerIn: parent
            spacing: 8
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: 40
                name: Icons.send
                stroke: 1.6
                color: Theme.primaryContainerContent
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "headline"
                color: Theme.primaryContainerContent
                text: qsTr("Drop to send to %1").arg(page.currentDeviceName)
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "bodySmall"
                color: Theme.primaryContainerContent
                opacity: 0.85
                text: qsTr("Hold Shift while dropping a document to open it on arrival")
            }
        }
    }

    component DeviceHome: Column {
        id: home
        required property string deviceId
        required property string name
        required property string rawName
        required property bool hasNickname
        required property string kind
        required property string osVersion
        required property string model
        required property bool online
        required property string path
        required property int rttMs
        required property int battery
        required property bool charging
        required property string batteryPlugged
        required property int batteryFullIn
        required property int batteryUnplugAt
        required property int batteryPlugInAt
        required property int cellBars
        required property string cellType
        required property int wifiBars
        required property string power
        required property real lastSeen
        required property real pairedAt
        required property string accent
        required property string screen
        required property bool reconnect
        // What the phone says about being near this PC (#862).
        required property string proximity
        required property string proximityReason
        required property bool notifyHeldAway

        // Dropped files go to the device on screen (and Messages shows it).
        // Kept while the page is hidden.
        Binding { target: page; property: "currentDeviceId"; value: home.deviceId; when: home.visible; restoreMode: Binding.RestoreNone }
        Binding { target: page; property: "currentDeviceName"; value: home.name; when: home.visible; restoreMode: Binding.RestoreNone }
        Binding {
            target: page
            property: "currentCanReceive"
            value: home.feature("files.send").state === "available"
                   || (!home.online
                       && home.feature("files.send").state !== "locked"
                       && home.feature("files.send").state !== "unsupported")
            when: home.visible
        }

        // Re-read capabilities whenever any matrix changes.
        function feature(id) {
            return AppController.capsRevision >= 0 ? AppController.featureState(deviceId, id) : ({})
        }
        readonly property var screenData: {
            if (!home.screen || home.screen.length === 0)
                return null
            try {
                return JSON.parse(home.screen)
            } catch (e) {
                return null
            }
        }
        readonly property var summaryData: {
            if (AppController.homeSummaryRevision < 0)
                return ({})
            const raw = AppController.homeSummary(home.deviceId)
            if (!raw || raw.length === 0)
                return ({})
            try {
                return JSON.parse(raw)
            } catch (e) {
                return ({})
            }
        }
        readonly property bool canAnimateHero: !Theme.reduceMotion && !page.resizing && home.visible && page.visible
                                               && Qt.application.state === Qt.ApplicationActive
        readonly property bool ringing: AppController.ringingDevices.includes(home.deviceId)
        // Which player Now playing shows, in the phone card or in its own card
        // (shared with the tray flyout).
        readonly property NowPlayingSelection media: NowPlayingSelection {
            phoneDevice: home.deviceId
        }

        // How the phone is connected, for the phone card's chip and its one-row size.
        function linkIcon() {
            return !home.online ? Icons.unlink
                : home.path === "usb" || home.path === "usbnet" ? Icons.usb
                : home.path === "bluetooth" ? Icons.bluetooth
                : home.path === "relay" ? Icons.globe
                : Icons.wifi
        }
        function linkText() {
            return home.online
                ? (home.path === "relay"
                   ? (home.rttMs >= 1 ? qsTr("Away · %1 ms").arg(home.rttMs) : qsTr("Away"))
                   : home.path === "bluetooth" ? qsTr("Bluetooth: notifications, texts and calls")
                   : home.path === "usbnet"
                     ? (home.rttMs >= 1 ? qsTr("USB network · %1 ms").arg(home.rttMs) : qsTr("USB network"))
                   : (home.path === "usb"
                      ? (home.rttMs >= 1 ? qsTr("USB · %1 ms").arg(home.rttMs) : qsTr("USB"))
                      : (home.wifiBars >= 0
                         ? (home.rttMs >= 1 ? qsTr("Wi‑Fi · %1 ms").arg(home.rttMs) : qsTr("Wi‑Fi"))
                         // A direct link while the phone isn't on Wi-Fi but has mobile
                         // data: the PC is on the phone's hotspot (#1351).
                         : (home.cellBars >= 0
                            ? qsTr("Hotspot") + (home.rttMs >= 1 ? qsTr(" · %1 ms").arg(home.rttMs) : "")
                            : (home.rttMs >= 1 ? qsTr("Wi‑Fi · %1 ms").arg(home.rttMs) : qsTr("Wi‑Fi"))))))
                : !home.reconnect ? qsTr("Not reconnecting")
                : (home.lastSeen > 0 ? qsTr("Offline · %1").arg(page.relativeTime(home.lastSeen))
                                     : qsTr("Offline"))
        }
        function batteryText() {
            if (home.battery < 0)
                return ""
            if (!home.charging)
                return qsTr("%1%").arg(home.battery)
            const eta = page.formatChargeEta(home.batteryFullIn)
            return eta.length > 0 ? Theme.formatArgs(qsTr("%1% · %2"), [home.battery, eta]) : qsTr("%1% · charging").arg(home.battery)
        }

        spacing: Theme.gutter

        // How the user arranged this phone's Home (#476).
        HomeLayoutController {
            id: arrange
            deviceId: home.deviceId
            deviceName: home.name
            deviceKind: home.kind
            onToast: (message, undo) => page.showHomeToast(arrange, message, undo)
            onMenuRequested: (cardId, source, x, y, fromKeyboard) => page.openCardMenu(arrange, cardId, source, x, y, fromKeyboard)
            onChooseRequested: (cardId) => chooseSheet.openFor(arrange, cardId)
            onGalleryRequested: gallerySheet.openFor(arrange, grid)
        }
        Binding { target: page; property: "arrange"; value: arrange; when: home.visible; restoreMode: Binding.RestoreNone }
        Binding { target: page; property: "arrangeGrid"; value: grid; when: home.visible; restoreMode: Binding.RestoreNone }
        // Another phone's page, or another page: arranging this one ends.
        onVisibleChanged: if (!visible) arrange.finishEditing()
        Component.onDestruction: arrange.finishEditing()

        FileDialog {
            id: filePicker
            title: qsTr("Send to %1").arg(home.name)
            fileMode: FileDialog.OpenFiles
            onAccepted: TransferList.send(home.deviceId, selectedFiles.map(url => url.toString()))
        }
        // The same, drawn by Qt, for when the system's picker doesn't show (#1328).
        FileDialog {
            id: filePickerQt
            title: filePicker.title
            fileMode: FileDialog.OpenFiles
            options: FileDialog.DontUseNativeDialog
            onAccepted: TransferList.send(home.deviceId, selectedFiles.map(url => url.toString()))
        }
        FileDialog {
            id: handoffFilePicker
            title: qsTr("Hand off & open on %1").arg(home.name)
            fileMode: FileDialog.OpenFile
            onAccepted: TransferList.sendHandoff(home.deviceId, [selectedFile.toString()])
        }
        Connections {
            target: AppController
            enabled: home.visible
            function onFilePickerRequested() {
                home.pickFiles()
            }
            function onHandoffFilePickerRequested() {
                page.pickers.open(handoffFilePicker, "handoff", null)
            }
        }
        FolderDialog {
            id: folderPicker
            title: qsTr("Send a folder to %1").arg(home.name)
            onAccepted: TransferList.send(home.deviceId, [selectedFolder.toString()])
        }
        FolderDialog {
            id: folderPickerQt
            title: folderPicker.title
            options: FolderDialog.DontUseNativeDialog
            onAccepted: TransferList.send(home.deviceId, [selectedFolder.toString()])
        }
        // Send files and Send a folder: never a click that does nothing (#1328).
        function pickFiles() { page.pickers.open(filePicker, "send_files", filePickerQt) }
        function pickFolder() { page.pickers.open(folderPicker, "send_folder", folderPickerQt) }

        // ---- The webcam: start it, stop it and switch its source here (#1351) ----
        // Settings › Camera stays the full place; this is the quick one.
        // It streams from here: this phone's camera or screen, or a window
        // or video file on this PC, which belongs to no phone.
        readonly property bool webcamOn: (Webcam.phase === "streaming" || Webcam.phase === "asking")
            && (Webcam.activeDevice === home.deviceId || Webcam.activeSource === "pc_window" || Webcam.activeSource === "file")
        function webcamUsesPhone(source) { return source === "camera" || source === "screen" }
        function webcamSourceLabel(source) {
            switch (source) {
            case "screen": return qsTr("Phone screen")
            case "pc_window": return Webcam.pcWindowTitle.length > 0 ? qsTr("Window: %1").arg(Webcam.pcWindowTitle)
                                                                      : qsTr("A window on this PC")
            case "file": return Webcam.videoFileName.length > 0 ? qsTr("Video: %1").arg(Webcam.videoFileName)
                                                                : qsTr("A video file")
            default: return qsTr("Phone camera")
            }
        }
        // Streams `source`, switching from what streams now; a phone's source
        // comes from this phone. A window or file just picked while its kind
        // streams has already restarted with it.
        function useWebcamSource(source) {
            const phone = webcamUsesPhone(source)
            if (webcamOn && Webcam.activeSource === source && (!phone || Webcam.activeDevice === home.deviceId))
                return
            if (phone)
                Webcam.selectPhone(home.deviceId)
            Webcam.selectSource(source)
            Webcam.start(phone ? home.deviceId : "")
        }
        // Whether `source` can start from this phone's Home: its screen when
        // this phone can share it as a webcam, a window or file once one is picked.
        function webcamReady(source) {
            switch (source) {
            case "camera": return true
            case "screen": return home.feature("camera.webcam_screen").state === "available"
            case "pc_window": return Webcam.pcWindowId.length > 0
            case "file": return Webcam.videoFile.length > 0
            }
            return false
        }
        // What the tile starts: the source chosen last, or this phone's camera
        // when that can't start from here.
        function webcamNext() { return webcamReady(Webcam.source) ? Webcam.source : "camera" }
        function startWebcam() {
            if (webcamReady(Webcam.source)) {
                useWebcamSource(Webcam.source)
                return
            }
            // This phone's camera, the source chosen in Settings kept as it is.
            Webcam.selectPhone(home.deviceId)
            Webcam.start(home.deviceId)
        }
        function webcamEntries(withMore) {
            const on = webcamOn ? Webcam.activeSource : ""
            const out = [{ key: "source:camera", label: qsTr("Phone camera"), icon: Icons.camera, checked: on === "camera" }]
            // This phone's screen: Webcam.phoneScreenSupported is for the phone Settings picked.
            if (home.feature("camera.webcam_screen").state === "available")
                out.push({ key: "source:screen", label: qsTr("Phone screen"), icon: Icons.phone, checked: on === "screen" })
            if (Webcam.pcWindowSupported)
                out.push({ key: "windows", label: on === "pc_window" ? webcamSourceLabel("pc_window") : qsTr("A window on this PC…"),
                           icon: Icons.window, checked: on === "pc_window" })
            if (Webcam.videoFileSupported) {
                if (Webcam.videoFileName.length > 0)
                    out.push({ key: "source:file", label: webcamSourceLabel("file"), icon: Icons.video, checked: on === "file" })
                out.push({ key: "chooseVideo", label: qsTr("Choose a video file…"), icon: Icons.file })
            }
            out.push({ separator: true })
            if (withMore && !(webcamOn && !webcamUsesPhone(Webcam.activeSource)))
                out.push({ key: "window", label: qsTr("Open in a window"), icon: Icons.popOut })
            out.push({ key: "settings", label: qsTr("Webcam settings"), icon: Icons.settings })
            return out
        }
        function webcamWindowEntries() {
            let list = []
            try { list = JSON.parse(Webcam.pcWindows) } catch (e) { list = [] }
            if (!Array.isArray(list) || list.length === 0)
                return [{ key: "none", label: qsTr("No open windows found"), enabled: false }]
            const on = webcamOn && Webcam.activeSource === "pc_window"
            return list.map(w => ({ key: "window:" + w.id, label: w.title, icon: Icons.window,
                                    checked: on && w.id === Webcam.pcWindowId }))
        }
        // Opens the source menu at (x, y) in `source`; `withMore` adds Open
        // in a window. The window list is read again for the window entry.
        // Opened from the keyboard (`fromKeyboard`: the button had Tab's focus),
        // the first entry takes focus, and it goes back to the button when the
        // menu closes.
        function openWebcamMenu(source, x, y, withMore, fromKeyboard) {
            if (Webcam.pcWindowSupported)
                Webcam.refreshPcWindows()
            webcamMenu.home = home
            webcamMenu.from = source
            webcamMenu.at = Qt.point(x, y)
            webcamMenu.fromKeyboard = fromKeyboard === true
            webcamMenu.openAt(source, x, y, webcamEntries(withMore), webcamMenu.fromKeyboard)
        }
        function pickWebcam(key) {
            if (key.indexOf("source:") === 0) {
                useWebcamSource(key.slice(7))
            } else if (key === "windows") {
                const from = webcamMenu.from
                const at = webcamMenu.at
                Qt.callLater(() => webcamMenu.openAt(from, at.x, at.y, home.webcamWindowEntries(), webcamMenu.fromKeyboard))
            } else if (key.indexOf("window:") === 0) {
                const id = key.slice(7)
                let list = []
                try { list = JSON.parse(Webcam.pcWindows) } catch (e) { list = [] }
                const picked = Array.isArray(list) ? list.find(w => w.id === id) : undefined
                Webcam.selectPcWindow(id, picked ? picked.title : "")
                useWebcamSource("pc_window")
            } else if (key === "chooseVideo") {
                page.pickers.open(webcamVideoPicker, "webcam_video", null)
            } else if (key === "window") {
                Webcam.openWindow(home.deviceId)
            } else if (key === "settings") {
                AppController.triggerHighlight("settings:camera")
            }
        }
        FileDialog {
            id: webcamVideoPicker
            title: qsTr("Choose a video file")
            fileMode: FileDialog.OpenFile
            nameFilters: [
                qsTr("Videos (*.mp4 *.m4v *.mov *.mkv *.webm *.avi *.wmv)"),
                qsTr("All files (*)")
            ]
            onAccepted: {
                Webcam.chooseVideoFile(selectedFile.toString())
                home.useWebcamSource("file")
            }
        }

        // ---- Arranging ----
        HomeEditBar {
            width: parent.width
            visible: arrange.editing
            controller: arrange
            otherPhones: DeviceList.revision >= 0 && DeviceList.count >= 0 ? page.phoneIds().filter(id => id !== home.deviceId) : []
            onAddRequested: gallerySheet.openFor(arrange, grid)
        }

        // The call on the phone, while there is one.
        Binding { target: PhoneCall; property: "device"; value: home.deviceId; when: home.visible; restoreMode: Binding.RestoreNone }

        // ---- The cards ----
        HomeGrid {
            id: grid
            width: parent.width
            height: implicitHeight
            controller: arrange
            allowMotion: home.visible && page.visible && !page.resizing
            scroller: homeFlick

            // ---- Live cards ----
            // There only while something is going on: the call, the webcam,
            // what waits to send and the transfers. They start at the top,
            // across every column, as they were before Home could be
            // arranged, and move and resize like the other cards. In
            // Customize they show faded, with what they're for, so they can
            // be placed.

            // The call in progress on the phone.
            HomeCardFrame {
                id: callFrame
                cardId: "call"
                controller: arrange
                ownHeader: true
                available: PhoneCall.active && PhoneCall.device === home.deviceId
                restingNote: qsTr("Shows during a call")
                CallCard {
                    width: parent.width
                    height: visible ? implicitHeight : 0
                    visible: callFrame.available
                    bare: true
                    padding: 0
                }
            }

            // The phone as this PC's webcam.
            HomeCardFrame {
                id: webcamFrame
                cardId: "webcam"
                controller: arrange
                ownHeader: true
                readonly property bool isThisPhone: home.webcamOn
                available: isThisPhone
                restingNote: qsTr("Shows while the phone is this PC's webcam")
                // Scrolled out of sight, or Small, it asks for no pictures.
                readonly property bool inView: {
                    const top = column.y + home.y + grid.y + webcamFrame.y - homeFlick.contentY
                    return top + webcamFrame.height > 0 && top < homeFlick.height
                }
                readonly property bool previewWanted: isThisPhone && size !== "s" && visible && home.visible && inView
                    && webcamFrame.Window.window !== null && webcamFrame.Window.window.visible
                    && webcamFrame.Window.window.visibility !== Window.Minimized
                property bool asked: false
                function requestPreview(wanted) {
                    if (asked === wanted) return
                    asked = wanted
                    Webcam.setPreviewVisible("home", wanted)
                }
                onPreviewWantedChanged: requestPreview(previewWanted)
                Component.onCompleted: requestPreview(previewWanted)
                Component.onDestruction: requestPreview(false)
                Column {
                    width: parent.width
                    height: visible ? implicitHeight : 0
                    visible: webcamFrame.available
                    spacing: 10
                    Item {
                        width: parent.width
                        height: Math.max(webcamHeaderLeft.height, webcamStopBtn.height)
                        Row {
                            id: webcamHeaderLeft
                            anchors.left: parent.left
                            anchors.right: webcamWindowBtn.left
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 8
                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                size: Theme.iconLg
                                name: Icons.video
                                color: Theme.primary
                            }
                            Column {
                                width: parent.width - 32
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 1
                                Txt {
                                    width: parent.width
                                    text: qsTr("Webcam")
                                    role: "label"
                                    elide: Text.ElideRight
                                }
                                Txt {
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: Webcam.statusText.length > 0
                                          ? Webcam.statusText
                                          : qsTr("Streaming from %1").arg(home.name)
                                }
                            }
                        }
                        // The same picture in a window of its own (Discussion 941):
                        // the window is a phone's, so not for a window or video file.
                        IconButton {
                            id: webcamWindowBtn
                            anchors.right: webcamStopBtn.left
                            anchors.rightMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            visible: home.webcamUsesPhone(Webcam.activeSource)
                            width: visible ? implicitWidth : 0
                            iconPath: Icons.popOut
                            label: qsTr("Open in a window")
                            onClicked: Webcam.openWindow(home.deviceId)
                        }
                        Button {
                            id: webcamStopBtn
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.close
                            text: qsTr("Stop")
                            onClicked: Webcam.stop()
                        }
                    }
                    Rectangle {
                        visible: webcamFrame.size !== "s"
                        width: parent.width
                        height: Math.round(width * 9 / 16)
                        radius: Theme.radiusMd
                        color: "#121318"
                        border.width: 1
                        border.color: Theme.outlineVariant
                        clip: true
                        VideoView {
                            anchors.fill: parent
                            stream: "webcam"
                        }
                    }
                    Flow {
                        width: parent.width
                        spacing: 6
                        // What streams: switched here without going to Settings (#1351).
                        Button {
                            id: webcamSourceBtn
                            objectName: "webcamSourceButton"
                            variant: "outline"
                            size: "sm"
                            iconPath: Icons.switchCamera
                            text: home.webcamSourceLabel(Webcam.activeSource)
                            Accessible.description: qsTr("Webcam source")
                            onClicked: home.openWebcamMenu(webcamSourceBtn, 0, webcamSourceBtn.height + 4, false,
                                                           Theme.focusVisible(webcamSourceBtn))
                        }
                        Segmented {
                            visible: Webcam.activeSource === "camera"
                            options: [
                                { value: "back", label: qsTr("Back") },
                                { value: "front", label: qsTr("Front") }
                            ]
                            value: Webcam.camera
                            onPicked: (v) => Webcam.setCamera(v)
                        }
                        Segmented {
                            // 4K only when the phone's camera in use can stream it, or for non-camera sources.
                            options: [
                                { value: "720", label: "720p" },
                                { value: "1080", label: "1080p" }
                            ].concat(Webcam.uhd || Webcam.activeSource !== "camera" ? [{ value: "2160", label: "4K" }] : [])
                            value: String(Webcam.height)
                            onPicked: (v) => Webcam.setResolution(Number(v))
                        }
                        Button {
                            variant: Webcam.mirror ? "tonal" : "outline"
                            size: "sm"
                            iconPath: Icons.mirror
                            text: qsTr("Mirror")
                            onClicked: Webcam.setMirrorImage(!Webcam.mirror)
                        }
                    }
                }
            }

            // What waits to go out, and what's going now.
            HomeCardFrame {
                id: sendQueueFrame
                cardId: "sendQueue"
                controller: arrange
                available: sendQueueModel.count > 0
                restingNote: qsTr("Shows while something waits to send")
                // How many rows show at this size (-1: all of them).
                readonly property int limit: arrange.countFor("sendQueue", size)
                title: page.sendQueueWaiting > 0
                       ? qsTr("Waiting to send · %1").arg(page.sendQueueWaiting)
                       : qsTr("Waiting to send")
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: TransferList.hasFailedOrExpiredQueue
                        variant: "text"
                        size: "sm"
                        text: qsTr("Clear")
                        onClicked: TransferList.clearFinishedQueue()
                    },
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: TransferList.waitingCount > 0
                        variant: "text"
                        size: "sm"
                        text: qsTr("Cancel all")
                        onClicked: TransferList.cancelAllQueued("")
                    }
                ]
                Column {
                    width: parent.width
                    spacing: 4
                    Column {
                        id: sendQueueList
                        width: parent.width
                        move: Transition {
                            enabled: !Theme.reduceMotion && !page.resizing
                            NumberAnimation { properties: "y"; duration: 180; easing.type: Easing.OutCubic }
                        }
                        add: Transition {
                            enabled: !Theme.reduceMotion && !page.resizing
                            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 180; easing.type: Easing.OutCubic }
                        }
                        Repeater {
                            model: sendQueueModel
                            delegate: Item {
                                id: queueRow
                                required property var model
                                required property int index
                                width: sendQueueList.width
                                visible: sendQueueFrame.limit < 0 || index < sendQueueFrame.limit
                                implicitHeight: queueItemCol.height + 18

                                readonly property string itemStatus: queueRow.model.status || "waiting"
                                readonly property bool isFailedOrExpired: itemStatus === "failed" || itemStatus === "expired"
                                readonly property real totalBytes: Number(queueRow.model.totalBytes || 0)
                                readonly property real progress: Number(queueRow.model.progress || 0)

                                Row {
                                    id: queueRowInner
                                    anchors.left: parent.left
                                    anchors.leftMargin: 4
                                    y: 9
                                    width: parent.width - 8
                                    spacing: 12

                                    Rectangle {
                                        width: 32; height: 32
                                        anchors.verticalCenter: parent.verticalCenter
                                        radius: Theme.graphite ? Theme.radiusSm : 16
                                        color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                                        border.width: Theme.graphite ? 1 : 0
                                        border.color: Theme.outlineVariant
                                        Icon {
                                            anchors.centerIn: parent
                                            size: 20
                                            name: queueRow.model.icon === "folder" ? Icons.folder
                                                : queueRow.model.icon === "clipboard" ? Icons.clipboard
                                                : queueRow.model.icon === "link" ? Icons.globe
                                                : queueRow.model.icon === "task" ? Icons.bolt
                                                : queueRow.model.icon === "camera" ? Icons.camera
                                                : Icons.send
                                            color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                                        }
                                    }

                                    Column {
                                        id: queueItemCol
                                        width: Math.max(80, queueRowInner.width - 32 - queueItemActions.width - queueRowInner.spacing * 2)
                                        anchors.verticalCenter: parent.verticalCenter
                                        spacing: 4
                                        Txt {
                                            width: parent.width
                                            role: "title"
                                            size: 14
                                            elide: (queueRow.model.kind === "link"
                                                    || queueRow.model.icon === "link"
                                                    || (queueRow.model.title || "").startsWith("http://")
                                                    || (queueRow.model.title || "").startsWith("https://"))
                                                ? Text.ElideMiddle
                                                : Text.ElideRight
                                            text: queueRow.model.title || ""
                                        }
                                        Rectangle {
                                            width: parent.width
                                            height: 4
                                            radius: 2
                                            visible: queueRow.itemStatus === "sending" && queueRow.totalBytes > 0
                                            color: Theme.surfaceContainerHighest
                                            Rectangle {
                                                height: parent.height
                                                radius: parent.radius
                                                width: parent.width * Math.max(0, Math.min(1, queueRow.progress))
                                                color: Theme.primary
                                                Behavior on width {
                                                    enabled: !Theme.reduceMotion
                                                    NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                                                }
                                            }
                                        }
                                        Txt {
                                            width: parent.width
                                            role: "bodySmall"
                                            muted: !queueRow.isFailedOrExpired
                                            color: queueRow.isFailedOrExpired ? Theme.error : Theme.surfaceContentVariant
                                            elide: Text.ElideRight
                                            text: {
                                                const devName = (queueRow.model.deviceName && queueRow.model.deviceName.length > 0)
                                                    ? queueRow.model.deviceName : home.name
                                                const sz = page.formatQueueSize(queueRow.totalBytes)
                                                if (queueRow.itemStatus === "sending") {
                                                    if (queueRow.totalBytes > 0) {
                                                        const pct = Math.round(Math.max(0, Math.min(1, queueRow.progress)) * 100)
                                                        return qsTr("Sending to %1 · %2%").arg(devName).arg(pct)
                                                    }
                                                    return qsTr("Sending to %1…").arg(devName)
                                                }
                                                if (queueRow.itemStatus === "failed") {
                                                    const reason = queueRow.model.reason || ""
                                                    return reason.length > 0
                                                        ? qsTr("Failed · %1").arg(reason)
                                                        : qsTr("Failed")
                                                }
                                                if (queueRow.itemStatus === "expired") {
                                                    const reason = queueRow.model.reason || ""
                                                    return reason.length > 0 ? reason : qsTr("Expired")
                                                }
                                                // Connected, but over Bluetooth, which carries no
                                                // files or pictures: not "Waiting for" the phone.
                                                if (queueRow.model.overBluetooth)
                                                    return sz.length > 0
                                                        ? qsTr("Waits for Wi‑Fi or a cable · %1").arg(sz)
                                                        : qsTr("Waits for Wi‑Fi or a cable")
                                                return sz.length > 0
                                                    ? qsTr("Waiting for %1 · %2").arg(devName).arg(sz)
                                                    : qsTr("Waiting for %1").arg(devName)
                                            }
                                        }
                                    }

                                    Row {
                                        id: queueItemActions
                                        anchors.verticalCenter: parent.verticalCenter
                                        spacing: 4
                                        IconButton {
                                            visible: queueRow.isFailedOrExpired
                                            iconPath: Icons.refresh
                                            label: qsTr("Retry")
                                            onClicked: TransferList.retryQueueItem(queueRow.model.queueId)
                                        }
                                        IconButton {
                                            iconPath: Icons.close
                                            label: queueRow.isFailedOrExpired ? qsTr("Dismiss") : qsTr("Cancel")
                                            onClicked: TransferList.cancelQueueItem(queueRow.model.queueId)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    MoreRows {
                        count: sendQueueFrame.limit < 0 ? 0 : sendQueueModel.count - sendQueueFrame.limit
                    }
                }
            }

            // Files on their way, either way.
            HomeCardFrame {
                id: transfersFrame
                cardId: "transfers"
                controller: arrange
                available: TransferList.count > 0
                restingNote: qsTr("Shows while files are on their way")
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("Timeline")
                        onClicked: AppController.currentPage = "timeline"
                    },
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: TransferList.count > TransferList.active
                        variant: "text"
                        size: "sm"
                        text: qsTr("Clear finished")
                        onClicked: TransferList.clearFinished()
                    }
                ]
                TransferRows {
                    width: parent.width
                    limit: arrange.countFor("transfers", transfersFrame.size)
                }
            }

            // The phone: its picture, name and connection.
            HomeCardFrame {
                id: deviceFrame
                cardId: "device"
                controller: arrange
                hero: true

                Column {
                    width: parent.width
                    spacing: 14

                    // Small: one row.
                    Item {
                        width: parent.width
                        height: Math.max(44, deviceRowText.implicitHeight, deviceRowActions.height)
                        visible: deviceFrame.size === "s"
                        Rectangle {
                            id: deviceRowBadge
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            width: 40; height: 40
                            radius: Theme.radiusMd
                            color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.12)
                            Icon {
                                anchors.centerIn: parent
                                size: 24
                                name: Icons.phone
                                color: Theme.heroContent
                            }
                        }
                        Column {
                            id: deviceRowText
                            anchors.left: deviceRowBadge.right
                            anchors.leftMargin: 12
                            anchors.right: deviceRowActions.left
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2
                            Txt {
                                width: parent.width
                                role: "title"
                                color: Theme.heroContent
                                elide: Text.ElideRight
                                text: home.name
                            }
                            Txt {
                                width: parent.width
                                role: "bodySmall"
                                color: Theme.heroContent
                                opacity: 0.78
                                elide: Text.ElideRight
                                text: [home.linkText(), home.online ? home.batteryText() : ""].filter(s => s.length > 0).join(" · ")
                            }
                        }
                        Row {
                            id: deviceRowActions
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 6
                            // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                            Chip {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: home.reconnect
                                interactive: true
                                text: home.online ? qsTr("Disconnect") : qsTr("Stop reconnecting")
                                onClicked: AppController.setReconnect(home.deviceId, false)
                            }
                            Button {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: !home.online
                                variant: "tonal"
                                size: "sm"
                                text: home.reconnect ? qsTr("Troubleshoot") : qsTr("Reconnect")
                                onClicked: home.reconnect ? AppController.runDoctor()
                                                          : AppController.setReconnect(home.deviceId, true)
                            }
                        }
                    }

                    // Medium and Large: the picture and the details, with Now
                    // playing beside them (under them when the card is narrow).
                    HomeDeviceLayout {
                        width: parent.width
                        visible: deviceFrame.size !== "s"
                        lineUpWith: topHeroRow
                        player: HomePlayerPanel {
                            width: parent.width
                            media: home.media
                            active: arrange.playerInDevice
                            phoneVolume: phoneControls.state ? phoneControls.state.volume : 65
                        }

                        Item {
                            id: topHeroRow
                            width: parent.width
                            height: Math.max(phoneArt.height, identityCol.height)

                            // The phone's front, measured on the phone, in a fixed slot so the name
                            // starts at the same place for every phone and tablet (#917).
                            PhoneFront {
                                id: phoneArt
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                                slotHeight: deviceFrame.width >= 480 ? 156 : 142
                                screenData: home.screenData
                                kind: home.kind
                                online: home.online
                                animate: home.canAnimateHero
                                deviceId: home.deviceId
                                accent: home.accent
                                // Settings › Appearance › Phone picture: the theme's
                                // look (""), the phone's wallpaper, or a custom one.
                                picture: PhonePicture.revision >= 0 ? PhonePicture.source(home.deviceId) : ""
                                cellBars: home.cellBars
                                cellType: home.cellType
                                wifiBars: home.wifiBars
                                battery: home.battery
                                charging: home.charging
                                // Only when charging, at the phone's own limit or low:
                                // never the battery text again.
                                statusText: batteryPill.text

                                BatteryPillText {
                                    id: batteryPill
                                    battery: home.battery
                                    charging: home.charging
                                    plugged: home.batteryPlugged.length > 0
                                    chargeEta: page.formatChargeEta(home.batteryFullIn)
                                    unplugAt: home.batteryUnplugAt
                                    plugInAt: home.batteryPlugInAt
                                }
                            }

                            Column {
                                id: identityCol
                                anchors.left: phoneArt.right
                                anchors.leftMargin: 14
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 6
                                Row {
                                    width: parent.width
                                    spacing: 6
                                    Txt {
                                        id: nameTxt
                                        width: Math.min(implicitWidth, parent.width - editNicknameBtn.width - parent.spacing)
                                        text: home.name
                                        role: "displaySmall"
                                        size: home.name.length > 14 ? 20 : (home.name.length > 10 ? 22 : 25)
                                        fontSizeMode: Text.HorizontalFit
                                        minimumPixelSize: 16
                                        color: Theme.heroContent
                                        elide: Text.ElideRight
                                    }
                                    IconButton {
                                        id: editNicknameBtn
                                        anchors.verticalCenter: nameTxt.verticalCenter
                                        iconPath: Icons.edit
                                        iconSize: Theme.iconXs
                                        label: home.hasNickname ? qsTr("Change nickname") : qsTr("Set nickname")
                                        onClicked: nicknameSheet.openFor(home.deviceId, home.name, home.rawName)
                                    }
                                }
                                Txt {
                                    width: parent.width
                                    role: "body"
                                    color: Theme.heroContent
                                    opacity: 0.78
                                    elide: Text.ElideRight
                                    visible: text.length > 0
                                    // The model is often a code (like "SM-X000"), so only the version.
                                    text: home.osVersion.length > 0 ? qsTr("Android %1").arg(home.osVersion) : ""
                                }
                                Flow {
                                    width: parent.width
                                    spacing: 6
                                    Chip {
                                        objectName: "linkChip"
                                        // Never wider than its column: a long one
                                        // ends in "…" left of Now playing.
                                        width: Math.min(implicitWidth, parent.width)
                                        interactive: true
                                        onClicked: AppController.runDoctor()
                                        iconPath: home.linkIcon()
                                        text: home.linkText()
                                        description: home.online && home.path === "usbnet"
                                                     ? qsTr("Connected through the phone's USB tethering") : ""
                                    }
                                    // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                                    Chip {
                                        visible: home.online && home.reconnect
                                        width: Math.min(implicitWidth, parent.width)
                                        interactive: true
                                        text: qsTr("Disconnect")
                                        onClicked: AppController.setReconnect(home.deviceId, false)
                                    }
                                }
                            }
                        }

                        // Offline: what to do about it, on a row of its own
                        // under the picture, as wide as the details. Beside
                        // Now playing the name's column is too narrow for
                        // them, and they ran into the player (#1366). A label
                        // longer than the row ends in "…".
                        Flow {
                            objectName: "deviceOfflineActions"
                            width: parent.width
                            spacing: 8
                            visible: !home.online
                            // Stays paired, and stays disconnected until Reconnect (GitHub #48).
                            Chip {
                                objectName: "stopReconnectingChip"
                                visible: home.reconnect
                                width: Math.min(implicitWidth, parent.width)
                                interactive: true
                                text: qsTr("Stop reconnecting")
                                onClicked: AppController.setReconnect(home.deviceId, false)
                            }
                            Button {
                                objectName: "offlineActionButton"
                                width: Math.min(implicitWidth, parent.width)
                                variant: "tonal"
                                size: "sm"
                                text: home.reconnect ? qsTr("Troubleshoot") : qsTr("Reconnect")
                                onClicked: home.reconnect ? AppController.runDoctor()
                                                          : AppController.setReconnect(home.deviceId, true)
                            }
                        }

                        // Large: battery and signal, spelled out.
                        Column {
                            width: parent.width
                            spacing: 0
                            visible: deviceFrame.size === "l"
                            Repeater {
                                model: {
                                    const rows = []
                                    const battery = home.batteryText()
                                    if (battery.length > 0)
                                        rows.push({ label: qsTr("Battery"), value: battery })
                                    if (home.cellBars >= 0)
                                        rows.push({ label: qsTr("Mobile signal"),
                                                    value: qsTr("%1 · %2 of 4 bars").arg(home.cellType.length > 0 ? home.cellType : qsTr("Cellular")).arg(home.cellBars) })
                                    if (home.wifiBars >= 0)
                                        rows.push({ label: qsTr("Wi‑Fi signal"), value: qsTr("%1 of 4 bars").arg(home.wifiBars) })
                                    if (home.pairedAt > 0)
                                        rows.push({ label: qsTr("Paired"),
                                                    value: new Date(home.pairedAt * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat) })
                                    return rows
                                }
                                delegate: Item {
                                    id: detailRow
                                    required property var modelData
                                    required property int index
                                    width: parent.width
                                    height: 36
                                    Accessible.role: Accessible.StaticText
                                    Accessible.name: detailRow.modelData.label + ": " + detailRow.modelData.value
                                    Rectangle {
                                        width: parent.width
                                        height: 1
                                        visible: detailRow.index > 0
                                        color: Qt.rgba(Theme.heroContent.r, Theme.heroContent.g, Theme.heroContent.b, 0.14)
                                    }
                                    // Beside the player the column is narrower: the
                                    // label gives way to the value.
                                    Txt {
                                        anchors.left: parent.left
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: Math.max(0, parent.width - detailValue.implicitWidth - 12)
                                        role: "bodySmall"
                                        color: Theme.heroContent
                                        opacity: 0.78
                                        elide: Text.ElideRight
                                        text: detailRow.modelData.label
                                    }
                                    Txt {
                                        id: detailValue
                                        anchors.right: parent.right
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "bodySmall"
                                        weight: 600
                                        color: Theme.heroContent
                                        text: detailRow.modelData.value
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Quick settings on the phone: the phone's toggles and this PC's
            // (Phone as speaker, Play on phone, Phone sound on this PC) side by
            // side at every size, and Large opens Sound & display (ringer,
            // volume, brightness). Its button opens and closes Sound & display
            // without changing the card's size (#1093).
            HomeCardFrame {
                id: phoneControls
                cardId: "phoneControls"
                controller: arrange
                readonly property var chosen: arrange.itemsOf("phoneControls")
                function shows(item) { return chosen.indexOf(item) >= 0 }
                readonly property bool connected: home.online && state !== null
                readonly property bool expanded: sections.soundShown
                PhoneControlsSections {
                    id: sections
                    size: phoneControls.size
                    connected: phoneControls.connected
                }
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: phoneControls.connected
                        variant: "text"
                        size: "sm"
                        text: sections.soundOpen ? qsTr("Less") : qsTr("Sound & display")
                        onClicked: sections.toggleSound()
                    }
                ]
                property bool confirmWifiOff: false
                property bool hotspotActive: false
                property var hoveredLockedFeature: null
                // The phone doesn't report its hotspot, so this is only ever what was asked.
                Connections {
                    target: AppController
                    function onPhoneToggleFailed(device, id) {
                        if (device === home.deviceId && id === "hotspot")
                            phoneControls.hotspotActive = !phoneControls.hotspotActive
                    }
                }
                readonly property var state: {
                    if (AppController.phoneTogglesRevision < 0)
                        return null
                    const raw = AppController.phoneToggles(home.deviceId)
                    if (!raw || raw.length === 0)
                        return null
                    try {
                        return JSON.parse(raw)
                    } catch (e) {
                        return null
                    }
                }
                readonly property bool hasFlashlight: state !== null
                    && state.flashlight !== undefined && state.flashlight !== null
                readonly property var dndFeature: home.feature("toggles.dnd")
                readonly property var flashlightFeature: home.feature("toggles.flashlight")
                readonly property var ringerFeature: home.feature("toggles.ringer")
                readonly property var volumeFeature: home.feature("toggles.volume")
                readonly property var brightnessFeature: home.feature("toggles.brightness")
                readonly property var wifiFeature: home.feature("toggles.wifi")
                readonly property var bluetoothFeature: home.feature("toggles.bluetooth")
                readonly property var locationFeature: home.feature("toggles.location")
                // Only phones that can switch it, with Elevated on, show it (#746).
                readonly property bool hasLocation: state !== null
                    && state.location !== undefined && state.location !== null
                    && locationFeature.state === "available"
                readonly property var webcamFeature: home.feature("camera.webcam")
                readonly property var activeLockFeature: {
                    if (hoveredLockedFeature && hoveredLockedFeature.state === "locked")
                        return hoveredLockedFeature
                    return ({})
                }
                onVisibleChanged: if (!visible) confirmWifiOff = false

                MediaHandoffToggles {
                    id: mediaHandoff
                    deviceId: home.deviceId
                    deviceName: home.name
                    online: home.online
                    soundFeatureState: home.feature("mirroring.sound").state || ""
                }

                Shortcut {
                    sequence: "Esc"
                    enabled: page.active && !page.editing && phoneControls.confirmWifiOff
                        && !page.homeOverlayOpen && !ModalStack.top(page.Window.window)
                    onActivated: phoneControls.confirmWifiOff = false
                }

                function toggleIcon(t) {
                    if (mediaHandoff.owns(t))
                        return mediaHandoff.icon(t)
                    return t === "dnd" ? Icons.moon : t === "torch" ? Icons.flashlight : t === "wifi" ? Icons.wifi
                        : t === "bt" ? Icons.bluetooth : t === "loc" ? Icons.location : Icons.globe
                }
                function toggleShortTitle(t) {
                    if (mediaHandoff.owns(t))
                        return mediaHandoff.shortTitle(t)
                    return t === "dnd" ? qsTr("DND") : t === "torch" ? qsTr("Torch") : t === "wifi" ? qsTr("Wi‑Fi")
                        : t === "bt" ? qsTr("BT") : t === "loc" ? qsTr("Location") : qsTr("Hotspot")
                }
                function toggleLabel(t) {
                    if (mediaHandoff.owns(t))
                        return mediaHandoff.label(t)
                    return t === "dnd" ? qsTr("Do Not Disturb") : t === "torch" ? qsTr("Flashlight") : t === "wifi" ? qsTr("Wi‑Fi")
                        : t === "bt" ? qsTr("Bluetooth") : t === "loc" ? qsTr("Location") : qsTr("Instant Hotspot")
                }
                function toggleOn(t) {
                    if (mediaHandoff.owns(t))
                        return mediaHandoff.on(t)
                    if (t === "hotspot")
                        return hotspotActive
                    if (state === null)
                        return false
                    return t === "dnd" ? Boolean(state.dnd) : t === "torch" ? state.flashlight === true
                        : t === "wifi" ? Boolean(state.wifi) : t === "bt" ? Boolean(state.bluetooth) : state.location === true
                }
                function toggleFeature(t) {
                    if (mediaHandoff.owns(t))
                        return ({ state: "available" })
                    return t === "dnd" ? dndFeature : t === "torch" ? flashlightFeature : t === "bt" ? bluetoothFeature
                        : t === "loc" ? locationFeature : wifiFeature
                }
                function runToggle(t, on) {
                    if (mediaHandoff.owns(t)) {
                        mediaHandoff.set(t, !on)
                    } else if (t === "wifi") {
                        if (on)
                            confirmWifiOff = true
                        else
                            AppController.setPhoneToggle(home.deviceId, "wifi", "true")
                    } else if (t === "hotspot") {
                        hotspotActive = !hotspotActive
                        AppController.setPhoneToggle(home.deviceId, "hotspot", String(hotspotActive))
                    } else {
                        const name = t === "dnd" ? "dnd" : t === "torch" ? "flashlight" : t === "bt" ? "bluetooth" : "location"
                        AppController.setPhoneToggle(home.deviceId, name, String(!on))
                    }
                }

                Column {
                    width: parent.width
                    spacing: 12

                    // Offline, the phone's toggles' place says so, and nothing jumps when it connects.
                    Item {
                        width: parent.width
                        height: 52
                        visible: !phoneControls.connected
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            wrapMode: Text.WordWrap
                            text: qsTr("When connected")
                        }
                    }

                    // The toggles chosen, in the order chosen, all the same
                    // size on one grid at every size: the phone's while it's
                    // connected (the ones it can't switch are left out), and
                    // this PC's. When they don't fit in one row they fold
                    // evenly (8 that fit 5 a row make two rows of 4).
                    QuickActionStrip {
                        id: toggleRow
                        width: parent.width
                        minTileWidth: Math.round(60 * Math.max(1, Theme.textScale))
                        readonly property var toggles: sections.toggles(phoneControls.chosen, mediaHandoff,
                            t => ["dnd", "torch", "wifi", "bt", "loc", "hotspot"].indexOf(t) >= 0
                              && (t !== "torch" || phoneControls.hasFlashlight)
                              && (t !== "loc" || phoneControls.hasLocation))
                        visible: toggles.length > 0
                        model: toggles
                        delegate: QuickToggleButton {
                            id: quickToggle
                            required property string modelData
                            // The id the phone's answer comes back with.
                            readonly property string phoneId: modelData === "torch" ? "flashlight"
                                : modelData === "bt" ? "bluetooth" : modelData === "loc" ? "location" : modelData
                            width: toggleRow.tileWidth
                            height: toggleRow.tileHeight
                            iconPath: phoneControls.toggleIcon(modelData)
                            shortTitle: phoneControls.toggleShortTitle(modelData)
                            label: phoneControls.toggleLabel(modelData)
                            active: phoneControls.toggleOn(modelData)
                            feature: phoneControls.toggleFeature(modelData)
                            reason: mediaHandoff.reason(modelData)
                            detail: mediaHandoff.detail(modelData)
                            // Turning Wi-Fi off asks first: it lights only once confirmed.
                            optimistic: modelData !== "wifi" || !shownActive
                            onLockedClicked: phoneControls.hoveredLockedFeature = (phoneControls.hoveredLockedFeature === feature ? ({}) : feature)
                            // What it showed before the press, as runToggle expects.
                            onClicked: (wasActive) => phoneControls.runToggle(modelData, wasActive)
                            // The phone said no: the toast says why, the toggle goes back.
                            Connections {
                                target: AppController
                                function onPhoneToggleFailed(device, id) {
                                    if (device === home.deviceId && id === quickToggle.phoneId)
                                        quickToggle.reject("")
                                }
                            }
                        }
                    }

                    // A prompt waiting on the phone, such as Play on phone's
                    // notification, stays in sight.
                    Txt {
                        width: parent.width
                        visible: text.length > 0
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: mediaHandoff.prompt
                    }

                    // How loud it plays here, apart from the PC's own volume (#577).
                    // The phone's volume keys move it too.
                    Column {
                        id: phoneSoundVolume
                        readonly property int level: MediaList.revision >= 0 ? MediaList.phoneSoundVolume() : 100
                        width: parent.width
                        spacing: 4
                        visible: sections.extrasShown && phoneControls.shows("phoneSound")
                                 && (MediaList.revision >= 0 ? MediaList.phoneSoundState(home.deviceId) : "off") === "playing"

                        Timer {
                            id: phoneSoundVolumeSave
                            interval: 600
                            property int pending: 0
                            onTriggered: MediaList.setPhoneSoundVolume(pending, true)
                        }

                        Item {
                            width: parent.width
                            height: 20
                            Row {
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 6
                                Icon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: 18
                                    name: phoneSoundVolume.level === 0 ? Icons.soundOff : Icons.speaker
                                    color: Theme.surfaceContent
                                }
                                Txt {
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "bodySmall"
                                    text: qsTr("Phone sound volume")
                                }
                            }
                            Txt {
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                role: "caption"
                                muted: true
                                text: qsTr("%1%").arg(phoneSoundVolume.level)
                            }
                        }

                        ValueSlider {
                            width: parent.width
                            value: phoneSoundVolume.level
                            label: qsTr("Phone sound volume")
                            valueText: qsTr("%1%").arg(phoneSoundVolume.level)
                            onMoved: (next) => {
                                MediaList.setPhoneSoundVolume(next, false)
                                phoneSoundVolumeSave.pending = next
                                phoneSoundVolumeSave.restart()
                            }
                        }
                    }

                    LockChip {
                        visible: label.length > 0
                        feature: phoneControls.activeLockFeature
                        maxWidth: parent.width
                    }

                    // Confirm before turning Wi-Fi off, since that can sever the link.
                    Rectangle {
                        width: parent.width
                        height: wifiConfirmCol.height + 20
                        visible: phoneControls.confirmWifiOff && phoneControls.state !== null && Boolean(phoneControls.state.wifi)
                        radius: Theme.radiusMd
                        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
                        border.width: 1
                        border.color: Theme.outlineVariant
                        Column {
                            id: wifiConfirmCol
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            y: 10
                            width: parent.width - 24
                            spacing: 8
                            Txt {
                                width: parent.width
                                role: "bodySmall"
                                wrapMode: Text.WordWrap
                                text: qsTr("Turning off Wi‑Fi may disconnect %1.")
                                      .arg(home.name)
                            }
                            Row {
                                anchors.right: parent.right
                                spacing: 8
                                Button {
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Cancel")
                                    onClicked: phoneControls.confirmWifiOff = false
                                }
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTr("Turn off")
                                    onClicked: {
                                        phoneControls.confirmWifiOff = false
                                        AppController.setPhoneToggle(home.deviceId, "wifi", "false")
                                    }
                                }
                            }
                        }
                    }

                    Column {
                        width: parent.width
                        spacing: 12
                        visible: phoneControls.expanded && phoneControls.connected

                        // Ringer mode segmented control.
                        Column {
                            width: parent.width
                            spacing: 6
                            Segmented {
                                width: parent.width
                                enabled: phoneControls.ringerFeature.state === "available"
                                         || phoneControls.ringerFeature.state === "partial"
                                opacity: enabled ? 1 : 0.5
                                options: [
                                    { value: "ring", label: qsTr("Ring") },
                                    { value: "vibrate", label: qsTr("Vibrate") },
                                    { value: "silent", label: qsTr("Silent") }
                                ]
                                value: phoneControls.state ? phoneControls.state.ringer : "ring"
                                onPicked: (mode) => AppController.setPhoneToggle(home.deviceId, "ringer", mode)
                            }
                            LockChip {
                                visible: phoneControls.ringerFeature.state === "locked" && label.length > 0
                                feature: phoneControls.ringerFeature
                                maxWidth: parent.width
                            }
                        }

                        // Media volume slider.
                        ToggleSlider {
                            width: parent.width
                            deviceId: home.deviceId
                            toggleId: "volume"
                            title: qsTr("Volume")
                            iconPath: shownValue === 0 ? Icons.soundOff : Icons.speaker
                            phoneValue: phoneControls.state ? phoneControls.state.volume : 0
                            feature: phoneControls.volumeFeature
                        }

                        // Screen brightness slider.
                        ToggleSlider {
                            width: parent.width
                            deviceId: home.deviceId
                            toggleId: "brightness"
                            title: qsTr("Brightness")
                            iconPath: Icons.brightness
                            phoneValue: phoneControls.state ? phoneControls.state.brightness : 0
                            feature: phoneControls.brightnessFeature
                        }
                    }
                }
            }

            // What plays on the phone or this PC, as a card of its own while
            // the phone card is Small; otherwise the player is in the phone card.
            HomeCardFrame {
                id: nowPlayingFrame
                cardId: "nowPlaying"
                controller: arrange
                idle: home.media.activeMediaRow < 0
                restingNote: qsTr("Shows when something plays")

                HomePlayerPanel {
                    width: parent.width
                    media: home.media
                    active: !arrange.playerInDevice
                    ownCard: true
                    expanded: nowPlayingFrame.size === "l" || Preferences.mediaLayout === "full"
                    listMaxRows: nowPlayingFrame.size === "s" ? 2 : 4
                    phoneVolume: phoneControls.state ? phoneControls.state.volume : 65
                }
            }

            // Mirror, send, clipboard, find phone, camera and webcam, as chosen.
            HomeCardFrame {
                id: quickFrame
                cardId: "quickActions"
                controller: arrange
                readonly property var chosen: arrange.itemsOf("quickActions")
                // Large adds the tiles' corner actions as tiles of their own.
                readonly property var shownItems: size !== "l" ? chosen
                    : chosen.concat(["openApp", "sendFolder"].filter(i => chosen.indexOf(i) < 0))
                // As many 150 px tiles as fit, at least two.
                readonly property int tileColumns: Math.max(2, Math.min(shownItems.length,
                    Math.floor((width - padding * 2 + 12) / (150 + 12))))
                readonly property bool webcamHere: home.webcamOn

                function tileTitle(item) {
                    switch (item) {
                    case "mirror": return qsTr("Mirror screen")
                    case "sendFiles": return qsTr("Send files")
                    case "sendClipboard": return qsTr("Send clipboard")
                    case "findPhone": return home.ringing ? qsTr("Stop ringing") : qsTr("Find phone")
                    case "continuity": return qsTr("Continuity Camera")
                    case "webcam": return qsTr("Phone as webcam")
                    case "openApp": return qsTr("Open an app")
                    case "sendFolder": return qsTr("Send a folder")
                    }
                    return ""
                }
                function tileIcon(item) {
                    switch (item) {
                    case "mirror": return Icons.mirror
                    case "sendFiles": return Icons.send
                    case "sendClipboard": return Icons.clipboard
                    case "findPhone": return Icons.ring
                    case "continuity": return Icons.camera
                    case "webcam": return Icons.video
                    case "openApp": return Icons.apps
                    case "sendFolder": return Icons.folder
                    }
                    return ""
                }
                function tileFeature(item) {
                    switch (item) {
                    case "mirror": return home.feature("mirroring.view")
                    case "sendFiles":
                    case "sendFolder": return home.feature("files.send")
                    case "sendClipboard": return home.feature("clipboard.pc_to_phone")
                    case "findPhone": return home.feature("device.find_phone")
                    case "continuity": return home.feature("camera.continuity")
                    case "webcam": return home.feature("camera.webcam")
                    case "openApp": return home.feature("mirroring.app_windows")
                    }
                    return ({})
                }
                function tileSubtitle(item) {
                    if (item === "continuity")
                        return AppController.continuityCameraBusy ? AppController.continuityCameraStatus : ""
                    if (item === "webcam")
                        return webcamHere ? (Webcam.statusText.length > 0 ? Webcam.statusText : qsTr("Streaming"))
                                          : home.webcamSourceLabel(home.webcamNext())
                    return ""
                }
                function tileActive(item) {
                    switch (item) {
                    case "mirror":
                        // The phone's screen is showing (its session is 0).
                        try {
                            return JSON.parse(Mirror.windows).some(w => w.device === home.deviceId && w.session === 0
                                                                       && w.phase !== "ended")
                        } catch (e) {
                            return false
                        }
                    case "findPhone": return home.ringing
                    case "continuity": return AppController.continuityCameraBusy
                    case "webcam": return webcamHere
                    }
                    return false
                }
                // The ones that show something running, read out as on or off.
                function tileCheckable(item) {
                    return item === "mirror" || item === "findPhone" || item === "continuity" || item === "webcam"
                }
                function queueable(item) {
                    return item === "sendFiles" || item === "sendFolder" || item === "sendClipboard" || item === "continuity"
                }
                function sideIcon(item) {
                    switch (item) {
                    case "mirror": return home.feature("mirroring.app_windows").state === "available" ? Icons.apps : ""
                    case "sendFiles": return Icons.folder
                    case "sendClipboard": return Preferences.clipboardHistory ? Icons.clipboardList : ""
                    case "continuity": return AppController.continuityCameraBusy ? Icons.close : Icons.scan
                    // What it streams, Open in a window and Settings (#1351).
                    case "webcam": return Icons.switchCamera
                    }
                    return ""
                }
                function sideLabel(item) {
                    switch (item) {
                    case "mirror": return qsTr("Open an app")
                    case "sendFiles": return qsTr("Send a folder")
                    case "sendClipboard": return qsTr("Clipboard history")
                    case "continuity": return AppController.continuityCameraBusy ? qsTr("Cancel") : qsTr("Scan document")
                    case "webcam": return qsTr("Webcam source")
                    }
                    return ""
                }
                // Whether it can be pressed: what ActionTile.available says.
                function tileAvailable(item) {
                    const f = tileFeature(item)
                    return f.state === "available" || f.state === "partial"
                        || (item === "webcam" && f.state === "locked" && f.action === "enableAddon")
                        || (queueable(item) && (!home.online || f.state === "unknown")
                            && f.state !== "locked" && f.state !== "unsupported")
                }
                function run(item) {
                    switch (item) {
                    case "mirror": Mirror.start(home.deviceId); break
                    case "sendFiles": home.pickFiles(); break
                    case "sendFolder": home.pickFolder(); break
                    case "sendClipboard": AppController.sendClipboard(home.deviceId); break
                    case "findPhone": AppController.ring(home.deviceId, !home.ringing); break
                    case "continuity": AppController.startContinuityCamera("photo"); break
                    case "webcam":
                        if (webcamHere)
                            Webcam.stop()
                        else
                            home.startWebcam()
                        break
                    case "openApp": appsSheet.openFor(home.deviceId, home.name); break
                    }
                }
                // `tile`: the tile whose corner was clicked, for a menu under it.
                function runSide(item, tile) {
                    switch (item) {
                    case "mirror": appsSheet.openFor(home.deviceId, home.name); break
                    case "sendFiles": home.pickFolder(); break
                    case "sendClipboard":
                        clipboardSearch.text = ""
                        clipboardSheet.open()
                        break
                    case "continuity":
                        if (AppController.continuityCameraBusy)
                            AppController.cancelContinuityCamera()
                        else
                            AppController.startContinuityCamera("scan")
                        break
                    case "webcam":
                        home.openWebcamMenu(tile.sideButton, 0, tile.sideButton.height + 4, true,
                                            Theme.focusVisible(tile.sideButton))
                        break
                    }
                }

                Column {
                    width: parent.width

                    Grid {
                        id: quickTiles
                        width: parent.width
                        visible: quickFrame.size !== "s"
                        columns: quickFrame.tileColumns
                        spacing: 12
                        readonly property real tileWidth: (width - spacing * (columns - 1)) / columns
                        Repeater {
                            model: quickFrame.size !== "s" ? quickFrame.shownItems : []
                            delegate: ActionTile {
                                id: quickTile
                                required property string modelData
                                width: quickTiles.tileWidth
                                deviceOnline: home.online
                                queueableWhenOffline: quickFrame.queueable(modelData)
                                playableWhenAddonMissing: modelData === "webcam"
                                accented: modelData === "continuity"
                                title: quickFrame.tileTitle(modelData)
                                subtitle: quickFrame.tileSubtitle(modelData)
                                iconPath: quickFrame.tileIcon(modelData)
                                feature: quickFrame.tileFeature(modelData)
                                active: quickFrame.tileActive(modelData)
                                sideIcon: quickFrame.sideIcon(modelData)
                                sideLabel: quickFrame.sideLabel(modelData)
                                sideAlwaysAvailable: modelData === "sendClipboard"
                                onClicked: quickFrame.run(modelData)
                                onSideClicked: quickFrame.runSide(modelData, quickTile)
                            }
                        }
                    }

                    // Small: one row of icons with their names under them,
                    // like the phone's toggles (#1084); it folds onto a
                    // second row when the card is too narrow for them all.
                    QuickActionStrip {
                        id: quickStrip
                        width: parent.width
                        visible: quickFrame.size === "s"
                        model: quickFrame.size === "s" ? quickFrame.shownItems : []
                        delegate: QuickActionTile {
                            required property string modelData
                            width: quickStrip.tileWidth
                            height: quickStrip.tileHeight
                            iconPath: quickFrame.tileIcon(modelData)
                            label: quickFrame.tileTitle(modelData)
                            subtitle: quickFrame.tileSubtitle(modelData)
                            active: quickFrame.tileActive(modelData)
                            checkable: quickFrame.tileCheckable(modelData)
                            available: quickFrame.tileAvailable(modelData)
                            feature: quickFrame.tileFeature(modelData)
                            onClicked: quickFrame.run(modelData)
                        }
                    }
                }
            }

            // Nearby devices running LocalSend; there only while one is near.
            HomeCardFrame {
                cardId: "localSend"
                controller: arrange
                available: AppController.localsendEnabled && page.localsendPeers.length > 0
                restingNote: qsTr("Shows while a LocalSend device is near")
                title: page.localsendPeers.length > 0
                    ? qsTr("LocalSend nearby · %1").arg(page.localsendPeers.length)
                    : qsTr("LocalSend nearby")
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("Refresh")
                        onClicked: AppController.refreshLocalsend()
                    }
                ]
                LocalSendPeers { width: parent.width }
            }

            // Type on phone: its keys go to the phone while it's on.
            HomeCardFrame {
                id: typeOnPhoneCard
                cardId: "typeOnPhone"
                controller: arrange
                readonly property var remoteInputFeature: home.feature("mirroring.control")
                readonly property bool inputReady: remoteInputFeature.state === "available"
                readonly property bool canStart: home.online
                readonly property bool activeHere: Mirror.keyboardDevice === home.deviceId
                property string lastSent: ""
                // What's been typed lately, shown as it would read rather than key by key.
                property string typed: ""

                function sentText(text) {
                    typed = (typed + text).slice(-40)
                    lastSent = typed
                }
                function sentKey(name) {
                    if (name === "backspace" && typed.length > 0) {
                        const chars = Array.from(typed)
                        chars.pop()
                        typed = chars.join("")
                        if (typed.length > 0) {
                            lastSent = typed
                            return
                        }
                    }
                    typed = ""
                    lastSent = name
                }

                onActiveHereChanged: {
                    if (!activeHere) {
                        lastSent = ""
                        typed = ""
                    }
                }
                headerActions: [
                    Button {
                        id: typeToggleBtn
                        anchors.verticalCenter: parent.verticalCenter
                        visible: typeOnPhoneCard.canStart
                        variant: typeOnPhoneCard.activeHere ? "fill" : "tonal"
                        size: "sm"
                        text: typeOnPhoneCard.activeHere ? qsTr("Stop") : qsTr("Start")
                        onClicked: {
                            if (typeOnPhoneCard.activeHere) {
                                Mirror.stopKeyboard()
                            } else {
                                Mirror.toggleKeyboard(home.deviceId)
                                remoteKeyCapture.forceActiveFocus()
                            }
                        }
                    }
                ]

                Column {
                    width: parent.width
                    spacing: 10

                    // Medium says what was sent; both say what it waits for.
                    Txt {
                        width: parent.width
                        visible: typeOnPhoneCard.size === "m" || typeOnPhoneCard.activeHere || !typeOnPhoneCard.canStart
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                        text: typeOnPhoneCard.activeHere
                            ? (typeOnPhoneCard.lastSent.length > 0
                                ? qsTr("Sent: %1").arg(typeOnPhoneCard.lastSent)
                                : qsTr("Tap a text box on the phone, then type"))
                            : !typeOnPhoneCard.canStart ? qsTr("When connected")
                            : qsTr("Keys you type here go to %1").arg(home.name)
                    }

                    LockChip {
                        id: typeLock
                        visible: !typeOnPhoneCard.inputReady && label.length > 0
                                 && (home.online || typeOnPhoneCard.remoteInputFeature.action !== "updateApp")
                        feature: typeOnPhoneCard.remoteInputFeature
                        maxWidth: parent.width
                    }

                    Rectangle {
                        id: remoteKeyCapture
                        width: parent.width
                        height: typeOnPhoneCard.activeHere ? 54 : 0
                        visible: height > 0
                        clip: true
                        Behavior on height {
                            enabled: !Theme.reduceMotion
                            NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
                        }
                        radius: Theme.radiusMd
                        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
                        border.width: activeFocus ? 2 : 1
                        border.color: activeFocus ? Theme.primary : Theme.outlineVariant
                        activeFocusOnTab: typeOnPhoneCard.activeHere
                        // Screen readers can find and focus the box the keys go through.
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Type on phone")
                        Accessible.focusable: true

                        onVisibleChanged: {
                            if (visible) forceActiveFocus()
                        }

                        Keys.onPressed: (event) => {
                            if (event.key === Qt.Key_Escape) {
                                Mirror.stopKeyboard()
                                event.accepted = true
                                return
                            }
                            if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_V) {
                                Mirror.keyboardPaste(home.deviceId)
                                typeOnPhoneCard.lastSent = qsTr("Clipboard")
                                event.accepted = true
                                return
                            }
                            // Enter sends messages (#1191): as in a mirroring window, a plain
                            // Enter presses the app's Send; with Shift or Ctrl, a new line.
                            if (Preferences.enterSends && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                                    && !(event.modifiers & Qt.AltModifier)) {
                                if (event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier)) {
                                    Mirror.keyboardText(home.deviceId, "\n")
                                    typeOnPhoneCard.sentKey("enter")
                                } else {
                                    Mirror.keyboardPress(home.deviceId, "send")
                                    typeOnPhoneCard.sentKey("send")
                                }
                                event.accepted = true
                                return
                            }
                            let keyName = ""
                            switch (event.key) {
                            case Qt.Key_Return:
                            case Qt.Key_Enter: keyName = "enter"; break
                            case Qt.Key_Backspace: keyName = "backspace"; break
                            case Qt.Key_Delete: keyName = "delete"; break
                            case Qt.Key_Left: keyName = "left"; break
                            case Qt.Key_Right: keyName = "right"; break
                            case Qt.Key_Up: keyName = "up"; break
                            case Qt.Key_Down: keyName = "down"; break
                            case Qt.Key_Tab: keyName = "tab"; break
                            default: break
                            }
                            if (keyName.length > 0) {
                                Mirror.keyboardPress(home.deviceId, keyName)
                                typeOnPhoneCard.sentKey(keyName)
                                event.accepted = true
                                return
                            }
                            const edit = (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier | Qt.MetaModifier))
                                === Qt.ControlModifier
                                ? ({ [Qt.Key_C]: "copy", [Qt.Key_X]: "cut", [Qt.Key_A]: "select_all" })[event.key] : undefined
                            if (edit !== undefined) {
                                Mirror.keyboardPress(home.deviceId, edit)
                                event.accepted = true
                                return
                            }
                            if (event.text && event.text.length > 0 && event.text.charCodeAt(0) >= 32
                                    && (!(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
                                        // AltGr (@ on a French keyboard, say) arrives as Ctrl+Alt on Windows.
                                        // A plain letter, digit or space with Ctrl+Alt is a shortcut:
                                        // Qt gives Ctrl+Alt+2 the text "2" even without AltGr.
                                        || ((event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.AltModifier)
                                            && !/^[A-Za-z0-9 ]$/.test(event.text)))) {
                                Mirror.keyboardText(home.deviceId, event.text)
                                typeOnPhoneCard.sentText(event.text)
                                event.accepted = true
                            }
                        }

                        Row {
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 24
                            spacing: 8
                            Column {
                                width: parent.width - pasteBtn.width - 8
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 2
                                Txt {
                                    width: parent.width
                                    role: "bodySmall"
                                    weight: 600
                                    elide: Text.ElideRight
                                    color: remoteKeyCapture.activeFocus ? Theme.primary : Theme.surfaceContent
                                    text: remoteKeyCapture.activeFocus
                                        ? qsTr("Type here: keys go to %1").arg(home.name)
                                        : qsTr("Click to focus keyboard")
                                }
                                Txt {
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: qsTr("Ctrl+V pastes · Esc stops")
                                }
                            }
                            Button {
                                id: pasteBtn
                                anchors.verticalCenter: parent.verticalCenter
                                variant: "outline"
                                size: "sm"
                                iconPath: Icons.clipboard
                                text: qsTr("Paste")
                                onClicked: {
                                    Mirror.keyboardPaste(home.deviceId)
                                    typeOnPhoneCard.lastSent = qsTr("Clipboard")
                                    remoteKeyCapture.forceActiveFocus()
                                }
                            }
                        }
                        TapHandler {
                            onTapped: remoteKeyCapture.forceActiveFocus()
                        }
                    }
                }
            }

            // The phone's notifications.
            HomeCardFrame {
                id: feed
                cardId: "notifications"
                controller: arrange
                readonly property var state: home.feature("notifications.mirror")
                readonly property int count: NotificationList.count >= 0 ? NotificationList.countFor(home.deviceId) : 0
                // How many show at this size.
                readonly property int limit: arrange.countFor("notifications", size)
                title: feed.count > 0 ? qsTr("Notifications · %1").arg(feed.count) : qsTr("Notifications")
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        variant: AppController.notificationsPaused ? "tonal" : "text"
                        size: "sm"
                        iconPath: Icons.bell
                        text: AppController.notificationsPaused ? qsTr("Resume pop-ups") : qsTr("Pause pop-ups")
                        onClicked: AppController.toggleNotificationsPaused()
                    },
                    IconButton {
                        id: historyButton
                        anchors.verticalCenter: parent.verticalCenter
                        visible: NotificationList.historyEnabled && NotificationHistory.count > 0
                        iconPath: Icons.history
                        text: qsTr("History")
                        label: qsTr("Notification history (last 24 hours)")
                        onClicked: {
                            historySearch.text = ""
                            historySheet.open()
                        }
                    },
                    Button {
                        id: clearAll
                        anchors.verticalCenter: parent.verticalCenter
                        visible: feed.count > 0
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.close
                        text: qsTr("Clear all")
                        onClicked: NotificationList.dismissAll(home.deviceId)
                    }
                ]

                Column {
                    width: parent.width
                    spacing: 8
                    // Inline undo bar after dismissing a notification or app group.
                    NotificationUndoBar {
                        width: parent.width
                    }
                    // The phone holds them while it's away (#862): say so, so
                    // a quiet feed doesn't look broken.
                    Rectangle {
                        width: parent.width
                        height: heldAway.height + 20
                        visible: home.online && home.notifyHeldAway
                        radius: Theme.radiusMd
                        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant
                        Row {
                            id: heldAway
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 24
                            spacing: 12
                            Icon { anchors.verticalCenter: parent.verticalCenter; size: Theme.iconLg; name: Icons.location; color: Theme.surfaceContentVariant }
                            Column {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width - 36
                                spacing: 2
                                Txt {
                                    width: parent.width
                                    role: "bodySmall"
                                    wrapMode: Text.WordWrap
                                    text: qsTr("Notifications held while %1 is away").arg(home.name)
                                }
                                Txt {
                                    width: parent.width
                                    visible: text.length > 0
                                    role: "bodySmall"
                                    muted: true
                                    wrapMode: Text.WordWrap
                                    text: home.proximity !== "unknown" ? ""
                                        : home.proximityReason === "bt_off" ? qsTr("Can't tell: Bluetooth is off on %1").arg(home.name)
                                        : home.proximityReason === "no_permission" ? qsTr("Can't tell: %1 isn't allowed to find nearby devices").arg(home.name)
                                        : home.proximityReason === "pc_no_beacon" ? qsTr("Can't tell: this PC isn't sending its Bluetooth signal")
                                        : qsTr("Can't tell if %1 is near").arg(home.name)
                                }
                            }
                        }
                    }
                    // Ticks every minute so "5 min" ages without new events.
                    Timer {
                        id: feedClock
                        property int minutes: 0
                        interval: 60000
                        repeat: true
                        // Window is read off the page: attached to a Timer, it has no window.
                        running: feed.count > 0 && page.active
                            && page.Window.window !== null
                            && page.Window.window.visible
                            && page.Window.window.visibility !== Window.Hidden
                            && page.Window.window.visibility !== Window.Minimized
                        onRunningChanged: if (running) minutes++
                        onTriggered: minutes++
                    }
                    // The page scrolls; this Column lays out every notification cleanly so
                    // images, replies, and group expansions always size the Card accurately.
                    Column {
                        id: list
                        width: parent.width
                        spacing: 4
                        move: Transition {
                            enabled: !Theme.reduceMotion && !page.resizing
                            NumberAnimation { properties: "y"; duration: 220; easing.type: Easing.OutCubic }
                        }
                        add: Transition {
                            enabled: !Theme.reduceMotion && !page.resizing
                            NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200; easing.type: Easing.OutCubic }
                        }
                        Repeater {
                            objectName: "homeNotifications"
                            model: NotificationModel {
                                previewDevice: home.deviceId
                                previewLimit: page.visible ? feed.limit : 0
                            }
                            delegate: NotificationItem {
                                width: list.width
                                clock: feedClock.minutes
                                canOpenApp: home.feature("mirroring.app_windows").state === "available" && app.length > 0
                                onOpenAppRequested: Mirror.startAppFromNotification(deviceId, app, appName.length > 0 ? appName : app, key)
                                onOptionsRequested: appSheet.openFor(app, appName, title, text)
                                onImageClicked: (url) => imagePreviewSheet.openFor(url, title.length > 0 ? title : appName)
                            }
                        }
                    }
                    // The full list, with search and a phone filter, lives on its own page.
                    Button {
                        visible: feed.count > 0
                        variant: "text"
                        size: "sm"
                        text: qsTr("See all")
                        Accessible.name: qsTr("See all notifications")
                        onClicked: AppController.currentPage = "notifications"
                    }
                    // Empty: say why, and what turns it on.
                    Txt {
                        width: parent.width
                        visible: feed.count === 0 && !lockedHint.visible
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: feed.state.state === "available"
                              ? qsTr("No notifications")
                              : home.lastSeen > 0 || home.online
                                ? qsTr("Notifications unavailable")
                                : qsTr("Connect %1 to view notifications").arg(home.name)
                    }
                    LockChip { id: lockedHint; visible: feed.count === 0 && label.length > 0; feature: feed.state }
                    // Windows hides every app's notifications when they're
                    // turned off in Settings; say so instead of staying quiet.
                    Rectangle {
                        width: parent.width
                        height: toastsOff.height + 20
                        visible: !AppController.toastsEnabled && feed.state.state === "available"
                        radius: Theme.radiusMd
                        color: Theme.graphite ? "transparent" : Theme.surfaceContainerHigh
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant
                        Row {
                            id: toastsOff
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 24
                            spacing: 12
                            Icon { anchors.verticalCenter: parent.verticalCenter; size: Theme.iconLg; name: Icons.bell; color: Theme.surfaceContentVariant }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width - 36 - (turnOn.visible ? turnOn.width + 24 : 0)
                                role: "bodySmall"
                                wrapMode: Text.WordWrap
                                text: Qt.platform.os === "windows"
                                    ? qsTr("Windows notifications are off.")
                                    : qsTr("Desktop notifications are off. Turn them on in your system's notification settings.")
                            }
                            Button {
                                id: turnOn
                                anchors.verticalCenter: parent.verticalCenter
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Turn on")
                                visible: Qt.platform.os === "windows" || Qt.platform.os === "osx"
                                onClicked: Qt.openUrlExternally(Qt.platform.os === "osx"
                                    ? "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
                                    : "ms-settings:notifications")
                            }
                        }
                    }
                }
            }

            // The chat with this device (#698): its latest notes or files, and the way in.
            HomeCardFrame {
                id: chatHomeCard
                cardId: "chat"
                controller: arrange
                readonly property var latest: {
                    const raw = ChatModel.revision >= 0 ? ChatModel.latest(home.deviceId) : ""
                    try {
                        return raw.length > 0 ? JSON.parse(raw) : null
                    } catch (e) {
                        return null
                    }
                }
                // Large: the three latest, oldest first.
                readonly property var notes: {
                    if (chatHomeCard.size !== "l")
                        return chatHomeCard.latest ? [chatHomeCard.latest] : []
                    try {
                        return ChatModel.revision >= 0 ? JSON.parse(ChatModel.recent(home.deviceId, 3)) : []
                    } catch (e) {
                        return []
                    }
                }
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("Open")
                        Accessible.name: qsTr("Chat with %1").arg(home.name)
                        onClicked: AppController.currentPage = "chat"
                    }
                ]

                Column {
                    width: parent.width
                    spacing: 8
                    Repeater {
                        // Nothing yet: one line that invites a note.
                        model: chatHomeCard.notes.length > 0 ? chatHomeCard.notes : [null]
                        delegate: Item {
                            id: chatPreview
                            required property var modelData
                            readonly property bool oneRow: chatHomeCard.size === "s" || !chatPreview.modelData
                            width: parent.width
                            height: oneRow ? 24 : 36
                            activeFocusOnTab: true
                            Accessible.role: Accessible.Button
                            Accessible.name: chatPreviewTitle.text
                            Accessible.description: chatPreviewCaption.text
                            Accessible.onPressAction: AppController.currentPage = "chat"
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    AppController.currentPage = "chat"
                                    event.accepted = true
                                }
                            }
                            Rectangle {
                                anchors.fill: parent
                                anchors.margins: -4
                                radius: Theme.radiusSm
                                color: chatPreviewHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                                border.width: Theme.focusVisible(chatPreview) ? 2 : 0
                                border.color: Theme.primary
                            }
                            Icon {
                                id: chatPreviewIcon
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                // A file, photo or recording: what was sent.
                                name: chatPreview.modelData && chatPreview.modelData.kind !== "note" ? Icons.attach : Icons.messages
                                color: Theme.primary
                            }
                            Column {
                                anchors.left: chatPreviewIcon.right
                                anchors.leftMargin: 10
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 1
                                Txt {
                                    id: chatPreviewTitle
                                    width: parent.width
                                    role: "bodySmall"
                                    weight: 600
                                    elide: Text.ElideRight
                                    maximumLineCount: 1
                                    text: chatPreview.modelData
                                        ? (chatHomeCard.size === "s"
                                            ? (chatPreview.modelData.incoming
                                                ? qsTr("%1 · %2").arg(home.name).arg(chatPreview.modelData.text.trim().split("\n")[0])
                                                : qsTr("You · %1").arg(chatPreview.modelData.text.trim().split("\n")[0]))
                                            : chatPreview.modelData.text.trim().split("\n")[0])
                                        : qsTr("Write a note to %1").arg(home.name)
                                }
                                Txt {
                                    id: chatPreviewCaption
                                    width: parent.width
                                    visible: !chatPreview.oneRow
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: !chatPreview.modelData ? ""
                                        : chatPreview.modelData.incoming
                                            ? qsTr("From %1 · %2").arg(home.name).arg(page.relativeTime(chatPreview.modelData.timestamp))
                                            : qsTr("You · %1").arg(page.relativeTime(chatPreview.modelData.timestamp))
                                }
                            }
                            HoverHandler { id: chatPreviewHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: AppController.currentPage = "chat" }
                        }
                    }
                }
            }

            // Recent timeline items across devices.
            HomeCardFrame {
                id: timelineHomeCard
                cardId: "timeline"
                controller: arrange
                readonly property var previewItems: {
                    try {
                        return AppController.timelinePreview.length > 0
                            ? JSON.parse(AppController.timelinePreview) : []
                    } catch (e) {
                        return []
                    }
                }
                headerActions: [
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("View all")
                        onClicked: AppController.currentPage = "timeline"
                    }
                ]

                Column {
                    width: parent.width
                    spacing: 8
                    Txt {
                        width: parent.width
                        visible: timelineHomeCard.previewItems.length === 0
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: qsTr("No recent activity")
                    }
                    Repeater {
                        model: timelineHomeCard.previewItems.slice(0, arrange.countFor("timeline", timelineHomeCard.size))
                        delegate: Item {
                            id: previewRow
                            required property var modelData
                            width: parent.width
                            height: 36
                            activeFocusOnTab: true
                            Accessible.role: Accessible.Button
                            Accessible.name: previewRow.modelData.title || ""
                            Accessible.description: previewRow.modelData.subtitle || ""
                            Accessible.onPressAction: AppController.currentPage = "timeline"
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    AppController.currentPage = "timeline"
                                    event.accepted = true
                                }
                            }

                            Rectangle {
                                anchors.fill: parent
                                anchors.margins: -4
                                radius: Theme.radiusSm
                                color: previewHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                                border.width: Theme.focusVisible(previewRow) ? 2 : 0
                                border.color: Theme.primary
                            }

                            Icon {
                                id: previewIcon
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                name: modelData.kind === "file" ? Icons.folder
                                    : modelData.kind === "clip" ? Icons.clipboard
                                    : modelData.kind === "link" ? Icons.globe
                                    : modelData.kind === "photo" ? Icons.photo
                                    : modelData.kind === "recording" ? Icons.mic
                                    : modelData.kind === "message" ? Icons.messages
                                    : Icons.mirror
                                color: Theme.primary
                            }
                            Column {
                                anchors.left: previewIcon.right
                                anchors.leftMargin: 10
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 1
                                Txt {
                                    width: parent.width
                                    role: "bodySmall"
                                    weight: 600
                                    elide: Text.ElideRight
                                    text: previewRow.modelData.title || ""
                                }
                                Txt {
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: previewRow.modelData.subtitle || ""
                                }
                            }
                            HoverHandler { id: previewHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: AppController.currentPage = "timeline" }
                        }
                    }
                }
            }
        }

        // ---- Everything hidden ----
        Item {
            width: parent.width
            height: emptyColumn.implicitHeight + 64
            visible: (arrange.layout.cards || []).every(c => c.hidden === true || !arrange.spec(c.id).hideable
                                                         || arrange.folded(c.id))
            Shape {
                id: emptyOutline
                anchors.fill: parent
                ShapePath {
                    strokeColor: Theme.outlineVariant
                    strokeWidth: 1.5
                    strokeStyle: ShapePath.DashLine
                    dashPattern: [4, 3]
                    fillColor: "transparent"
                    PathRectangle {
                        x: 0.75
                        y: 0.75
                        width: emptyOutline.width - 1.5
                        height: emptyOutline.height - 1.5
                        radius: Theme.radiusXl
                    }
                }
            }
            Column {
                id: emptyColumn
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 420)
                spacing: 8
                Icon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    size: 32
                    name: Icons.deck
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    role: "headline"
                    wrapMode: Text.WordWrap
                    text: qsTr("Nothing on Home yet")
                }
                Txt {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    role: "body"
                    muted: true
                    wrapMode: Text.WordWrap
                    text: qsTr("Add cards, or reset to the default layout.")
                }
                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    topPadding: 8
                    spacing: 8
                    Button {
                        variant: "tonal"
                        text: qsTr("Reset")
                        onClicked: arrange.reset()
                    }
                    Button {
                        iconPath: Icons.plus
                        text: qsTr("Add cards")
                        onClicked: gallerySheet.openFor(arrange, grid)
                    }
                }
            }
        }
    }

    // What one app's notifications do on this PC.
    NotificationAppSheet {
        id: appSheet
    }

    // Set a custom PC-side nickname for a phone.
    Sheet {
        id: nicknameSheet
        property string targetDeviceId: ""
        property string currentName: ""
        property string rawName: ""
        cardWidth: 420
        function openFor(devId, name, raw) {
            targetDeviceId = devId
            currentName = name
            rawName = raw
            nicknameInput.text = (name !== raw) ? name : ""
            open()
            nicknameInput.forceActiveFocus()
        }
        function saveNickname() {
            Preferences.setNickname(targetDeviceId, nicknameInput.text.trim())
            nicknameSheet.close()
        }
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                text: qsTr("Phone nickname")
                role: "headline"
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Set a custom name for this phone on your PC. Leave blank to use \"%1\".").arg(nicknameSheet.rawName)
            }
            Rectangle {
                width: parent.width
                height: 40
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: nicknameInput.activeFocus ? 2 : 1
                border.color: nicknameInput.activeFocus ? Theme.primary : Theme.outlineVariant

                TextInput {
                    id: nicknameInput
                    objectName: "nicknameInput"
                    anchors.fill: parent
                    anchors.margins: 10
                    color: Theme.surfaceContent
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    selectByMouse: true
                    clip: true
                    Accessible.name: qsTr("Phone nickname")
                    onAccepted: nicknameSheet.saveNickname()
                }
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    text: qsTr("Cancel")
                    variant: "outline"
                    onClicked: nicknameSheet.close()
                }
                Button {
                    text: qsTr("Save")
                    onClicked: nicknameSheet.saveNickname()
                }
            }
        }
    }

    // Notifications from the last day that are gone from the phone.
    AppsSheet {
        id: appsSheet
    }

    Sheet {
        id: historySheet
        cardWidth: 560
        Column {
            width: parent.width
            spacing: 12
            Item {
                width: parent.width
                height: Math.max(historyTitle.height, clearHistory.height)
                Txt { id: historyTitle; anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Notification history"); role: "headline" }
                Button {
                    id: clearHistory
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    visible: NotificationHistory.count > 0
                    variant: "text"
                    size: "sm"
                    text: qsTr("Clear history")
                    onClicked: NotificationList.clearHistory()
                }
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: NotificationHistory.count > 0
                      ? qsTr("Dismissed notifications from the last 24 hours.")
                      : qsTr("No recent notifications.")
            }
            // Search: by app, title or text, ignoring case.
            Rectangle {
                width: parent.width
                height: 40
                visible: NotificationHistory.count > 0
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: historySearch.activeFocus ? 2 : 1
                border.color: historySearch.activeFocus ? Theme.primary : Theme.outlineVariant
                Icon {
                    id: searchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.search
                    color: Theme.surfaceContentVariant
                }
                TextInput {
                    id: historySearch
                    readonly property string query: text.trim().toLocaleLowerCase()
                    function matches(fields) {
                        return query.length === 0 || fields.join(" ").toLocaleLowerCase().indexOf(query) >= 0
                    }
                    anchors.left: searchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Keys.onEscapePressed: (event) => {
                        // Clears first; a second Escape closes the sheet.
                        event.accepted = text.length > 0
                        text = ""
                    }
                    Accessible.name: qsTr("Search notification history")
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(historySearch)
                        role: "body"
                        muted: true
                        text: qsTr("Search notification history")
                    }
                }
            }
            Flickable {
                width: parent.width
                height: Math.min(historyColumn.height, page.height - 260)
                contentHeight: historyColumn.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                Column {
                    id: historyColumn
                    width: parent.width
                    Repeater {
                        model: historySheet.opened ? NotificationHistory : null
                        delegate: HistoryItem {
                            required property string deviceId
                            required property string app
                            width: historyColumn.width
                            visible: historySearch.matches([appName, title, text, sub])
                            canOpenApp: (AppController.capsRevision >= 0
                                && AppController.featureState(deviceId, "mirroring.app_windows").state === "available")
                                && app.length > 0
                            onOpenAppRequested: {
                                historySheet.close()
                                Mirror.startApp(deviceId, app, appName.length > 0 ? appName : app)
                            }
                        }
                    }
                }
            }
            Txt {
                width: parent.width
                visible: historySearch.query.length > 0 && historyColumn.height === 0
                horizontalAlignment: Text.AlignHCenter
                role: "body"
                muted: true
                text: qsTr("Nothing matches “%1”.").arg(historySearch.text.trim())
            }
            Row {
                anchors.right: parent.right
                Button { text: qsTr("Done"); onClicked: historySheet.close() }
            }
        }
    }

    Sheet {
        id: clipboardSheet
        objectName: "homeClipboardSheet"
        cardWidth: 560
        readonly property var items: {
            if (!clipboardSheet.opened)
                return []
            try {
                return JSON.parse(AppController.clipboardHistory)
            } catch (e) {
                return []
            }
        }
        Column {
            width: parent.width
            spacing: 12
            Item {
                width: parent.width
                height: Math.max(clipboardTitle.height, clearClipboard.height)
                Txt { id: clipboardTitle; anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: qsTr("Clipboard history"); role: "headline" }
                Button {
                    id: clearClipboard
                    objectName: "homeClearClipboard"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    // Pinned clips stay, as on the Shelf (#1303): with only those,
                    // there's nothing to clear.
                    visible: clipboardSheet.items.some(clip => !clip.pinned)
                    variant: "text"
                    size: "sm"
                    text: qsTr("Clear history")
                    onClicked: AppController.clearUnpinnedClipboardHistory()
                }
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: clipboardSheet.items.length > 0
                      ? qsTr("Recent shared clips.")
                      : qsTr("No shared clips yet.")
            }
            Rectangle {
                width: parent.width
                height: 40
                visible: clipboardSheet.items.length > 0
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: clipboardSearch.activeFocus ? 2 : 1
                border.color: clipboardSearch.activeFocus ? Theme.primary : Theme.outlineVariant
                Icon {
                    id: clipSearchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    size: 20
                    name: Icons.search
                    color: Theme.surfaceContentVariant
                }
                TextInput {
                    id: clipboardSearch
                    readonly property string query: text.trim().toLocaleLowerCase()
                    function matches(fields) {
                        return query.length === 0 || fields.join(" ").toLocaleLowerCase().indexOf(query) >= 0
                    }
                    anchors.left: clipSearchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Keys.onEscapePressed: (event) => {
                        event.accepted = text.length > 0
                        text = ""
                    }
                    Accessible.name: qsTr("Search clipboard history")
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(clipboardSearch)
                        role: "body"
                        muted: true
                        text: qsTr("Search clipboard history")
                    }
                }
            }
            Flickable {
                id: clipboardFlick
                width: parent.width
                height: Math.min(clipboardColumn.height, page.height - 260)
                contentHeight: clipboardColumn.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                // On the view: the Column would place a sibling as a row of its own.
                ScrollRail { flick: clipboardFlick; parent: clipboardFlick }
                Column {
                    id: clipboardColumn
                    width: parent.width
                    Repeater {
                        model: clipboardSheet.items
                        delegate: Item {
                            id: clipRow
                            required property var modelData
                            required property int index
                            readonly property string sourceLabel: modelData.incoming
                                ? (modelData.deviceName ? qsTr("From %1").arg(modelData.deviceName) : qsTr("From phone"))
                                : (modelData.deviceName ? qsTr("Sent to %1").arg(modelData.deviceName) : qsTr("From this PC"))
                            readonly property string timeLabel: page.relativeTime(modelData.timestamp || 0)
                            width: clipboardColumn.width
                            visible: clipboardSearch.matches([
                                modelData.text || "",
                                sourceLabel,
                                modelData.kind === "image" ? qsTr("Image") : ""
                            ])
                            height: visible ? Math.max(clipIconBox.height, clipContent.height, clipActions.height) + 20 : 0

                            Divider {
                                width: parent.width
                                visible: clipRow.index > 0
                            }

                            Item {
                                objectName: "homeClipCopyArea_" + clipRow.modelData.id
                                anchors.left: parent.left
                                anchors.right: clipActions.left
                                anchors.top: parent.top
                                anchors.bottom: parent.bottom
                                TapHandler {
                                    onDoubleTapped: AppController.copyClipboardHistory(clipRow.modelData.id)
                                }
                            }

                            Item {
                                id: clipIconBox
                                anchors.left: parent.left
                                anchors.leftMargin: 4
                                y: 12
                                width: 28; height: 28
                                Icon {
                                    anchors.centerIn: parent
                                    size: 20
                                    name: clipRow.modelData.pinned
                                          ? Icons.pin
                                          : (clipRow.modelData.incoming ? Icons.phone : Icons.laptop)
                                    color: clipRow.modelData.pinned ? Theme.primary : Theme.surfaceContentVariant
                                }
                            }

                            Column {
                                id: clipContent
                                anchors.left: clipIconBox.right
                                anchors.leftMargin: 12
                                anchors.right: clipActions.left
                                anchors.rightMargin: 8
                                y: 10
                                spacing: 4
                                Txt {
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    text: [
                                        clipRow.sourceLabel,
                                        clipRow.timeLabel,
                                        clipRow.modelData.pinned ? qsTr("Pinned") : ""
                                    ].filter(s => s.length > 0).join(" · ")
                                    elide: Text.ElideRight
                                }
                                Txt {
                                    width: parent.width
                                    visible: clipRow.modelData.kind === "text" && Boolean(clipRow.modelData.text)
                                    role: "bodySmall"
                                    text: clipRow.modelData.text || ""
                                    wrapMode: Text.Wrap
                                    maximumLineCount: 3
                                    elide: Text.ElideRight
                                }
                                Rectangle {
                                    visible: clipRow.modelData.kind === "image"
                                    width: Math.min(parent.width, 180)
                                    height: 88
                                    radius: Theme.radiusSm
                                    color: Theme.surfaceContainerLow
                                    border.width: 1
                                    border.color: Theme.outlineVariant
                                    clip: true
                                    Image {
                                        anchors.fill: parent
                                        anchors.margins: 4
                                        source: clipRow.modelData.thumbUrl || clipRow.modelData.imageDataUrl || ""
                                        sourceSize: Qt.size(360, 176)
                                        fillMode: Image.PreserveAspectFit
                                        asynchronous: true
                                        mipmap: true
                                    }
                                }
                            }

                            Row {
                                id: clipActions
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 4
                                IconButton {
                                    visible: page.currentDeviceId.length > 0
                                             && clipRow.modelData.kind === "text"
                                             && Boolean(clipRow.modelData.text)
                                             && AppController.isHandoffText(clipRow.modelData.text)
                                    iconPath: Icons.globe
                                    label: qsTr("Open on phone")
                                    onClicked: {
                                        clipboardSheet.close()
                                        const full = (clipRow.modelData.truncated && clipRow.modelData.id
                                            && typeof AppController.clipboardHistoryText === "function")
                                            ? (AppController.clipboardHistoryText(clipRow.modelData.id) || clipRow.modelData.text)
                                            : clipRow.modelData.text
                                        AppController.openLinkOn(page.currentDeviceId, full)
                                    }
                                }
                                IconButton {
                                    visible: page.currentDeviceId.length > 0
                                    iconPath: Icons.send
                                    label: qsTr("Send to phone")
                                    onClicked: {
                                        clipboardSheet.close()
                                        AppController.sendClipboardHistory(page.currentDeviceId, clipRow.modelData.id)
                                    }
                                }
                                IconButton {
                                    iconPath: Icons.copy
                                    label: qsTr("Copy")
                                    onClicked: AppController.copyClipboardHistory(clipRow.modelData.id)
                                }
                                IconButton {
                                    iconPath: Icons.pin
                                    iconColor: clipRow.modelData.pinned ? Theme.primary : Theme.surfaceContentVariant
                                    label: clipRow.modelData.pinned ? qsTr("Unpin") : qsTr("Pin")
                                    onClicked: AppController.pinClipboardHistory(clipRow.modelData.id, !clipRow.modelData.pinned)
                                }
                                IconButton {
                                    iconPath: Icons.trash
                                    label: qsTr("Delete")
                                    onClicked: AppController.deleteClipboardHistory(clipRow.modelData.id)
                                }
                            }
                        }
                    }
                }
            }
            Txt {
                width: parent.width
                visible: clipboardSearch.query.length > 0 && clipboardColumn.height === 0
                horizontalAlignment: Text.AlignHCenter
                role: "body"
                muted: true
                text: qsTr("Nothing matches “%1”.").arg(clipboardSearch.text.trim())
            }
            Row {
                anchors.right: parent.right
                Button { text: qsTr("Done"); onClicked: clipboardSheet.close() }
            }
        }
    }

    // A quick action. Unavailable actions are dimmed and say what unlocks them.
    /** A paired PC (or a server, #731) rather than a phone or tablet. */
    function isPc(kind, os) {
        return kind === "desktop" || kind === "laptop" || kind === "server"
            || (kind === "unknown" && (os === "windows" || os === "macos" || os === "linux"))
    }

    // A link to open on another PC, from its page (#731).
    OpenLinkSheet { id: pcLinkSheet }

    // Another PC (#432): its status, and sending it files, the clipboard and links, or ringing it.
    component PcHome: Column {
        id: pcHome
        required property string deviceId
        required property string name
        required property string kind
        required property string os
        required property bool online
        required property string path
        required property int rttMs
        required property int battery
        required property bool charging
        required property real lastSeen
        required property bool reconnect

        spacing: Theme.gutter

        // Dropped files go to this PC, as they do to a phone on screen.
        Binding { target: page; property: "currentDeviceId"; value: pcHome.deviceId; when: pcHome.visible; restoreMode: Binding.RestoreNone }
        Binding { target: page; property: "currentDeviceName"; value: pcHome.name; when: pcHome.visible; restoreMode: Binding.RestoreNone }
        Binding {
            target: page
            property: "currentCanReceive"
            value: pcHome.feature("pc.files").state === "available"
                   || (!pcHome.online
                       && pcHome.feature("pc.files").state !== "locked"
                       && pcHome.feature("pc.files").state !== "unsupported")
            when: pcHome.visible
        }

        function feature(id) {
            return AppController.capsRevision >= 0 ? AppController.featureState(deviceId, id) : ({})
        }
        readonly property bool ringing: AppController.ringingDevices.includes(pcHome.deviceId)

        Card {
            width: parent.width
            Row {
                width: parent.width
                spacing: 16

                Rectangle {
                    width: 56
                    height: 56
                    radius: 16
                    color: Theme.primaryContainer
                    Icon {
                        anchors.centerIn: parent
                        name: pcHome.kind === "laptop" ? Icons.laptop : Icons.desktop
                        size: 32
                        color: Theme.primaryContainerContent
                    }
                }

                Column {
                    width: parent.width - 72
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4
                    Txt {
                        width: parent.width
                        role: "title"
                        text: pcHome.name
                        elide: Text.ElideRight
                    }
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        elide: Text.ElideRight
                        text: {
                            let link = pcHome.online
                                ? (pcHome.path === "relay"
                                   ? (pcHome.rttMs >= 1 ? qsTr("Away · %1 ms").arg(pcHome.rttMs) : qsTr("Away"))
                                   : (pcHome.rttMs >= 1 ? qsTr("Connected · %1 ms").arg(pcHome.rttMs) : qsTr("Connected")))
                                : !pcHome.reconnect ? qsTr("Not reconnecting")
                                : (pcHome.lastSeen > 0 ? qsTr("Offline · %1").arg(page.relativeTime(pcHome.lastSeen))
                                                       : qsTr("Offline"))
                            if (pcHome.online && pcHome.battery >= 0 && pcHome.feature("pc.battery").state === "available")
                                link += " · " + (pcHome.charging ? qsTr("%1% · charging").arg(pcHome.battery)
                                                                  : qsTr("%1%").arg(pcHome.battery))
                            return link
                        }
                    }
                }
            }
        }

        Grid {
            id: pcActions
            width: parent.width
            columns: width > 640 ? 3 : 2
            spacing: 12
            readonly property real tileWidth: (width - spacing * (columns - 1)) / columns

            ActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                queueableWhenOffline: true
                title: qsTr("Send files")
                subtitle: ""
                iconPath: Icons.send
                feature: pcHome.feature("pc.files")
                onClicked: page.pickers.open(pcFilePicker, "send_files", null)
                sideIcon: Icons.folder
                sideLabel: qsTr("Send a folder")
                onSideClicked: page.pickers.open(pcFolderPicker, "send_folder", null)
            }
            ActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                title: qsTr("Send clipboard")
                subtitle: ""
                iconPath: Icons.clipboard
                feature: pcHome.feature("pc.clipboard")
                onClicked: AppController.sendClipboard(pcHome.deviceId)
            }
            ActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                queueableWhenOffline: true
                title: qsTr("Open a link")
                subtitle: ""
                iconPath: Icons.openExternal
                feature: pcHome.feature("pc.links")
                onClicked: pcLinkSheet.openFor(pcHome.deviceId, pcHome.name)
            }
            ActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                title: pcHome.ringing ? qsTr("Stop ringing") : qsTr("Ring PC")
                subtitle: ""
                iconPath: Icons.ring
                feature: pcHome.feature("pc.ring")
                active: pcHome.ringing
                onClicked: AppController.ring(pcHome.deviceId, !pcHome.ringing)
            }
        }

        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            visible: pcHome.feature("pc.clipboard").state === "available"
            text: Preferences.autoClipboard
                ? qsTr("What you copy here also goes to %1, and what you copy there comes here.").arg(pcHome.name)
                : qsTr("Sync clipboard is off in Settings, so copies only go over with Send clipboard.")
        }

        TransfersCard { width: parent.width }

        FileDialog {
            id: pcFilePicker
            title: qsTr("Send to %1").arg(pcHome.name)
            fileMode: FileDialog.OpenFiles
            onAccepted: TransferList.send(pcHome.deviceId, selectedFiles.map(url => url.toString()))
        }
        FolderDialog {
            id: pcFolderPicker
            title: qsTr("Send a folder to %1").arg(pcHome.name)
            onAccepted: TransferList.send(pcHome.deviceId, [selectedFolder.toString()])
        }
    }

    // Transfers are app-wide, so a phone's page and another PC's page show the same list.
    component TransfersCard: Card {
        visible: TransferList.count > 0
        Column {
            width: parent.width
            spacing: 4
            Item {
                width: parent.width
                height: Math.max(transfersHeader.height, clearTransfers.height)
                Txt {
                    id: transfersHeader
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    role: "label"
                    muted: true
                    text: qsTr("Transfers")
                }
                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    Button {
                        variant: "text"
                        size: "sm"
                        text: qsTr("Timeline")
                        onClicked: AppController.currentPage = "timeline"
                    }
                    Button {
                        id: clearTransfers
                        visible: TransferList.count > TransferList.active
                        variant: "text"
                        size: "sm"
                        text: qsTr("Clear finished")
                        onClicked: TransferList.clearFinished()
                    }
                }
            }
            TransferRows { width: parent.width }
        }
    }

    // The transfers, newest first: every one, or the latest `limit` and how many more.
    component TransferRows: Column {
        id: rows
        property int limit: -1
        spacing: 4
        Column {
            id: transferList
            width: parent.width
            move: Transition {
                enabled: !Theme.reduceMotion && !page.resizing
                NumberAnimation { properties: "y"; duration: 220; easing.type: Easing.OutCubic }
            }
            add: Transition {
                enabled: !Theme.reduceMotion && !page.resizing
                NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 200 }
            }
            Repeater {
                model: TransferList
                delegate: TransferItem {
                    required property int index
                    width: transferList.width
                    visible: rows.limit < 0 || index < rows.limit
                }
            }
        }
        MoreRows {
            count: rows.limit < 0 ? 0 : TransferList.count - rows.limit
        }
    }

    // Under a list cut short at its size: how many more there are.
    component MoreRows: Txt {
        property int count: 0
        visible: count > 0
        leftPadding: 4
        role: "caption"
        muted: true
        text: qsTr("+%1 more").arg(count)
    }

    component ActionTile: Rectangle {
        id: tile
        property string title
        property string subtitle
        property string iconPath
        property var feature: ({})
        property bool active: false
        property bool accented: false
        property bool deviceOnline: true
        // A second, smaller action in the corner (e.g. "Send a folder").
        property string sideIcon
        property string sideLabel
        property bool sideAlwaysAvailable: false
        property bool playableWhenAddonMissing: false
        property bool queueableWhenOffline: false
        signal clicked
        signal sideClicked
        // The corner button, for a menu under it.
        readonly property Item sideButton: sideBtn

        readonly property bool available: (feature.state === "available"
                                           || feature.state === "partial"
                                           || (playableWhenAddonMissing && feature.state === "locked" && feature.action === "enableAddon")
                                           || (queueableWhenOffline && (!tile.deviceOnline || feature.state === "unknown") && feature.state !== "locked" && feature.state !== "unsupported"))

        height: (tile.subtitle.length > 0 || !tile.available) ? 96 : 82
        activeFocusOnTab: available
        radius: Theme.radiusLg
        color: tile.active
            ? Theme.primary
            : (tile.accented && !Theme.graphite
                ? Qt.tint(Theme.tileColor, Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.14 : 0.10))
                : Theme.tileColor)
        border.width: Theme.focusVisible(tile) ? 2 : ((tile.accented || Theme.graphite) && !Theme.glass ? 1 : 0)
        border.color: Theme.focusVisible(tile)
            ? Theme.primary
            : (tile.accented && !Theme.graphite
                ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.36 : 0.30)
                : (Theme.ambientBlurActive ? Theme.cardBorder : Theme.outlineVariant))
        scale: tap.pressed && available ? Theme.pressScale : 1
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 170; easing.type: Easing.OutBack } }
        GlassRim { radius: tile.radius; visible: Theme.glass && !tile.active && !Theme.focusVisible(tile) }

        Accessible.role: Accessible.Button
        Accessible.name: title
        Accessible.description: available ? subtitle : lock.label
        Accessible.onPressAction: if (tile.available) tile.clicked()
        Keys.onPressed: (event) => {
            if (tile.available && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                tile.clicked()
                event.accepted = true
            }
        }

        readonly property color ink: tile.active ? Theme.primaryContent : Theme.surfaceContent
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: tile.ink
            opacity: tap.pressed && tile.available ? 0.08 : 0
        }
        Column {
            anchors.fill: parent
            anchors.margins: 12
            spacing: 8
            Rectangle {
                objectName: "actionTileIcon"
                anchors.left: parent.left
                width: 32; height: 32
                radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
                color: tile.active
                    ? Qt.rgba(1, 1, 1, 0.18)
                    : (Theme.graphite ? "transparent" : (tile.accented ? Theme.primaryContainer : Theme.secondaryContainer))
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.outlineVariant
                opacity: tile.available ? 1 : 0.55
                Icon {
                    anchors.centerIn: parent
                    size: Theme.iconMd
                    name: tile.iconPath
                    // On (mirroring, sharing): the filled glyph.
                    filled: tile.active
                    color: tile.active
                        ? Theme.primaryContent
                        : (tile.accented && !Theme.graphite ? Theme.primaryContainerContent : Theme.secondaryContainerContent)
                }
            }
            Column {
                width: parent.width
                spacing: 2
                Txt { width: parent.width; text: tile.title; role: "title"; size: 13; elide: Text.ElideRight; color: tile.ink; opacity: tile.available ? 1 : 0.6 }
                Txt { width: parent.width; visible: tile.available && tile.subtitle.length > 0; text: tile.subtitle; role: "caption"; elide: Text.ElideRight; color: tile.ink; opacity: tile.active ? 0.82 : 0.78 }
                // Capabilities unknown until the device has connected once.
                Txt {
                    width: parent.width
                    visible: !tile.available && !lock.visible
                    text: qsTr("When connected")
                    role: "caption"
                    muted: true
                }
                LockChip { id: lock; visible: !tile.available && label.length > 0 && (tile.deviceOnline || tile.feature.action !== "updateApp"); feature: tile.feature }
            }
        }
        HoverHandler { id: hover; cursorShape: tile.available ? Qt.PointingHandCursor : Qt.ArrowCursor }
        TapHandler { id: tap; enabled: tile.available; onTapped: tile.clicked() }
        // On the tile's padding, level with the icon box, and never larger
        // than the tile's own icon.
        IconButton {
            id: sideBtn
            objectName: "actionTileSide"
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            compact: true
            visible: tile.sideIcon.length > 0 && (tile.available || tile.sideAlwaysAvailable)
            iconPath: tile.sideIcon
            label: tile.sideLabel
            iconColor: tile.ink
            onClicked: tile.sideClicked()
        }
    }

    // Debounced 0..=100 slider for a phone setting (media volume, screen brightness).
    component ToggleSlider: Column {
        id: slider
        property string deviceId
        property string toggleId
        property string title
        property string iconPath
        property int phoneValue: 0
        property var feature: ({})
        readonly property bool available: feature.state === "available"
        property int dragValue: -1
        readonly property int shownValue: dragValue >= 0 ? dragValue : Math.max(0, Math.min(100, phoneValue))

        spacing: 4

        Timer {
            id: sendDebounce
            interval: 100
            onTriggered: if (slider.dragValue >= 0) {
                AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(slider.dragValue))
            }
        }
        Timer {
            id: settle
            interval: 400
            onTriggered: if (!dragArea.pressed) slider.dragValue = -1
        }

        Item {
            width: parent.width
            height: 20
            Row {
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: slider.iconPath
                    color: slider.available ? Theme.surfaceContent : Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    muted: !slider.available
                    text: slider.title
                }
            }
            Txt {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                role: "caption"
                muted: true
                text: qsTr("%1%").arg(slider.shownValue)
            }
        }

        FocusScope {
            id: barScope
            width: parent.width
            height: 18
            activeFocusOnTab: slider.available
            Accessible.role: Accessible.Slider
            Accessible.name: slider.title
            Accessible.description: qsTr("%1%").arg(slider.shownValue)
            Accessible.onPressAction: if (slider.available) {
                const next = slider.shownValue >= 80 ? 25 : slider.shownValue + 20
                slider.dragValue = next
                settle.restart()
                AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
            }
            Keys.onPressed: (event) => {
                if (!slider.available) return
                if (event.key === Qt.Key_Left || event.key === Qt.Key_Down) {
                    const next = Math.max(0, slider.shownValue - 5)
                    slider.dragValue = next
                    settle.restart()
                    AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
                    event.accepted = true
                } else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up) {
                    const next = Math.min(100, slider.shownValue + 5)
                    slider.dragValue = next
                    settle.restart()
                    AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(next))
                    event.accepted = true
                }
            }

            readonly property real fraction: slider.shownValue / 100.0

            Rectangle {
                anchors.fill: parent
                anchors.margins: -3
                radius: 6
                color: "transparent"
                border.width: 2
                border.color: Theme.primary
                visible: Theme.focusVisible(barScope)
            }

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: 6
                radius: 3
                color: Theme.surfaceContainerHighest
                border.width: Theme.graphite ? 1 : 0
                border.color: Theme.outlineVariant
                opacity: slider.available ? 1 : 0.45

                Rectangle {
                    id: sliderFill
                    width: parent.width * barScope.fraction
                    height: parent.height
                    radius: parent.radius
                    color: slider.available
                           ? (Theme.graphite ? Theme.surfaceContent : Theme.primary)
                           : Theme.surfaceContentVariant
                    Behavior on width {
                        enabled: !Theme.reduceMotion && !dragArea.pressed
                        NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
                    }
                }
            }

            Rectangle {
                visible: slider.available
                x: Math.max(0, Math.min(barScope.width - width, sliderFill.width - width / 2))
                anchors.verticalCenter: parent.verticalCenter
                width: 14; height: 14; radius: 7
                color: Theme.graphite ? Theme.surfaceContent : Theme.primary
                border.width: Theme.focusVisible(barScope) ? 2 : 0
                border.color: Theme.surface
                scale: dragArea.pressed ? 1.15 : 1.0
                Behavior on scale {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { duration: 150; easing.type: Easing.OutCubic }
                }
            }

            MouseArea {
                id: dragArea
                anchors.fill: parent
                anchors.margins: -4
                enabled: slider.available
                hoverEnabled: true
                cursorShape: slider.available ? Qt.PointingHandCursor : Qt.ArrowCursor
                function levelAt(x) {
                    return Math.round(Math.max(0, Math.min(1, (x - 4) / barScope.width)) * 100)
                }
                onPressed: (mouse) => {
                    settle.stop()
                    slider.dragValue = levelAt(mouse.x)
                    if (!sendDebounce.running) sendDebounce.start()
                }
                onPositionChanged: (mouse) => {
                    if (pressed) {
                        slider.dragValue = levelAt(mouse.x)
                        if (!sendDebounce.running) sendDebounce.start()
                    }
                }
                onReleased: (mouse) => {
                    sendDebounce.stop()
                    const finalVal = levelAt(mouse.x)
                    slider.dragValue = finalVal
                    AppController.setPhoneToggle(slider.deviceId, slider.toggleId, String(finalVal))
                    settle.restart()
                }
                onCanceled: {
                    sendDebounce.stop()
                    slider.dragValue = -1
                }
            }
        }

        LockChip {
            visible: !slider.available && label.length > 0 && slider.feature.action !== "enableToggle"
            feature: slider.feature
            maxWidth: parent.width
        }
    }

    // Nearby devices running LocalSend on the local Wi-Fi network.
    component LocalSendCard: Card {
        id: lsCard
        Column {
            width: parent.width
            spacing: 10
            Item {
                width: parent.width
                height: Math.max(lsHeaderRow.height, lsRefreshBtn.height)
                Row {
                    id: lsHeaderRow
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    StatusDot {
                        anchors.verticalCenter: parent.verticalCenter
                        online: AppController.localsendReceiving
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        role: "label"
                        muted: true
                        text: page.localsendPeers.length > 0
                            ? qsTr("LocalSend nearby · %1").arg(page.localsendPeers.length)
                            : qsTr("LocalSend nearby")
                    }
                }
                Button {
                    id: lsRefreshBtn
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "text"
                    size: "sm"
                    text: qsTr("Refresh")
                    onClicked: AppController.refreshLocalsend()
                }
            }
            LocalSendPeers { width: parent.width }
        }
    }

    // The nearby LocalSend devices with a Send button each, or why there are none.
    component LocalSendPeers: Column {
        spacing: 10
        Txt {
            width: parent.width
            visible: page.localsendPeers.length === 0 || !AppController.localsendReceiving
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: AppController.localsendReceiving
                ? qsTr("Listening for LocalSend devices on your Wi‑Fi network.")
                : qsTr("LocalSend port 53317 is busy on this PC (another LocalSend app may be running).")
        }
        Repeater {
            model: page.localsendPeers
            delegate: Item {
                id: peerRow
                required property var modelData
                required property int index
                width: parent.width
                height: Math.max(36, peerInfoCol.height + 8)

                Row {
                    anchors.fill: parent
                    spacing: 12
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 32; height: 32
                        radius: Theme.graphite ? Theme.radiusSm : 16
                        color: Theme.graphite ? "transparent" : Theme.secondaryContainer
                        border.width: Theme.graphite ? 1 : 0
                        border.color: Theme.outlineVariant
                        Icon {
                            anchors.centerIn: parent
                            size: 20
                            name: peerRow.modelData.deviceType === "mobile" || peerRow.modelData.deviceType === "tablet"
                                ? Icons.phone : Icons.laptop
                            color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
                        }
                    }
                    Column {
                        id: peerInfoCol
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 32 - sendPeerBtn.width - 24
                        spacing: 2
                        Txt {
                            width: parent.width
                            role: "title"
                            size: 14
                            elide: Text.ElideRight
                            text: peerRow.modelData.alias || qsTr("Nearby device")
                        }
                        Txt {
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            elide: Text.ElideRight
                            text: [peerRow.modelData.deviceModel, peerRow.modelData.ip]
                                .filter(s => s && s.length > 0)
                                .join(" · ")
                        }
                    }
                     Button {
                        id: sendPeerBtn
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.send
                        text: qsTr("Send files")
                        onClicked: {
                            localsendFilePicker.targetDeviceId = peerRow.modelData.id
                            page.pickers.open(localsendFilePicker, "localsend", null)
                        }
                    }
                }
            }
        }
    }

    // Inline lightbox preview for notification images.
    NotificationImageSheet {
        id: imagePreviewSheet
    }

    // Arranging Home (#476): Add cards (which also lists the cards on Home),
    // Choose what it shows, the cards' "…" menu, and Undo on a toast.
    HomeGallerySheet {
        id: gallerySheet
        onAdded: (cardId) => page.revealCard(cardId)
    }
    HomeChooseSheet {
        id: chooseSheet
    }
    ContextMenu {
        id: cardMenu
        objectName: "homeCardMenu"
        onChosen: (key) => {
            if (!page.menuController)
                return
            const cardId = page.menuCardId
            page.menuController.runMenu(cardId, key)
            // From the keyboard, focus goes back to the card (unless a sheet opened).
            if (page.menuFromKeyboard) {
                Qt.callLater(() => {
                    const frame = page.arrangeGrid ? page.arrangeGrid.frameOf(cardId) : null
                    if (frame && frame.visible && !gallerySheet.opened && !chooseSheet.opened)
                        frame.forceActiveFocus(Qt.TabFocusReason)
                })
            }
        }
        onOpenedChanged: if (!opened && page.menuController) page.menuController.menuCard = ""
    }
    // The webcam's source, from a phone's Home (#1351).
    ContextMenu {
        id: webcamMenu
        objectName: "homeWebcamMenu"
        // The phone's Home it opened from, and where, for the window list.
        property var home: null
        property Item from: null
        property point at: Qt.point(0, 0)
        property bool fromKeyboard: false
        onChosen: (key) => {
            if (!home)
                return
            home.pickWebcam(key)
            // From the keyboard, focus goes back to the button (the window
            // list opens in its place instead).
            if (fromKeyboard && key !== "windows") {
                Qt.callLater(() => {
                    if (!webcamMenu.opened && webcamMenu.from && webcamMenu.from.visible)
                        webcamMenu.from.forceActiveFocus(Qt.TabFocusReason)
                })
            }
        }
    }
    Toast {
        id: homeToast
        onActionTriggered: {
            if (page.toastUndo === "session")
                Preferences.revertHomeEdit(page.toastDevice)
            else
                Preferences.undoHomeLayout(page.toastDevice)
        }
    }

    // Scrolls an added card into view, and it flashes once.
    function revealCard(cardId) {
        Qt.callLater(() => {
            const frame = page.arrangeGrid ? page.arrangeGrid.frameOf(cardId) : null
            if (!frame)
                return
            const top = frame.mapToItem(column, 0, 0).y
            const room = homeFlick.height
            if (top < homeFlick.contentY || top + Math.min(frame.height, room) > homeFlick.contentY + room)
                homeFlick.contentY = Math.max(0, Math.min(top - Theme.contentPadding, homeFlick.contentHeight - room))
            frame.flash()
        })
    }

    readonly property bool homeOverlayOpen: cardMenu.opened || webcamMenu.opened || gallerySheet.opened || chooseSheet.opened
    Shortcut {
        sequence: "Ctrl+E"
        enabled: page.active && page.canCustomize && !page.homeOverlayOpen
        onActivated: page.toggleCustomize()
    }
    Shortcut {
        sequences: [StandardKey.Undo]
        enabled: page.active && page.editing && !page.arrange.holding && !page.homeOverlayOpen
        onActivated: page.arrange.undo()
    }
    Shortcut {
        sequences: ["Ctrl+Shift+Z", "Ctrl+Y"]
        enabled: page.active && page.editing && !page.arrange.holding && !page.homeOverlayOpen
        onActivated: page.arrange.redo()
    }
    // Esc leaves edit mode when nothing is picked up, dragged or resized
    // (a card in hand takes Esc itself, to go back).
    Shortcut {
        sequence: "Esc"
        enabled: page.active && page.editing && page.arrange.picked.length === 0 && !page.arrange.holding && !page.homeOverlayOpen && !ModalStack.top(page.Window.window)
        onActivated: page.arrange.finishEditing()
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget.startsWith("home:") ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
}
