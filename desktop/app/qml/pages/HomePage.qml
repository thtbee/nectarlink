// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // The picture on the phone shown is on its way (HomeDeviceCard).
    property bool pictureLoading: false
    // The webcam card that asked for the picture last (HomeWebcamCard).
    property Item previewCard: null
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
        if (!HomeDiscovery.localsendEnabled || !HomeDiscovery.localsendPeersJson || HomeDiscovery.localsendPeersJson.length === 0)
            return []
        try {
            return JSON.parse(HomeDiscovery.localsendPeersJson)
        } catch (e) {
            return []
        }
    }

    // Every file and folder picker here opens through this (#1328).
    readonly property PickerOpener pickers: PickerOpener {}

    FileDialog {
        id: localsendFilePicker
        property string targetDeviceId: ""
        // The same, drawn by Qt, for PickerOpener (#1328, #1626).
        readonly property FileDialog drawnByQt: localsendFilePickerQt
        title: qsTr("Send files via LocalSend")
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            if (targetDeviceId.length > 0 && selectedFiles.length > 0)
                TransferList.send(targetDeviceId, selectedFiles.map(url => url.toString()))
        }
    }
    FileDialog {
        id: localsendFilePickerQt
        title: localsendFilePicker.title
        fileMode: FileDialog.OpenFiles
        options: FileDialog.DontUseNativeDialog
        onAccepted: {
            const target = localsendFilePicker.targetDeviceId
            if (target.length > 0 && selectedFiles.length > 0)
                TransferList.send(target, selectedFiles.map(url => url.toString()))
        }
    }

    // What the inline components (and the cards inside a phone's Home) take
    // from the page. They are components of their own, so `page: page` inside
    // one would find its own required `page` property before the page's id.
    QtObject {
        id: homeRefs
        readonly property Item pageItem: page
        readonly property FileDialog localsendFilePicker: localsendFilePicker
        readonly property Flickable homeFlick: homeFlick
        readonly property Item column: column
        readonly property HomeNicknameSheet nicknameSheet: nicknameSheet
        readonly property AppsSheet appsSheet: appsSheet
        readonly property HomeHistorySheet historySheet: historySheet
        readonly property HomeClipboardSheet clipboardSheet: clipboardSheet
        readonly property NotificationAppSheet appSheet: appSheet
        readonly property NotificationImageSheet imagePreviewSheet: imagePreviewSheet
        readonly property HomeGallerySheet gallerySheet: gallerySheet
    }

    // More to scroll at the bottom, while a question stands in the window's corner.
    property real bottomRoom: 0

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
                hiveInvite.hiveSampleAwake.restart()
            }
        }
    }

    onCurrentChanged: {
        if (current >= DeviceList.count) current = 0
        if (AppController.currentDevice !== current)
            AppController.currentDevice = current
        showRow()
    }
    onCurrentDeviceIdChanged: {
        HomeDiscovery.watchHomeSummary(visible ? currentDeviceId : "")
        turnTo(currentDeviceId)
    }
    readonly property bool videoShown: Webcam.phase === "streaming"
    // Another device's page comes from the side its pill is on, and the one
    // before goes to the other, as a picture. Its page is there until then.
    property string turnedTo: ""
    property int shownRow: 0
    property int leavingRow: -1
    property int way: 1
    function turnTo(deviceId) {
        const from = DeviceList.rowOf(turnedTo), to = DeviceList.rowOf(deviceId)
        turnedTo = deviceId
        const glide = pageGlides.glideOf(devicePages)
        if (glide && page.visible && from >= 0 && to >= 0 && from !== to) {
            way = (to > from) !== page.LayoutMirroring.enabled ? 1 : -1
            glide.come(way * Theme.pageTravel, 0)
        }
    }
    function showRow() {
        if (shownRow === current)
            return
        const win = page.Window.window
        const before = page.visible && !videoShown && Theme.pictures && win && win.placing !== true ? deviceRows.itemAt(shownRow) : null
        if (before && before.item) {
            leavingRow = shownRow
            leavingPage.go(before)
        } else {
            leavingPage.stop()
        }
        shownRow = current
    }
    // One of the cards above the device's is done with: it goes, the others
    // close the gap, and then `then`.
    function leaveCard(card, then) { pageGlides.leave(card, then) }
    onVisibleChanged: HomeDiscovery.watchHomeSummary(visible ? currentDeviceId : "")
    Component.onCompleted: shownRow = current
    Component.onDestruction: {
        HomeDiscovery.watchHomeSummary("")
    }
    Connections {
        target: DeviceList
        function onCountChanged() {
            leavingPage.stop()
            if (page.current >= DeviceList.count)
                page.current = Math.max(0, DeviceList.count - 1)
        }
    }

    // Reads the clock again each minute, so "just now" doesn't stay for an hour.
    property int minutesShown: 0
    Timer {
        interval: 60000
        repeat: true
        running: page.visible
        onTriggered: page.minutesShown++
    }
    function relativeTime(unixSeconds) {
        void page.minutesShown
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
            return qsTr("~%n min to full", "", minutes)
        const h = Math.floor(minutes / 60)
        const m = minutes % 60
        return m > 0 ? qsTr("~%1h %2m to full").arg(h).arg(m) : qsTr("~%1h to full").arg(h)
    }

    ScrollRail { flick: homeFlick }
    Flickable {
        id: homeFlick
        anchors.fill: parent
        contentHeight: column.height + Theme.pageTop + Theme.contentPadding + page.bottomRoom
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // The device's page that's left, on its way out: what of it is in view.
        ShaderEffectSource {
            id: leavingPage
            objectName: "homeLeavingPage"
            property real part: 0
            function go(loader) {
                const top = column.y + devicePages.y
                const from = Math.max(0, homeFlick.contentY - top)
                const seen = Math.min(loader.height, homeFlick.contentY + homeFlick.height - top) - from
                if (seen <= 0 || loader.width <= 0) {
                    stop()
                    return
                }
                sourceItem = loader
                sourceRect = Qt.rect(0, from, loader.width, seen)
                width = loader.width
                height = seen
                x = column.x + devicePages.x
                y = top + from
                goes.restart()
                scheduleUpdate()
            }
            function stop() {
                goes.stop()
                sourceItem = null
                page.leavingRow = -1
            }
            live: false
            visible: goes.running
            opacity: 1 - part
            transform: Translate { x: Theme.reduceMotion ? 0 : -page.way * leavingPage.part * Theme.leaveTravel }
            NumberAnimation {
                id: goes
                target: leavingPage
                property: "part"
                from: 0
                to: 1
                duration: Theme.leaveTime
                easing.type: Easing.InQuad
                onFinished: leavingPage.stop()
            }
        }
        Column {
            id: column
            readonly property real maxContentWidth: 1680
            width: Math.min(parent.width - Theme.contentPadding * 2, maxContentWidth)
            x: Math.round((parent.width - width) / 2)
            y: Theme.pageTop
            spacing: Theme.gutter
            // The cards make room for each other. Not with the webcam's picture
            // among them: a video is never drawn into a picture of its own.
            Glides {
                id: pageGlides
                moves: !page.videoShown
            }

            // Gentle "What's new" banner for returning or upgraded users.
            HomeWhatsNewCard {
                id: whatsNewCard
                width: column.width
                page: page
            }

            // A one-time invitation to try Hive, after the What's new card.
            HomeHiveInviteCard {
                id: hiveInvite
                width: column.width
                page: page
            }

            // Card shown when no phone is paired yet (for example after skipping first-run setup).
            HomeNoPhoneCard {
                width: column.width
                page: page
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
                        restColor: Theme.surfaceContainerHigh
                        verbatim: true
                        text: name
                        iconPath: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                        selected: index === page.current
                        onClicked: page.current = index
                    }
                }
            }

            // Keep role bindings on cheap loaders; only the selected row owns a grid.
            Column {
                id: devicePages
                objectName: "homeDevicePages"
                width: parent.width
                visible: DeviceList.count > 0
                Repeater {
                    id: deviceRows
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
                        required property bool removedByPeer
                        required property string proximity
                        required property string proximityReason
                        required property bool notifyHeldAway
                        required property string os
                        active: index === page.shownRow || index === page.leavingRow
                        visible: index === page.shownRow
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
                                removedByPeer: deviceRow.removedByPeer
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
                                removedByPeer: deviceRow.removedByPeer
                            }
                        }
                    }
                }
            }

            HomeStandaloneTransfersCard {
                width: column.width
            }

            LocalSendCard {
                width: column.width
                visible: DeviceList.count === 0 && HomeDiscovery.localsendEnabled && page.localsendPeers.length > 0
            }
        }
    }

    // Files dragged onto the page are sent to the device on screen.
    // Holding Shift while dropping a single document hands it off so it opens
    // with the default app upon arrival.
    DropArea {
        id: drop
        objectName: "homeDrop"
        anchors.fill: parent
        // Not while Home is arranged: a file dropped then does nothing.
        enabled: page.currentCanReceive && !page.editing && DeviceList.count > 0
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
        required property bool removedByPeer
        // What the phone says about being near this PC (#862).
        required property string proximity
        required property string proximityReason
        required property bool notifyHeldAway

        // An iPhone whose app isn't open, and that nobody disconnected here.
        readonly property bool asleep: !home.online && home.reconnect && Iphone.asleep(home.deviceId)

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
            restoreMode: Binding.RestoreNone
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
        readonly property bool canAnimateHero: !Theme.reduceMotion && !page.resizing && home.visible && page.visible
                                               && Qt.application.state === Qt.ApplicationActive
        readonly property bool ringing: Prompts.ringingDevices.includes(home.deviceId)
        // Which player Now playing shows, in the phone card or in its own card
        // (shared with the tray flyout).
        readonly property NowPlayingSelection media: NowPlayingSelection {
            phoneDevice: home.deviceId
        }

        // How the phone is connected, for the phone card's chip and its one-row size.
        function linkIcon() {
            return home.asleep ? Icons.moon
                : !home.online ? Icons.unlink
                : home.path === "usb" || home.path === "usbnet" ? Icons.usb
                : home.path === "bluetooth" ? Icons.bluetooth
                : home.path === "relay" ? Icons.globe
                : Icons.wifi
        }
        // `ms`: the delay to say, for one that isn't the phone's own.
        function linkText(ms) {
            if (!home.online)
                return !home.reconnect ? qsTr("Not reconnecting")
                    : home.asleep ? qsTr("Asleep")
                    : home.lastSeen > 0 ? qsTr("Offline · %1").arg(page.relativeTime(home.lastSeen))
                                        : qsTr("Offline")
            // Seconds of delay say nothing useful, and a round trip of 0 isn't known yet.
            const rtt = ms === undefined ? home.rttMs : ms
            const timed = rtt >= 1 && rtt < 1000
            switch (home.path) {
            case "relay": return timed ? qsTr("Away · %1 ms").arg(rtt) : qsTr("Away")
            case "bluetooth": return qsTr("Bluetooth: notifications, texts and calls")
            case "usbnet": return timed ? qsTr("USB network · %1 ms").arg(rtt) : qsTr("USB network")
            case "usb": return timed ? qsTr("USB · %1 ms").arg(rtt) : qsTr("USB")
            }
            // A direct link while the phone isn't on Wi-Fi but has mobile
            // data: the PC is on the phone's hotspot (#1351).
            if (home.wifiBars < 0 && home.cellBars >= 0)
                return qsTr("Hotspot") + (timed ? qsTr(" · %1 ms").arg(rtt) : "")
            return timed ? qsTr("Wi‑Fi · %1 ms").arg(rtt) : qsTr("Wi‑Fi")
        }
        // The same in a word or two, for where it would be cut.
        function linkWord() {
            if (!home.online)
                return qsTr("Offline")
            return home.path === "bluetooth" ? qsTr("Bluetooth") : home.linkText(0)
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
        // The cards go down for the bar over them, and back up.
        Glides { moves: !page.videoShown }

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
            title: qsTr("Hand off and open on %1").arg(home.name)
            fileMode: FileDialog.OpenFile
            onAccepted: TransferList.sendHandoff(home.deviceId, [selectedFile.toString()])
        }
        FileDialog {
            id: handoffFilePickerQt
            title: handoffFilePicker.title
            fileMode: FileDialog.OpenFile
            options: FileDialog.DontUseNativeDialog
            onAccepted: TransferList.sendHandoff(home.deviceId, [selectedFile.toString()])
        }
        Connections {
            target: AppController
            enabled: home.visible
            function onFilePickerRequested() {
                home.pickFiles()
            }
            function onHandoffFilePickerRequested() {
                page.pickers.open(handoffFilePicker, "handoff", handoffFilePickerQt)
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
                page.pickers.open(webcamVideoPicker, "webcam_video", webcamVideoPickerQt)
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
        FileDialog {
            id: webcamVideoPickerQt
            title: webcamVideoPicker.title
            fileMode: FileDialog.OpenFile
            nameFilters: webcamVideoPicker.nameFilters
            options: FileDialog.DontUseNativeDialog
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
            HomeCallCard {
                id: callFrame
                cardId: "call"
                controller: arrange
                home: home
            }

            // The phone as this PC's webcam.
            HomeWebcamCard {
                id: webcamFrame
                cardId: "webcam"
                controller: arrange
                home: home
                page: homeRefs.pageItem
                column: homeRefs.column
                grid: grid
                homeFlick: homeRefs.homeFlick
            }

            // Files on their way, either way.
            HomeTransfersCard {
                id: transfersFrame
                cardId: "transfers"
                controller: arrange
                arrange: arrange
                page: homeRefs.pageItem
            }

            // The phone: its picture, name and connection.
            HomeDeviceCard {
                id: deviceFrame
                cardId: "device"
                controller: arrange
                home: home
                arrange: arrange
                page: homeRefs.pageItem
                phoneControls: phoneControls
                nicknameSheet: homeRefs.nicknameSheet
            }

            // Quick settings on the phone: the phone's toggles and this PC's
            // (Phone as speaker, Play on phone, Phone sound on this PC) side by
            // side at every size, and Large opens Sound and display (ringer,
            // volume, brightness). Its button opens and closes Sound and display
            // without changing the card's size (#1093).
            HomePhoneControlsCard {
                id: phoneControls
                cardId: "phoneControls"
                controller: arrange
                home: home
                arrange: arrange
                page: homeRefs.pageItem
            }

            // What plays on the phone or this PC, as a card of its own while
            // the phone card is Small; otherwise the player is in the phone card.
            HomeNowPlayingCard {
                id: nowPlayingFrame
                cardId: "nowPlaying"
                controller: arrange
                home: home
                arrange: arrange
                phoneControls: phoneControls
            }

            // Mirror, send, clipboard, find phone, camera and webcam, as chosen.
            HomeQuickActionsCard {
                id: quickFrame
                cardId: "quickActions"
                controller: arrange
                home: home
                arrange: arrange
                appsSheet: homeRefs.appsSheet
                clipboardSheet: homeRefs.clipboardSheet
            }

            // Nearby devices running LocalSend; there only while one is near.
            HomeLocalSendCard {
                id: localSendFrame
                cardId: "localSend"
                controller: arrange
                page: homeRefs.pageItem
                localsendFilePicker: homeRefs.localsendFilePicker
            }

            // Type on phone: its keys go to the phone while it's on.
            HomeTypeOnPhoneCard {
                id: typeOnPhoneCard
                cardId: "typeOnPhone"
                controller: arrange
                home: home
            }

            // The phone's notifications.
            HomeNotificationsCard {
                id: feed
                cardId: "notifications"
                controller: arrange
                home: home
                arrange: arrange
                page: homeRefs.pageItem
                historySheet: homeRefs.historySheet
                appSheet: homeRefs.appSheet
                imagePreviewSheet: homeRefs.imagePreviewSheet
            }

            // The chat with this device (#698): its latest notes or files, and the way in.
            HomeChatCard {
                id: chatHomeCard
                cardId: "chat"
                controller: arrange
                home: home
                page: homeRefs.pageItem
            }

            // Recent timeline items across devices.
            HomeTimelineCard {
                id: timelineHomeCard
                cardId: "timeline"
                controller: arrange
                arrange: arrange
            }
        }

        // ---- Everything hidden ----
        HomeEmptyState {
            arrange: arrange
            grid: grid
            gallerySheet: homeRefs.gallerySheet
        }
    }

    // What one app's notifications do on this PC.
    NotificationAppSheet {
        id: appSheet
    }

    // Set a custom PC-side nickname for a phone.
    HomeNicknameSheet {
        id: nicknameSheet
    }

    readonly property HomeUnencryptedSheet unencryptedAsk: unencryptedSheet
    HomeUnencryptedSheet {
        id: unencryptedSheet
    }

    // Notifications from the last day that are gone from the phone.
    AppsSheet {
        id: appsSheet
    }

    HomeHistorySheet {
        id: historySheet
        page: page
    }

    HomeClipboardSheet {
        id: clipboardSheet
        page: page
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
        required property bool removedByPeer

        spacing: Theme.gutter
        Glides {}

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
            restoreMode: Binding.RestoreNone
        }

        function feature(id) {
            return AppController.capsRevision >= 0 ? AppController.featureState(deviceId, id) : ({})
        }
        readonly property bool ringing: Prompts.ringingDevices.includes(pcHome.deviceId)
        // Its screen is open here, or asked for.
        readonly property bool showsScreen: {
            try {
                return JSON.parse(Mirror.windows).some(w => w.device === pcHome.deviceId && w.phase !== "ended")
            } catch (e) {
                return false
            }
        }

        Card {
            objectName: "pcCard"
            width: parent.width
            color: Theme.homeCardColor
            Row {
                width: parent.width
                spacing: 16

                Rectangle {
                    id: pcPicture
                    anchors.verticalCenter: parent.verticalCenter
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
                    width: parent.width - pcPicture.width - parent.spacing - (pcReconnect.visible ? pcReconnect.width + parent.spacing : 0)
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4
                    Txt {
                        width: parent.width
                        role: "title"
                        text: pcHome.name
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                    }
                    Txt {
                        width: parent.width
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.Wrap
                        elide: Text.ElideNone
                        text: {
                            let link = pcHome.online
                                ? (pcHome.path === "relay"
                                   ? (pcHome.rttMs >= 1 ? qsTr("Away · %1 ms").arg(pcHome.rttMs) : qsTr("Away"))
                                   : (pcHome.rttMs >= 1 ? qsTr("Connected · %1 ms").arg(pcHome.rttMs) : qsTr("Connected")))
                                : !pcHome.reconnect ? qsTr("Not reconnecting")
                                : pcHome.removedByPeer ? qsTr("Removed on %1. Pair again or remove it.").arg(pcHome.name)
                                : (pcHome.lastSeen > 0 ? qsTr("Offline · %1").arg(page.relativeTime(pcHome.lastSeen))
                                                       : qsTr("Offline"))
                            if (pcHome.online && pcHome.battery >= 0 && pcHome.feature("pc.battery").state === "available")
                                link += " · " + (pcHome.charging ? qsTr("%1% · charging").arg(pcHome.battery)
                                                                  : qsTr("%1%").arg(pcHome.battery))
                            return link
                        }
                    }
                }
                Button {
                    id: pcReconnect
                    anchors.verticalCenter: parent.verticalCenter
                    visible: !pcHome.online && !pcHome.reconnect
                    variant: "tonal"
                    size: "sm"
                    text: qsTr("Reconnect")
                    onClicked: AppController.setReconnect(pcHome.deviceId, true)
                }
            }
        }

        Grid {
            id: pcActions
            width: parent.width
            columns: width > 640 ? 3 : 2
            spacing: 12
            readonly property real tileWidth: (width - spacing * (columns - 1)) / columns

            HomeActionTile {
                objectName: "pcScreenTile"
                width: pcActions.tileWidth
                // A Mac doesn't show its screen yet, nor does a server.
                visible: pcHome.os !== "macos" && pcHome.kind !== "server"
                deviceOnline: pcHome.online
                title: qsTr("See its screen")
                subtitle: ""
                iconPath: Icons.desktop
                feature: pcHome.feature("pc.screen")
                active: pcHome.showsScreen
                onClicked: Mirror.start(pcHome.deviceId)
            }
            HomeActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                queueableWhenOffline: true
                title: qsTr("Send files")
                subtitle: ""
                iconPath: Icons.send
                feature: pcHome.feature("pc.files")
                onClicked: page.pickers.open(pcFilePicker, "send_files", pcFilePickerQt)
                sideIcon: Icons.folder
                sideLabel: qsTr("Send a folder")
                onSideClicked: page.pickers.open(pcFolderPicker, "send_folder", pcFolderPickerQt)
            }
            HomeActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                title: qsTr("Send clipboard")
                subtitle: ""
                iconPath: Icons.clipboard
                feature: pcHome.feature("pc.clipboard")
                onClicked: ClipboardOverlays.sendClipboard(pcHome.deviceId)
            }
            HomeActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                queueableWhenOffline: true
                title: qsTr("Open a link")
                subtitle: ""
                iconPath: Icons.openExternal
                feature: pcHome.feature("pc.links")
                onClicked: pcLinkSheet.openFor(pcHome.deviceId, pcHome.name)
            }
            HomeActionTile {
                width: pcActions.tileWidth
                deviceOnline: pcHome.online
                title: pcHome.ringing ? qsTr("Stop ringing") : qsTr("Ring PC")
                subtitle: ""
                iconPath: Icons.ring
                feature: pcHome.feature("pc.ring")
                active: pcHome.ringing
                onClicked: Prompts.ring(pcHome.deviceId, !pcHome.ringing)
            }
        }

        Txt {
            width: parent.width
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            visible: pcHome.feature("pc.clipboard").state === "available"
            text: Preferences.autoClipboard
                ? qsTr("The clipboard syncs with %1.").arg(pcHome.name)
                : qsTr("Sync clipboard is off.")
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
        // The same two, drawn by Qt, for PickerOpener (#1328, #1626).
        FileDialog {
            id: pcFilePickerQt
            title: pcFilePicker.title
            fileMode: FileDialog.OpenFiles
            options: FileDialog.DontUseNativeDialog
            onAccepted: TransferList.send(pcHome.deviceId, selectedFiles.map(url => url.toString()))
        }
        FolderDialog {
            id: pcFolderPickerQt
            title: pcFolderPicker.title
            options: FolderDialog.DontUseNativeDialog
            onAccepted: TransferList.send(pcHome.deviceId, [selectedFolder.toString()])
        }
    }

    // Transfers are app-wide, so a phone's page and another PC's page show the same list.
    component TransfersCard: Card {
        color: Theme.homeCardColor
        visible: TransferList.count > 0
        Column {
            width: parent.width
            spacing: 4
            Glides {}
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
            HomeTransferRows { page: homeRefs.pageItem; width: parent.width }
        }
    }

    // Nearby devices running LocalSend on the local Wi-Fi network.
    component LocalSendCard: Card {
        id: lsCard
        color: Theme.homeCardColor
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
                        online: HomeDiscovery.localsendReceiving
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
                    onClicked: HomeDiscovery.refreshLocalsend()
                }
            }
            HomeLocalSendPeers {
                page: homeRefs.pageItem
                localsendFilePicker: homeRefs.localsendFilePicker
                width: parent.width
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
                homeFlick.contentY = Math.max(0, Math.min(top - Theme.pageTop, homeFlick.contentHeight - room))
            frame.flash()
        })
    }

    // "Show me" for something on Home: its card alone, scrolled to and ringed
    // once (the guide's targets). The phone card, for what is in it or hidden.
    function showTarget(target) {
        if (!target.startsWith("home:") || !page.arrangeGrid)
            return
        const wanted = ({ media: "nowPlaying", mirror: "quickActions", clipboard: "quickActions",
                          transfers: "quickActions", continuity: "quickActions", type_on_phone: "typeOnPhone",
                          phone_controls: "phoneControls" })[target.slice(5)] || "device"
        const frame = page.arrangeGrid.frameOf(wanted)
        page.revealCard(frame && frame.visible ? wanted : "device")
    }
    Connections {
        target: AppController
        enabled: page.visible
        function onHighlightTargetChanged() { page.showTarget(AppController.highlightTarget) }
    }
    // Asked for from another page: once Home is on screen.
    onActiveChanged: if (active) Qt.callLater(() => page.showTarget(AppController.highlightTarget))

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
}
