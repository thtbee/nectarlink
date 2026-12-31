// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// In-app Features Guide page: searchable and filterable reference to every
// NectarLink feature, live capability status when a phone is connected,
// "Show me" navigation, and "Learn more" reader sheet with handbook tabs.
Item {
    id: guide

    property bool active: true
    property string deviceId: ""
    property string deviceName: ""
    property bool deviceOnline: false
    readonly property bool hasConnectedPhone: guide.deviceId !== "" && guide.deviceOnline

    signal showMeRequested(string targetId)
    signal restartWalkthroughRequested()

    property string searchQuery: ""
    property string selectedArea: "all"
    property string activeDocKey: "overview"

    // Another area's features, and another chapter, come from the side theirs is on.
    readonly property int areaPlace: areaChips.findIndex(a => a.id === selectedArea)
    readonly property int docPlace: guideChapters.findIndex(c => c.key === activeDocKey)
    property int _area: 0
    property int _doc: 0
    function _side(further) {
        return (further === (Qt.application.layoutDirection !== Qt.RightToLeft) ? 1 : -1) * Theme.pageTravel
    }
    Glide { id: areaTurn; item: featureList }
    Glide { id: docTurn; item: docBodyFlick }
    onAreaPlaceChanged: {
        areaTurn.come(_side(areaPlace > _area), 0)
        _area = areaPlace
    }
    onDocPlaceChanged: {
        if (readerSheet.opened && readerSheet.entrance === 1)
            docTurn.come(_side(docPlace > _doc), 0)
        _doc = docPlace
    }

    // This PC's switches for that phone, by name.
    property var deviceTogglesMap: ({})

    function openDoc(key) {
        activeDocKey = key
        AppController.openGuideDoc(key)
    }

    component GuideAction: Rectangle {
        id: actionRoot
        readonly property alias hovered: actionHover.hovered
        signal activated()

        activeFocusOnTab: visible && enabled
        Accessible.role: Accessible.Button
        Accessible.onPressAction: {
            if (visible && enabled)
                actionRoot.activated()
        }
        Keys.onPressed: (event) => {
            if (visible && enabled
                && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
                if (!event.isAutoRepeat)
                    actionRoot.activated()
                event.accepted = true
            }
        }

        HoverHandler {
            id: actionHover
            cursorShape: Qt.PointingHandCursor
        }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: {
                if (actionRoot.enabled)
                    actionRoot.activated()
            }
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: actionRoot.radius + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(actionRoot)
        }
    }

    function syncSelectedDevice() {
        let _caps = AppController.capsRevision
        let _toggles = AppController.togglesRevision
        let count = DeviceList.count
        if (count <= 0) {
            deviceOnline = false
            return
        }
        // A phone that was unpaired since isn't the one to show.
        let stillThere = false
        for (let i = 0; i < count; i++) {
            if (DeviceList.deviceIdAt(i) === guide.deviceId)
                stillThere = true
        }
        if (!stillThere)
            guide.deviceId = ""
        let targetId = guide.deviceId.length > 0 ? guide.deviceId : (DeviceList.deviceIdAt(0) || "")
        if (guide.deviceId.length === 0 && targetId.length > 0) {
            guide.deviceId = targetId
            guide.deviceName = DeviceList.deviceNameAt(0) || qsTr("Phone")
        }
        if (targetId !== "") {
            deviceOnline = Boolean(DeviceList.roleAt(DeviceList.rowOf(targetId), "online"))
            let list = AppController.deviceToggles(targetId)
            let next = {}
            for (let i = 0; i < list.length; i++) {
                let entry = list[i]
                if (entry && entry.name !== undefined)
                    next[entry.name] = Boolean(entry.on)
            }
            deviceTogglesMap = next
        }
    }

    onDeviceIdChanged: syncSelectedDevice()
    Component.onCompleted: syncSelectedDevice()

    Connections {
        target: DeviceList
        function onRevisionChanged() { guide.syncSelectedDevice() }
    }
    Connections {
        target: AppController
        function onHasDevicesChanged() { guide.syncSelectedDevice() }
        function onCapsRevisionChanged() { guide.syncSelectedDevice() }
        function onTogglesRevisionChanged() { guide.syncSelectedDevice() }
    }

    readonly property var guideChapters: [
        { key: "overview", label: qsTr("Overview") },
        { key: "setup", label: qsTr("Setup") },
        { key: "permissions", label: qsTr("Permissions") },
        { key: "elevated", label: qsTr("Power levels") },
        { key: "troubleshooting", label: qsTr("Troubleshooting") },
        { key: "privacy", label: qsTr("Privacy") }
    ]

    // The device shown is an iPhone: what it needs differs, and so does what
    // it does without a feature of its own to ask the core about.
    readonly property bool iphone: Iphone.is(guide.deviceId)
    readonly property var iphoneFeatures: ({
        quick_actions: { state: "unsupported", reason: "iphone", feature: "toggles.volume" },
        speaker: { state: "unsupported", reason: "iphoneLater" },
        desk_mode: { state: "unsupported", reason: "iphoneLater" }
    })
    // Why an iPhone doesn't do a feature of the guide, or null when it does.
    function iphoneState(item) {
        if (!guide.iphone || item.localAlways || item.wolCheck)
            return null
        const state = iphoneFeatures[item.id] || (item.capKey && AppController.capsRevision >= 0
            ? AppController.featureState(guide.deviceId, item.capKey) : null)
        return Iphone.out(state) ? state : null
    }
    // What a feature needs: on an iPhone no power level, and never an
    // Android permission.
    function needsFor(item) {
        const state = iphoneState(item)
        if (state !== null)
            return Iphone.words(state, item.capKey)
        if (guide.iphone && ["notifications.mirror", "calls.alerts", "media.phone_control"].indexOf(item.capKey) >= 0)
            return qsTr("iPhone over Bluetooth, in Settings › Devices")
        if (guide.iphone && item.id === "clipboard")
            return qsTr("Clipboard on in Settings › Clipboard. What you copy on the iPhone comes over when you send it.")
        return item.needsLabel
    }

    readonly property var allFeatures: [
        {
            id: "notifications",
            name: qsTr("Notifications"),
            icon: Icons.bell,
            area: "notifications_calls",
            capKey: "notifications.mirror",
            toggleKey: "notifications",
            summary: qsTr("See your phone's notifications here, reply to them and dismiss them."),
            whereLabel: qsTr("Left rail › Notifications"),
            needsLabel: qsTr("Notification access on the phone"),
            targetId: "notifications:main",
            docKey: "notifications"
        },
        {
            id: "messages",
            name: qsTr("Messages"),
            icon: Icons.messages,
            area: "messages",
            capKey: "messages.sms",
            toggleKey: "messages",
            summary: qsTr("Read and send SMS and MMS, and reply to chats from other apps."),
            whereLabel: qsTr("Left rail › Messages"),
            needsLabel: qsTr("SMS and Contacts permissions on phone"),
            targetId: "messages:main",
            docKey: "messages"
        },
        {
            id: "calls",
            name: qsTr("Calls"),
            icon: Icons.call,
            area: "notifications_calls",
            capKey: "calls.alerts",
            toggleKey: "calls",
            summary: qsTr("Answer, decline and make calls here, with your call history and contacts."),
            whereLabel: qsTr("Left rail › Calls"),
            needsLabel: qsTr("Phone, Call Log, and Contacts permissions on phone"),
            targetId: "calls:main",
            docKey: "calls"
        },
        {
            id: "now_playing",
            name: qsTr("Now playing"),
            icon: Icons.music,
            area: "notifications_calls",
            capKey: "media.phone_control",
            toggleKey: "media",
            summary: qsTr("See what's playing on your phone or PC, and control it."),
            whereLabel: qsTr("Home › Now playing"),
            needsLabel: qsTr("Notification access on the phone"),
            targetId: "home:media",
            docKey: ""
        },
        {
            id: "clipboard",
            name: qsTr("Clipboard"),
            icon: Icons.clipboard,
            area: "clipboard_files",
            capKey: "clipboard.pc_to_phone",
            toggleKey: "clipboard",
            summary: qsTr("Sync copied text, images and files, with a clipboard history."),
            whereLabel: qsTr("Home › Send clipboard"),
            needsLabel: qsTr("Clipboard on in Settings › Clipboard. Phone to PC by itself needs Elevated."),
            targetId: "home:clipboard",
            docKey: "clipboard"
        },
        {
            id: "transfers",
            name: qsTr("Send files"),
            icon: Icons.send,
            area: "clipboard_files",
            capKey: "files.send",
            toggleKey: "files",
            summary: qsTr("Send files, folders and links to your phone."),
            whereLabel: qsTr("Home › Send files"),
            needsLabel: qsTr("Files on in Settings › Files"),
            targetId: "home:transfers",
            docKey: "transfers"
        },
        {
            id: "send_queue",
            name: qsTr("Waiting to send"),
            icon: Icons.send,
            area: "clipboard_files",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            localAlways: true,
            summary: qsTr("What you send while your phone is away goes when it's back."),
            whereLabel: qsTr("Top bar › Waiting to send"),
            needsLabel: qsTr("Nothing"),
            targetId: "home:transfers",
            docKey: "transfers"
        },
        {
            id: "photos",
            name: qsTr("Photos"),
            icon: Icons.photo,
            area: "clipboard_files",
            capKey: "files.recent_photos",
            toggleKey: "photos",
            summary: qsTr("Browse your phone's photos and screenshots, copy them or drag them into apps."),
            whereLabel: qsTr("Left rail › Photos"),
            needsLabel: qsTr("Photos permission on the phone"),
            targetId: "photos:main",
            docKey: "photos"
        },
        {
            id: "mirroring",
            name: qsTr("Screen mirroring"),
            icon: Icons.mirror,
            area: "mirroring_apps",
            capKey: "mirroring.view",
            toggleKey: "mirroring",
            summary: qsTr("See your phone's screen in a window here, and use it with this mouse and keyboard."),
            whereLabel: qsTr("Home › Mirror screen"),
            needsLabel: qsTr("Approval on the phone each time. Controlling it needs Assist or Elevated."),
            targetId: "home:mirror",
            docKey: "mirroring"
        },
        {
            id: "app_streams",
            name: qsTr("Apps"),
            icon: Icons.apps,
            area: "mirroring_apps",
            capKey: "mirroring.app_windows",
            toggleKey: "mirroring",
            summary: qsTr("Open the phone's apps on this PC, each in a window of its own."),
            whereLabel: qsTr("Apps"),
            needsLabel: qsTr("Elevated on the phone"),
            targetId: "apps:",
            docKey: "mirroring"
        },
        {
            id: "pc_mirror",
            name: qsTr("PC screen on your phone"),
            icon: Icons.desktop,
            area: "mirroring_apps",
            capKey: "mirror.windows",
            toggleKey: "pc_mirror",
            summary: qsTr("See this PC's screen on your phone, and move its pointer or a laser dot from there."),
            whereLabel: qsTr("Settings › Screen › Share PC screen to phone"),
            needsLabel: qsTr("Paired phone"),
            targetId: "settings:screen",
            docKey: "pc-mirror"
        },
        {
            id: "webcam",
            name: qsTr("Phone as webcam"),
            icon: Icons.video,
            area: "camera_audio",
            capKey: "camera.webcam",
            toggleKey: "webcam",
            summary: qsTr("Use your phone's camera in Zoom, Teams, Meet and OBS, as NectarLink Webcam."),
            whereLabel: qsTr("Home › Phone as webcam"),
            needsLabel: qsTr("Camera permission on the phone, and the virtual camera add-on on this PC"),
            targetId: "settings:camera:webcam",
            docKey: "webcam"
        },
        {
            id: "continuity_camera",
            name: qsTr("Take photo with phone"),
            icon: Icons.camera,
            area: "camera_audio",
            capKey: "camera.continuity",
            toggleKey: "photos",
            summary: qsTr("Take a photo or scan with your phone, pasted into the window you're in."),
            whereLabel: qsTr("Home › Take photo"),
            needsLabel: qsTr("Camera permission on the phone"),
            targetId: "home:continuity",
            docKey: ""
        },
        {
            id: "speaker",
            name: qsTr("Phone as speaker"),
            icon: Icons.speaker,
            area: "camera_audio",
            capKey: "",
            toggleKey: "",
            prefKey: "streamPcAudioToPhone",
            summary: qsTr("Hear what this PC plays from your phone."),
            whereLabel: qsTr("Home › Phone as speaker"),
            needsLabel: qsTr("Stream PC audio to phone in Settings › Sound and media"),
            targetId: "settings:sound:speaker",
            docKey: "speaker"
        },
        {
            id: "recordings",
            name: qsTr("Voice recorder"),
            icon: Icons.mic,
            area: "camera_audio",
            capKey: "files.recordings",
            toggleKey: "recordings",
            summary: qsTr("Record voice notes on your phone, saved on this PC as M4A, MP3, WAV or FLAC."),
            whereLabel: qsTr("Settings › Files › Voice recordings"),
            needsLabel: qsTr("Microphone permission on the phone"),
            targetId: "settings:files:recordings",
            docKey: "recordings"
        },
        {
            id: "deck",
            name: qsTr("Deck"),
            icon: Icons.deck,
            area: "camera_audio",
            capKey: "input.deck",
            toggleKey: "",
            summary: qsTr("Tiles on your phone for this PC's shortcuts, apps, media and macros, with its volume and sound output."),
            whereLabel: qsTr("Left rail › Deck"),
            needsLabel: qsTr("Paired phone"),
            targetId: "deck:main",
            docKey: ""
        },
        {
            id: "desk_mode",
            name: qsTr("Desk clock"),
            icon: Icons.history,
            area: "surfaces",
            capKey: "media.pc_control",
            toggleKey: "media",
            summary: qsTr("A clock on your phone while it stands on your desk."),
            whereLabel: qsTr("Home › Paired PC card › Desk clock"),
            needsLabel: qsTr("Paired PC"),
            targetId: "",
            docKey: ""
        },
        {
            id: "remote_input",
            name: qsTr("Remote input"),
            icon: Icons.laptop,
            area: "input_control",
            capKey: "input.remote",
            toggleKey: "remote_input",
            summary: qsTr("Use your phone as a touchpad, keyboard, media remote and presentation pointer."),
            whereLabel: qsTr("Phone app › Home › Control PC"),
            needsLabel: qsTr("Settings › Control › Remote mouse, keyboard and Deck"),
            targetId: "settings:control",
            docKey: "remote-input"
        },
        {
            id: "type_on_phone",
            name: qsTr("Type on phone"),
            icon: Icons.keyboard,
            area: "input_control",
            capKey: "mirroring.control",
            toggleKey: "mirroring",
            summary: qsTr("Type on your phone with this keyboard, without mirroring its screen."),
            whereLabel: qsTr("Home › Type on phone"),
            needsLabel: qsTr("Assist or Elevated on the phone"),
            targetId: "home:type_on_phone",
            docKey: ""
        },
        {
            id: "quick_actions",
            name: qsTr("Phone controls"),
            icon: Icons.flashlight,
            area: "input_control",
            capKey: "device.find_phone",
            toggleKey: "",
            summary: qsTr("Change Do Not Disturb, the ringer, flashlight, volume, brightness, Wi-Fi and Bluetooth."),
            whereLabel: qsTr("Home › Phone controls"),
            needsLabel: qsTr("Elevated on the phone, for Wi-Fi and Bluetooth only"),
            targetId: "home:phone_controls",
            docKey: "phone-controls"
        },
        {
            id: "shelf",
            name: qsTr("Shelf"),
            icon: Icons.shelf,
            area: "surfaces",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            localAlways: true,
            summary: qsTr("Clipboard history, photos and files. On Windows, it opens from the left or right screen edge."),
            whereLabel: qsTr("Command palette › Open Shelf"),
            needsLabel: qsTr("Nothing"),
            targetId: "settings:clipboard",
            docKey: "shelf"
        },
        {
            id: "nectar_island",
            name: qsTr("Nectar Island"),
            icon: Icons.island,
            area: "surfaces",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            prefKey: "nectarIsland",
            summary: qsTr("A small pill on your screen, or in a Mac's menu bar, for calls, transfers, media and notifications."),
            whereLabel: qsTr("Settings › General › Nectar Island"),
            needsLabel: qsTr("Nectar Island enabled in Settings"),
            targetId: "settings:general:island",
            docKey: ""
        },
        {
            id: "timeline",
            name: qsTr("Timeline"),
            icon: Icons.history,
            area: "surfaces",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            localAlways: true,
            summary: qsTr("Everything that went between your devices: files, photos, clips, links and recordings."),
            whereLabel: qsTr("Top bar › Timeline"),
            needsLabel: qsTr("Nothing"),
            targetId: "timeline:main",
            docKey: "timeline"
        },
        {
            id: "command_palette",
            name: qsTr("Command palette"),
            icon: Icons.search,
            area: "surfaces",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            localAlways: true,
            summary: qsTr("Search actions, contacts, conversations, phone apps and settings from the keyboard."),
            whereLabel: qsTr("Commands (%1)").arg(Format.keys("Ctrl+K")),
            needsLabel: qsTr("Nothing"),
            targetId: Qt.platform.os === "osx" ? "" : "settings:shortcuts:palette",
            docKey: ""
        },
        {
            id: "folder_sync",
            name: qsTr("Synced folders"),
            icon: Icons.folder,
            area: "clipboard_files",
            capKey: "files.storage",
            toggleKey: "storage",
            pcLocal: true,
            summary: qsTr("Keep folders on your phone and this PC the same, one way or both ways."),
            whereLabel: qsTr("Settings › Files › Synced folders"),
            needsLabel: qsTr("Storage access allowed on the phone"),
            targetId: "settings:files:folder_sync",
            docKey: "folder-sync"
        },
        {
            id: "wol",
            name: qsTr("Wake PC"),
            icon: Icons.power,
            area: "automation_network",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            wolCheck: true,
            summary: qsTr("Wake this PC from your phone, with Wake-on-LAN."),
            whereLabel: qsTr("Settings › Lock, unlock and wake › Wake from your phone"),
            needsLabel: Qt.platform.os === "windows"
                ? qsTr("Network adapter with Wake-on-LAN enabled in Windows")
                : qsTr("Network adapter with Wake-on-LAN enabled"),
            targetId: "settings:lock_wake:wol",
            docKey: "wol"
        },
        {
            id: "doctor",
            name: qsTr("Connection Doctor"),
            icon: Icons.bolt,
            area: "automation_network",
            capKey: "",
            toggleKey: "",
            pcLocal: true,
            localAlways: true,
            summary: Qt.platform.os === "windows"
                ? qsTr("Finds why your phone can't connect: firewall, network or router.")
                : Qt.platform.os === "osx"
                    ? qsTr("Finds why your phone can't connect.")
                    : qsTr("Finds why your phone can't connect: firewall, network or router."),
            whereLabel: qsTr("Settings › Connection › Connection Doctor"),
            needsLabel: qsTr("Nothing"),
            targetId: "doctor:open",
            docKey: ""
        }
    ]

    readonly property var areaChips: [
        { id: "all", label: qsTr("All") },
        { id: "notifications_calls", label: qsTr("Notifications and calls") },
        { id: "messages", label: qsTr("Messages") },
        { id: "clipboard_files", label: qsTr("Clipboard and files") },
        { id: "mirroring_apps", label: qsTr("Mirroring and apps") },
        { id: "camera_audio", label: qsTr("Camera and audio") },
        { id: "input_control", label: qsTr("Input and control") },
        { id: "surfaces", label: qsTr("Desktop surfaces") },
        { id: "automation_network", label: qsTr("Automation and network") }
    ]

    readonly property var filteredFeatures: {
        let q = searchQuery.trim().toLowerCase()
        let area = selectedArea
        let out = []
        for (let i = 0; i < allFeatures.length; i++) {
            let item = allFeatures[i]
            if (Qt.platform.os === "osx" && ["deck", "remote_input", "pc_mirror", "wol"].includes(item.id))
                continue
            if (area !== "all" && item.area !== area)
                continue
            if (q !== "") {
                let hay = (item.name + " " + item.summary + " " + item.whereLabel + " " + item.needsLabel).toLowerCase()
                if (hay.indexOf(q) === -1)
                    continue
            }
            out.push(item)
        }
        return out
    }

    function statusForFeature(item) {
        let _caps = AppController.capsRevision
        let _toggles = AppController.togglesRevision
        if (item.localAlways)
            return { label: qsTr("Ready on PC"), tone: "available", visible: true }
        if (item.wolCheck) {
            let st = Diagnostics.wakeState
            if (st === "enabled")
                return { label: qsTr("Ready on PC"), tone: "available", visible: true }
            return { label: qsTr("Off in Settings"), tone: "off", visible: true }
        }
        const iphoneState = guide.iphoneState(item)
        if (iphoneState !== null)
            return { label: Iphone.label(iphoneState), tone: "off", visible: guide.hasConnectedPhone || Iphone.asleep(guide.deviceId) }
        if (item.prefKey && item.prefKey !== "") {
            // On a Mac the Island is also on in the menu bar unless the icon is hidden.
            let on = Boolean(Preferences[item.prefKey])
                || (item.id === "nectar_island" && Qt.platform.os === "osx" && Preferences.menuBarStatus && !Preferences.hideTrayIcon)
            return on
                ? { label: qsTr("Ready on PC"), tone: "available", visible: true }
                : { label: qsTr("Off in Settings"), tone: "off", visible: true }
        }
        if (!guide.hasConnectedPhone)
            return { label: "", tone: "neutral", visible: false }
        if (item.toggleKey && item.toggleKey !== "") {
            if (guide.deviceTogglesMap[item.toggleKey] === false)
                return { label: qsTr("Off in Settings"), tone: "off", visible: true }
        }
        if (item.capKey && item.capKey !== "") {
            // The names AppController.featureState gives (bridge/app.rs).
            let st = AppController.featureState(guide.deviceId, item.capKey)
            let stateName = st ? (st.state || "") : ""
            let actionName = st ? (st.action || "") : ""
            let target = st ? (st.target || "") : ""
            if (stateName === "available")
                return { label: qsTr("Ready"), tone: "available", visible: true }
            if (stateName === "partial")
                return { label: qsTr("Limited"), tone: "basic", visible: true }
            if (stateName === "locked") {
                if (actionName === "enableToggle")
                    return { label: qsTr("Off in Settings"), tone: "off", visible: true }
                if (actionName === "raisePower" && target === "elevated")
                    return { label: qsTr("Needs Elevated"), tone: "basic", visible: true }
                if (actionName === "raisePower")
                    return { label: qsTr("Needs Assist"), tone: "basic", visible: true }
                if (actionName === "updateApp")
                    return { label: qsTr("Needs an update"), tone: "warn", visible: true }
                if (actionName === "allowOnPhone")
                    return { label: qsTr("Allow on phone"), tone: "warn", visible: true }
                if (actionName === "setUpBluetooth")
                    return { label: qsTr("Set up Bluetooth"), tone: "warn", visible: true }
                return { label: qsTr("Needs phone permission"), tone: "warn", visible: true }
            }
            if (stateName === "unsupported")
                return { label: qsTr("Not on this phone"), tone: "off", visible: true }
            // Not known yet: nothing rather than a guess.
            return { label: "", tone: "neutral", visible: false }
        }
        return { label: qsTr("Ready"), tone: "available", visible: true }
    }

    ColumnLayout {
        anchors.fill: parent
        // The same column as the other pages: 22 from the edge, 1040 at most.
        anchors.leftMargin: Theme.contentPadding
        anchors.rightMargin: Math.max(Theme.contentPadding, parent.width - Theme.contentPadding - 1040)
        anchors.topMargin: Theme.pageTop
        anchors.bottomMargin: 20
        spacing: 14

        // C.1 & C.5: Clean header without duplicate "Features guide" heading,
        // with compact "Read the full guide ›" link and "Setup walkthrough" action.
        RowLayout {
            Layout.fillWidth: true
            spacing: 12

            Txt {
                Layout.fillWidth: true
                text: qsTr("What each feature needs, and where to find it.")
                role: "body"
                color: Theme.surfaceContentVariant
                wrapMode: Text.WordWrap
            }

            GuideAction {
                id: fullGuideBtn
                objectName: "fullGuideButton"
                implicitWidth: fullGuideRow.implicitWidth + 16
                implicitHeight: 32
                radius: Theme.radiusSm
                color: fullGuideBtn.hovered
                    ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.12)
                    : "transparent"

                Accessible.name: qsTr("Read the full guide")
                onActivated: guide.openDoc("overview")

                RowLayout {
                    id: fullGuideRow
                    anchors.centerIn: parent
                    spacing: 6

                    Icon {
                        name: Icons.book
                        size: 18
                        color: Theme.primary
                    }

                    Txt {
                        text: qsTr("Read the full guide ›")
                        role: "label"
                        color: Theme.primary
                    }
                }
            }

            Button {
                text: qsTr("Setup walkthrough")
                iconPath: Icons.compass
                variant: "tonal"
                size: "sm"
                Accessible.name: qsTr("Open the 7-step setup walkthrough")
                onClicked: guide.restartWalkthroughRequested()
            }
        }

        // C.2: Single calm banner when no phone is connected
        Rectangle {
            Layout.fillWidth: true
            implicitWidth: 640
            implicitHeight: 42
            radius: Theme.radiusMd
            visible: !guide.hasConnectedPhone
            color: Theme.pageFill(Theme.surfaceContainerLow)
            border.width: 1
            border.color: Theme.outlineVariant

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                spacing: 10

                Icon {
                    name: Icons.phone
                    size: 18
                    color: Theme.primary
                }

                Txt {
                    Layout.fillWidth: true
                    text: qsTr("Connect your phone to see which features are ready")
                    role: "body"
                    color: Theme.surfaceContent
                    elide: Text.ElideRight
                }
            }
        }

        // Search input + area filter chips
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 10

            Rectangle {
                Layout.fillWidth: true
                height: 40
                implicitWidth: 640
                implicitHeight: 40
                radius: Theme.radiusMd
                color: Theme.pageFill(Theme.surfaceContainerLow)
                border.width: searchInput.activeFocus ? 2 : 1
                border.color: searchInput.activeFocus ? Theme.primary : Theme.outlineVariant

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 10

                    Icon {
                        name: Icons.search
                        size: 18
                        color: Theme.surfaceContentVariant
                    }

                    Field {
                        id: searchInput
                        Layout.fillWidth: true
                        font.pixelSize: Theme.textPx(13)
                        Accessible.name: qsTr("Search features guide")
                        onTextChanged: guide.searchQuery = text

                        hint: qsTr("Search by name, place or permission")
                    }

                    IconButton {
                        iconPath: Icons.close
                        iconSize: Theme.iconXs
                        label: qsTr("Clear search")
                        visible: searchInput.text.length > 0
                        onClicked: {
                            searchInput.text = ""
                            guide.searchQuery = ""
                        }
                    }
                }
            }

            Item {
                Layout.fillWidth: true
                implicitHeight: areas.height

                Marker {
                    readonly property Item chip: areaRows.count > guide.areaPlace ? areaRows.itemAt(guide.areaPlace) : null
                    at: chip ? { key: guide.selectedArea, x: chip.x, y: chip.y, width: chip.width, height: chip.height } : null
                    radius: 15
                    color: Theme.secondaryContainer
                    border.width: 1
                    border.color: Theme.primary
                }
                Flow {
                    id: areas
                    width: parent.width
                    spacing: 8

                    Repeater {
                        id: areaRows
                        model: guide.areaChips
                        delegate: GuideAction {
                            id: areaChip
                            required property var modelData
                            readonly property bool selected: guide.selectedArea === modelData.id
                            objectName: "areaChip:" + modelData.id
                            height: 30
                            width: chipText.implicitWidth + 24
                            implicitWidth: chipText.implicitWidth + 24
                            implicitHeight: 30
                            radius: 15
                            color: selected ? "transparent" : Theme.pageFill(Theme.surfaceContainerLow)
                            border.width: selected ? 0 : 1
                            border.color: Theme.outlineVariant

                            Accessible.name: qsTr("Filter by %1").arg(modelData.label)
                            Accessible.checkable: true
                            Accessible.checked: selected
                            onActivated: guide.selectedArea = areaChip.modelData.id

                            Txt {
                                id: chipText
                                anchors.centerIn: parent
                                text: areaChip.modelData.label
                                role: "caption"
                                weight: areaChip.selected ? 600 : 500
                                color: areaChip.selected ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                            }
                        }
                    }
                }
            }
        }

        // Scrollable list of feature cards
        ListView {
            id: featureList
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 12
            boundsBehavior: Flickable.StopAtBounds
            model: guide.filteredFeatures
            // On the list: a Layout would place a sibling as a row of its own.
            ScrollRail { flick: featureList; parent: featureList }

            delegate: Card {
                required property var modelData
                width: featureList.width
                height: implicitHeight
                padding: 16

                readonly property var statusInfo: guide.statusForFeature(modelData)

                ColumnLayout {
                    width: parent.width
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12

                        Rectangle {
                            width: 38
                            height: 38
                            implicitWidth: 38
                            implicitHeight: 38
                            radius: Theme.radiusMd
                            color: Theme.secondaryContainer

                            Icon {
                                anchors.centerIn: parent
                                name: modelData.icon
                                size: 20
                                color: Theme.secondaryContainerContent
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10

                                Txt {
                                    text: modelData.name
                                    role: "title"
                                }

                                // C.2: Live status badge only when phone is connected or feature is PC-local
                                Rectangle {
                                    visible: Boolean(statusInfo.visible && statusInfo.label !== "")
                                    height: 22
                                    width: badgeLabel.implicitWidth + 16
                                    implicitWidth: badgeLabel.implicitWidth + 16
                                    implicitHeight: 22
                                    radius: 11
                                    color: statusInfo.tone === "available"
                                        ? Theme.secondaryContainer
                                        : (statusInfo.tone === "warn"
                                            ? Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.16)
                                            : Theme.surfaceContainerHigh)
                                    border.width: 1
                                    border.color: statusInfo.tone === "available"
                                        ? Theme.primary
                                        : (statusInfo.tone === "warn" ? Theme.warning : Theme.outlineVariant)

                                    Txt {
                                        id: badgeLabel
                                        anchors.centerIn: parent
                                        text: statusInfo.label
                                        role: "caption"
                                        weight: 600
                                        color: statusInfo.tone === "available"
                                            ? Theme.secondaryContainerContent
                                            : (statusInfo.tone === "warn" ? Theme.warning : Theme.surfaceContentVariant)
                                    }
                                }

                                Item { Layout.fillWidth: true }
                            }

                            Txt {
                                Layout.fillWidth: true
                                text: modelData.summary
                                role: "bodySmall"
                                muted: true
                                wrapMode: Text.WordWrap
                            }
                        }

                        // C.3: Quiet tonal "Show me" button + clean text link "Learn more ›"
                        RowLayout {
                            spacing: 10

                            GuideAction {
                                id: showBtn
                                visible: modelData.targetId !== ""
                                objectName: "showMeButton:" + modelData.id
                                implicitWidth: showLabel.implicitWidth + 24
                                implicitHeight: 30
                                radius: Theme.radiusSm
                                color: showBtn.hovered
                                    ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.18)
                                    : Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.10)

                                Accessible.name: qsTr("Show me %1").arg(modelData.name)
                                onActivated: guide.showMeRequested(modelData.targetId)

                                Txt {
                                    id: showLabel
                                    anchors.centerIn: parent
                                    text: qsTr("Show me")
                                    role: "label"
                                    color: Theme.primary
                                }
                            }

                            GuideAction {
                                id: learnBtn
                                visible: modelData.docKey !== ""
                                objectName: "learnMoreButton:" + modelData.id
                                implicitWidth: learnLabel.implicitWidth + 12
                                implicitHeight: 30
                                radius: Theme.radiusSm
                                color: "transparent"

                                Accessible.name: qsTr("Learn more about %1").arg(modelData.name)
                                onActivated: guide.openDoc(modelData.docKey)

                                Txt {
                                    id: learnLabel
                                    anchors.centerIn: parent
                                    text: qsTr("Learn more ›")
                                    role: "label"
                                    color: learnBtn.hovered ? Theme.primary : Theme.surfaceContentVariant
                                }
                            }
                        }
                    }

                    Divider { Layout.fillWidth: true }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 20

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            spacing: 6

                            Txt {
                                Layout.alignment: Qt.AlignTop
                                text: qsTr("Where:")
                                role: "caption"
                                weight: 600
                                muted: true
                            }

                            Txt {
                                Layout.fillWidth: true
                                text: modelData.whereLabel
                                role: "caption"
                                muted: true
                                wrapMode: Text.WordWrap
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            spacing: 6

                            Txt {
                                Layout.alignment: Qt.AlignTop
                                text: qsTr("Needs:")
                                role: "caption"
                                weight: 600
                                muted: true
                            }

                            Txt {
                                Layout.fillWidth: true
                                text: guide.needsFor(modelData)
                                role: "caption"
                                muted: true
                                wrapMode: Text.WordWrap
                            }
                        }
                    }
                }
            }

            // Empty search state
            ColumnLayout {
                anchors.centerIn: parent
                spacing: 8
                visible: guide.filteredFeatures.length === 0

                Txt {
                    Layout.alignment: Qt.AlignHCenter
                    text: qsTr("No matching features")
                    role: "title"
                }

                Txt {
                    Layout.alignment: Qt.AlignHCenter
                    text: qsTr("Try another search term or select All above.")
                    role: "bodySmall"
                    muted: true
                }
            }
        }
    }

    // C.5: In-app reader sheet with topic tab bar for Overview, Setup, Permissions,
    // Power levels, Troubleshooting, and FAQ
    Sheet {
        id: readerSheet
        cardWidth: 640
        // Not a binding: dismissing sets `opened`, which would break it, and
        // the next guide wouldn't open.
        Connections {
            target: AppController
            function onGuideDocOpenChanged() {
                if (AppController.guideDocOpen)
                    readerSheet.open()
                else
                    readerSheet.close()
            }
        }
        Component.onCompleted: {
            if (AppController.guideDocOpen)
                readerSheet.open()
        }
        onOpenedChanged: {
            if (!opened && AppController.guideDocOpen)
                AppController.closeGuideDoc()
        }

        ColumnLayout {
            width: parent.width
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                Rectangle {
                    width: 36
                    height: 36
                    implicitWidth: 36
                    implicitHeight: 36
                    radius: Theme.radiusMd
                    color: Theme.secondaryContainer

                    Icon {
                        anchors.centerIn: parent
                        name: Icons.book
                        size: 20
                        color: Theme.secondaryContainerContent
                    }
                }

                Txt {
                    Layout.fillWidth: true
                    text: AppController.guideDocTitle
                    role: "headline"
                    wrapMode: Text.WordWrap
                }

                IconButton {
                    iconPath: Icons.close
                    label: qsTr("Close guide")
                    onClicked: AppController.closeGuideDoc()
                }
            }

            // Topic tabs inside reader sheet
            Flow {
                Layout.fillWidth: true
                spacing: 6

                Repeater {
                    model: guide.guideChapters
                    delegate: GuideAction {
                        id: chapterTab
                        required property var modelData
                        readonly property bool activeTab: guide.activeDocKey === modelData.key
                        objectName: "chapterTab:" + modelData.key
                        implicitWidth: tabTxt.implicitWidth + 20
                        implicitHeight: 28
                        radius: Theme.pill(height)
                        color: activeTab
                            ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.16)
                            : Theme.surfaceContainerLow
                        border.width: 1
                        border.color: activeTab ? Theme.primary : Theme.outlineVariant

                        Accessible.name: qsTr("Read the chapter %1").arg(modelData.label)
                        Accessible.checkable: true
                        Accessible.checked: activeTab
                        onActivated: guide.openDoc(chapterTab.modelData.key)

                        Txt {
                            id: tabTxt
                            anchors.centerIn: parent
                            text: chapterTab.modelData.label
                            role: "caption"
                            weight: chapterTab.activeTab ? 600 : 500
                            color: chapterTab.activeTab ? Theme.primary : Theme.surfaceContentVariant
                        }
                    }
                }
            }

            Divider { Layout.fillWidth: true }

            Flickable {
                id: docBodyFlick
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(380, docBodyText.implicitHeight + 16)
                contentWidth: width
                contentHeight: docBodyText.implicitHeight + 8
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollRail { flick: docBodyFlick; parent: docBodyFlick }

                Txt {
                    id: docBodyText
                    width: parent.width
                    text: Format.withKeys(AppController.guideDocBody)
                    role: "body"
                    muted: true
                    wrapMode: Text.WordWrap
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                Button {
                    text: qsTr("Close")
                    variant: "tonal"
                    size: "sm"
                    onClicked: AppController.closeGuideDoc()
                }
            }
        }
    }
}
