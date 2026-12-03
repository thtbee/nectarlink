// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Settings: two-pane categorized layout for appearance, general behavior,
// paired devices & permissions, camera & audio, notifications, files & sync,
// shortcuts & rules, storage & privacy, and connection & about.
Item {
    id: page
    property bool active: false
    property string currentSection: "appearance"

    // ---- Search (#522): every row's title and description, in every section ----
    property string searchQuery: ""
    property var searchResults: []
    onSearchQueryChanged: searchResults = findSettings(searchQuery)

    function sectionTitle(id) {
        for (let i = 0; i < categories.length; i++)
            if (categories[i].id === id) return categories[i].title
        return ""
    }

    // Rows are anything with a title and a description (ListRow, SwitchBar...).
    function collectRows(item, section, into) {
        if (!item) return
        if (typeof item.title === "string" && typeof item.description === "string" && item.title.length > 0)
            into.push({ section: section, title: item.title, description: item.description, item: item,
                        keywords: typeof item.searchKeywords === "string" ? item.searchKeywords : "" })
        const kids = item.children
        for (let i = 0; i < kids.length; i++)
            collectRows(kids[i], section, into)
    }

    function findSettings(query) {
        const words = query.toLowerCase().split(/\s+/).filter(w => w.length > 0)
        if (words.length === 0) return []
        const rows = []
        const kids = column.children
        for (let i = 0; i < kids.length; i++) {
            const section = kids[i].settingsSection
            if (typeof section === "string" && section.length > 0)
                collectRows(kids[i], section, rows)
        }
        // Sections by name too, so "camera" finds Camera & Audio.
        for (let i = 0; i < categories.length; i++)
            rows.push({ section: categories[i].id, title: categories[i].title, description: categories[i].subtitle, item: null })
        // Quit NectarLink, at the foot of the rail.
        rows.push({ section: "quit", title: qsTr("Quit NectarLink"),
                    description: qsTr("Stop running on this PC until you open it again"), item: null,
                    keywords: "quit exit close stop shut down " + qsTr("quit exit close stop shut down") })
        const matches = (row) => {
            const text = (row.title + " " + row.description + " " + (row.keywords || "") + " "
                          + sectionTitle(row.section)).toLowerCase()
            return words.every(w => text.indexOf(w) >= 0)
        }
        const seen = {}
        const found = []
        for (let i = 0; i < rows.length && found.length < 12; i++) {
            const key = rows[i].section + "|" + rows[i].title
            if (seen[key] || !matches(rows[i])) continue
            seen[key] = true
            found.push(rows[i])
        }
        return found
    }

    // Opens a result's section, scrolls to its row and flashes it.
    function openResult(result) {
        searchQuery = ""
        searchInput.text = ""
        if (result.section === "quit") {
            page.focusQuit()
            return
        }
        currentSection = result.section
        pendingRow = result.item
        scrollToRow.restart()
    }
    property var pendingRow: null
    Timer {
        id: scrollToRow
        // After the section's own scroll-to-top and fade-in.
        interval: 180
        onTriggered: {
            const row = page.pendingRow
            page.pendingRow = null
            if (!row || !row.visible) return
            const pos = row.mapToItem(column, 0, 0)
            const max = Math.max(0, contentFlickable.contentHeight - contentFlickable.height)
            contentFlickable.contentY = Math.max(0, Math.min(max, pos.y - 24))
            rowFlash.x = pos.x - 6
            rowFlash.y = pos.y - 4
            rowFlash.width = row.width + 12
            rowFlash.height = row.height + 8
            rowFlashAnim.restart()
        }
    }
    property int selectedDeviceIndex: 0
    signal pairRequested

    readonly property bool wideLayout: page.width >= 680

    readonly property var categories: [
        { id: "appearance", title: qsTr("Appearance"), icon: Icons.palette, subtitle: qsTr("Theme, mode & colors") },
        { id: "general", title: qsTr("General"), icon: Icons.laptop, subtitle: qsTr("Startup, clipboard & desktop") },
        { id: "devices", title: qsTr("Devices"), icon: Icons.phone, subtitle: qsTr("Paired phones & permissions") },
        { id: "install_phone", title: qsTr("Install on a phone"), icon: Icons.usb, subtitle: qsTr("The phone app, over a USB cable") },
        { id: "camera_audio", title: qsTr("Camera & Audio"), icon: Icons.video, subtitle: qsTr("Webcam, speaker & calls") },
        { id: "notifications", title: qsTr("Notifications"), icon: Icons.bell, subtitle: qsTr("Do not disturb & app rules") },
        { id: "files_sync", title: qsTr("Files & Sync"), icon: Icons.folder, subtitle: qsTr("Folder sync, storage & recordings") },
        { id: "shortcuts", title: qsTr("Shortcuts & Rules"), icon: Icons.bolt, subtitle: qsTr("Hotkeys & automations") },
        { id: "agents", title: qsTr("AI agents"), icon: Icons.terminal, subtitle: qsTr("Assistants that use your devices") },
        { id: "storage", title: qsTr("Storage & Privacy"), icon: Icons.clipboardList, subtitle: qsTr("History, caches & retention") },
        { id: "connection", title: qsTr("Connection & About"), icon: Icons.wifi, subtitle: qsTr("Doctor, Wake-on-LAN, API & version") },
        { id: "updates", title: qsTr("Updates"), icon: Icons.download, subtitle: qsTr("Checks, channel & what's new") },
        { id: "support", title: qsTr("Community"), icon: Icons.heart, subtitle: qsTr("Discord, news and support") },
        { id: "report", title: qsTr("Report a problem"), icon: Icons.warning, subtitle: qsTr("Tell us what went wrong") }
    ]

    // The languages the app speaks besides the system's ({ code, name }).
    readonly property var languages: { try { return JSON.parse(Preferences.languages()) } catch (e) { return [] } }
    readonly property var activeCategoryObj: {
        for (let i = 0; i < categories.length; i++) {
            if (categories[i].id === page.currentSection)
                return categories[i]
        }
        return categories[0]
    }

    function syncSectionSideEffects() {
        Webcam.setPreviewVisible("settings", page.active && page.currentSection === "camera_audio"
                                 && page.Window.window !== null && page.Window.window.visible
                                 && page.Window.window.visibility !== Window.Minimized)
        if (page.active && (page.currentSection === "storage" || page.currentSection === "appearance"))
            AppController.refreshDataRetention()
    }

    function formatTrigger(t) {
        switch (t) {
        case "phone_connected": return qsTr("When phone connects")
        case "phone_disconnected": return qsTr("When phone disconnects")
        case "phone_moved_away":
        case "phone_walked_away": return qsTr("When phone moves away")
        case "phone_came_back": return qsTr("When phone comes back")
        case "call_ringing": return qsTr("When phone rings")
        case "call_ended": return qsTr("When call ends")
        case "battery_low": return qsTr("When phone battery is low")
        case "battery_charged": return qsTr("When phone is charged")
        default: return (t || "").replace(/_/g, " ")
        }
    }

    function formatAction(a) {
        switch (a) {
        case "lock_pc": return qsTr("Lock this PC")
        case "sleep_pc": return qsTr("Sleep this PC")
        case "pause_pc_media":
        case "pause_media": return qsTr("Pause PC media")
        case "resume_pc_media":
        case "resume_media": return qsTr("Resume PC media")
        case "mute_pc": return qsTr("Mute PC audio")
        case "unmute_pc": return qsTr("Unmute PC audio")
        case "run_command": return qsTr("Run command")
        case "notify":
        case "show_toast": return qsTr("Show notification")
        default: return (a || "").replace(/_/g, " ")
        }
    }

    function formatKeyCombo(event) {
        if (event.key === Qt.Key_Control || event.key === Qt.Key_Shift
            || event.key === Qt.Key_Alt || event.key === Qt.Key_Meta
            || event.key === Qt.Key_unknown)
            return ""
        if (event.key === Qt.Key_Escape || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab)
            return ""
        const mods = []
        if (event.modifiers & Qt.ControlModifier) mods.push("Ctrl")
        if (event.modifiers & Qt.AltModifier) mods.push("Alt")
        if (event.modifiers & Qt.ShiftModifier) mods.push("Shift")
        if (event.modifiers & Qt.MetaModifier) mods.push(Qt.platform.os === "linux" ? "Super" : "Win")
        if (mods.length === 0)
            return ""
        let keyName = ""
        if (event.key === Qt.Key_Space) keyName = "Space"
        else if (event.key >= Qt.Key_A && event.key <= Qt.Key_Z)
            keyName = String.fromCharCode(event.key)
        else if (event.key >= Qt.Key_0 && event.key <= Qt.Key_9)
            keyName = String.fromCharCode(event.key)
        else if (event.key >= Qt.Key_F1 && event.key <= Qt.Key_F12)
            keyName = "F" + (event.key - Qt.Key_F1 + 1)
        if (keyName.length === 0)
            return ""
        return mods.join("+") + "+" + keyName
    }

    // New settings (#656): the sections with some not looked at yet. A
    // section's lose their pill once the user moves on from it.
    readonly property var newSections: {
        let list = []
        try { list = JSON.parse(Preferences.newSettings || "[]") } catch (e) {}
        return list.map((n) => n.section)
    }
    property string visitedSection: ""
    function leaveSection() {
        if (page.visitedSection.length > 0 && page.newSections.indexOf(page.visitedSection) >= 0)
            Preferences.markNewSettingsSeen(page.visitedSection)
        page.visitedSection = page.active ? page.currentSection : ""
    }

    // Whether the desktop shows a tray icon: without one (stock GNOME),
    // closing the window can only quit (#814). Checked again on each visit.
    property bool trayAvailable: AppController.hasTray()

    onActiveChanged: {
        leaveSection()
        syncSectionSideEffects()
        if (active)
            trayAvailable = AppController.hasTray()
    }
    onCurrentSectionChanged: {
        leaveSection()
        contentFlickable.contentY = 0
        syncSectionSideEffects()
        if (!Theme.reduceMotion) {
            column.opacity = 0.35
            sectionTranslate.y = 5
            Qt.callLater(() => sectionAnim.restart())
        } else {
            column.opacity = 1.0
            sectionTranslate.y = 0
        }
    }
    Component.onCompleted: {
        if (active)
            syncSectionSideEffects()
        page.visitedSection = active ? currentSection : ""
        // A link that opened Settings (settings:quit) before this page existed.
        if (AppController.highlightTarget === "settings:quit")
            Qt.callLater(page.focusQuit)
    }
    Component.onDestruction: {
        Webcam.setPreviewVisible("settings", false)
        leaveSection()
    }

    Connections {
        target: page.Window.window
        function onVisibilityChanged() { page.syncSectionSideEffects() }
    }

    Connections {
        target: DeviceList
        function onCountChanged() {
            if (page.selectedDeviceIndex >= DeviceList.count)
                page.selectedDeviceIndex = Math.max(0, DeviceList.count - 1)
        }
    }

    readonly property var retentionSummary: {
        try {
            return JSON.parse(AppController.dataRetentionSummary || "{}")
        } catch (e) {
            return ({})
        }
    }

    function formatRetentionBytes(bytes) {
        const b = Number(bytes || 0)
        const locale = Qt.locale()
        if (b <= 0)
            return qsTr("%1 B").arg(0)
        if (b < 1024)
            return qsTr("%1 B").arg(b)
        if (b < 1024 * 1024)
            return qsTr("%1 KB").arg(Math.max(1, Math.round(b / 1024)))
        if (b < 1024 * 1024 * 1024)
            return qsTr("%1 MB").arg(locale.toString(b / (1024 * 1024), "f", 1))
        if (b < 1024 * 1024 * 1024 * 1024)
            return qsTr("%1 GB").arg(locale.toString(b / (1024 * 1024 * 1024), "f", 1))
        return qsTr("%1 TB").arg(locale.toString(b / (1024 * 1024 * 1024 * 1024), "f", 1))
    }

    visible: active

    readonly property var backupPhones: {
        try { return JSON.parse(PhotoBackup.phones || "[]") } catch (e) { return [] }
    }
    readonly property string backupPhoneIds: backupPhones.map((p) => p.id).join(",")
    readonly property var toggleNames: ({
        notifications: qsTr("Notifications"),
        messages: qsTr("Messages"),
        calls: qsTr("Calls"),
        call_audio: qsTr("Talk through this PC"),
        contacts: qsTr("Contacts"),
        clipboard: qsTr("Clipboard"),
        files: qsTr("Files"),
        links: qsTr("Open links from this phone"),
        recordings: qsTr("Voice recordings"),
        media: qsTr("Media controls"),
        photos: qsTr("Photos"),
        toggles: qsTr("Phone controls"),
        pc_actions: qsTr("Lock, sleep & wake PC"),
        mirroring: qsTr("Screen mirroring"),
        pc_mirror: qsTr("Share PC screen to phone"),
        webcam: qsTr("Webcam"),
        mic: qsTr("Phone as microphone"),
        storage: Qt.platform.os === "windows" ? qsTr("File Explorer integration")
            : Qt.platform.os === "osx" ? qsTr("Finder integration") : qsTr("File manager integration"),
        remote_input: qsTr("Remote mouse, keyboard & Deck"),
        commands: qsTr("Run Deck shell commands"),
        remote_files: qsTr("Remote PC file access"),
        unlock: qsTr("Unlock this PC with the phone")
    })

    readonly property var toggleIcons: ({
        notifications: Icons.bell,
        messages: Icons.messages,
        calls: Icons.call,
        call_audio: Icons.desktop,
        contacts: Icons.person,
        clipboard: Icons.clipboard,
        files: Icons.send,
        links: Icons.openExternal,
        recordings: Icons.mic,
        media: Icons.music,
        photos: Icons.photo,
        toggles: Icons.phone,
        pc_actions: Icons.lock,
        mirroring: Icons.mirror,
        pc_mirror: Icons.laptop,
        webcam: Icons.video,
        mic: Icons.mic,
        storage: Icons.folder,
        remote_input: Icons.deck,
        commands: Icons.terminal,
        remote_files: Icons.globe,
        unlock: Icons.lock
    })

    readonly property var toggleDescriptions: ({
        pc_mirror: qsTr("Allow this phone to view this PC's screen."),
        call_audio: qsTr("Move a call's sound to this PC: its speakers and microphone."),
        commands: qsTr("Only enable for a phone you trust."),
        links: qsTr("Links sent from this phone open in your browser."),
        remote_files: qsTr("Allow this phone to browse and download shared PC files over mobile data."),
        unlock: qsTr("Unlock the lock screen with your fingerprint on the phone. Off by default; asks for an administrator once.")
    })

    readonly property var toggleGroups: [
        {
            title: qsTr("Calls, messages & notifications"),
            keys: ["notifications", "messages", "calls", "call_audio", "contacts"]
        },
        {
            title: qsTr("Files, photos & clipboard"),
            keys: ["clipboard", "links", "files", "photos", "recordings", "storage", "remote_files"]
        },
        {
            title: qsTr("Screen, camera & control"),
            keys: ["media", "toggles", "mirroring", "pc_mirror", "webcam", "pc_actions", "remote_input", "commands"]
        }
    ]

    function groupTogglesFor(allToggles, groupKeys, isLastGroup, allGroupKeys) {
        if (!allToggles || allToggles.length === 0)
            return []
        const res = []
        for (let i = 0; i < groupKeys.length; i++) {
            const k = groupKeys[i]
            for (let j = 0; j < allToggles.length; j++) {
                if (allToggles[j].name === k) {
                    res.push(allToggles[j])
                    break
                }
            }
        }
        if (isLastGroup) {
            for (let j = 0; j < allToggles.length; j++) {
                const name = allToggles[j].name
                if (allGroupKeys.indexOf(name) === -1)
                    res.push(allToggles[j])
            }
        }
        return res
    }

    readonly property var allGroupedKeys: [
        "notifications", "messages", "calls", "call_audio", "contacts",
        "clipboard", "links", "files", "photos", "recordings", "storage", "remote_files",
        "media", "toggles", "mirroring", "pc_mirror", "webcam", "pc_actions", "remote_input", "commands",
        // Its own row at the top of the card.
        "unlock"
    ]

    FolderDialog {
        id: photoBackupFolderPicker
        property string deviceId
        title: qsTr("Back up photos to")
        onAccepted: PhotoBackup.chooseFolder(deviceId, selectedFolder.toString())
    }

    FolderDialog {
        id: folderSyncPcPicker
        title: qsTr("Sync into")
        onAccepted: folderSyncSheet.pcBase = Preferences.localFolder(selectedFolder.toString())
    }

    FolderDialog {
        id: recordingsFolderPicker
        title: qsTr("Save recordings in")
        onAccepted: Preferences.chooseRecordingsFolder(selectedFolder.toString())
    }

    FileDialog {
        id: ringSoundPicker
        title: qsTr("Choose a ring sound")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Sounds (%1)").arg(Preferences.ringSoundPatterns())]
        onAccepted: {
            page.stopRingPreview()
            Preferences.chooseRingSound(selectedFile.toString())
        }
    }

    // The ring sound's Play button turns into Stop while it plays. The
    // preview stops itself after as long as this runs.
    Timer {
        id: ringPreview
        interval: 5000
    }

    function stopRingPreview() {
        if (!ringPreview.running) return
        ringPreview.stop()
        Preferences.stopRingSoundPreview()
    }

    FolderDialog {
        id: receivedFolderPicker
        title: qsTr("Save received files in")
        onAccepted: Preferences.chooseReceivedFolder(selectedFolder.toString())
    }

    // ---- Left Category Navigation Rail (wide windows >= 680px) ----
    Flickable {
        id: categoryRail
        visible: page.wideLayout
        x: Theme.contentPadding
        y: Theme.contentPadding
        width: 232
        height: parent.height - Theme.contentPadding * 2 - quitFooter.height - 9
        contentHeight: railCol.height
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: railCol
            width: parent.width
            spacing: 4
            property string hoveredCategoryId: ""

            Repeater {
                model: page.categories
                delegate: Rectangle {
                    id: navItem
                    required property var modelData
                    readonly property bool selected: page.currentSection === modelData.id
                    readonly property bool isHovered: railCol.hoveredCategoryId === modelData.id && navMouse.containsMouse
                    readonly property color fg: selected && !Theme.fluent
                        ? (Theme.graphite ? Theme.surface : Theme.secondaryContainerContent)
                        : Theme.surfaceContent
                    width: railCol.width
                    height: 42
                    radius: Theme.radiusMd
                    activeFocusOnTab: true
                    color: Theme.fluent
                        ? (navMouse.pressed ? Theme.subtleFillTertiary : (selected || isHovered ? Theme.subtleFillSecondary : "transparent"))
                        : selected
                        ? (Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer)
                        : (isHovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.06 : 0.04) : "transparent")

                    // Fluent: the accent pill of the selected item, as in WinUI's NavigationView.
                    Rectangle {
                        visible: Theme.fluent && navItem.selected
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: 3
                        height: navMouse.pressed ? 10 : 16
                        radius: 1.5
                        color: Theme.primary
                    }
                    border.width: Theme.focusVisible(navItem) ? 2 : (Theme.graphite && selected ? 1 : 0)
                    border.color: Theme.focusVisible(navItem) ? Theme.primary : Theme.outlineVariant

                    Accessible.role: Accessible.PageTab
                    Accessible.name: modelData.title
                    Accessible.selected: selected
                    Accessible.onPressAction: page.currentSection = modelData.id
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            page.currentSection = navItem.modelData.id
                            event.accepted = true
                        }
                    }

                    Row {
                        anchors.left: parent.left
                        anchors.leftMargin: 12
                        anchors.right: navNew.visible ? navNew.left : (navBadge.visible ? navBadge.left : parent.right)
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 12
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 18; height: 18
                            path: navItem.modelData.icon
                            color: navItem.fg
                        }
                        Txt {
                            width: parent.width - 30
                            anchors.verticalCenter: parent.verticalCenter
                            role: "label"
                            size: 13
                            text: navItem.modelData.title
                            color: navItem.fg
                            elide: Text.ElideRight
                        }
                    }

                    NewPill {
                        id: navNew
                        visible: page.newSections.indexOf(navItem.modelData.id) >= 0
                        anchors.right: navBadge.visible ? navBadge.left : parent.right
                        anchors.rightMargin: navBadge.visible ? 6 : 10
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Rectangle {
                        id: navBadge
                        visible: navItem.modelData.id === "devices" && DeviceList.count > 0
                        anchors.right: parent.right
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        height: 20
                        width: Math.max(20, navBadgeTxt.implicitWidth + 10)
                        radius: 10
                        color: navItem.selected
                            ? Qt.rgba(navItem.fg.r, navItem.fg.g, navItem.fg.b, 0.16)
                            : Theme.surfaceContainerHighest
                        Txt {
                            id: navBadgeTxt
                            anchors.centerIn: parent
                            role: "caption"
                            text: String(DeviceList.count)
                            color: navItem.selected ? navItem.fg : Theme.surfaceContentVariant
                        }
                    }

                    MouseArea {
                        id: navMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onContainsMouseChanged: {
                            if (containsMouse)
                                railCol.hoveredCategoryId = navItem.modelData.id
                            else if (railCol.hoveredCategoryId === navItem.modelData.id)
                                railCol.hoveredCategoryId = ""
                        }
                        onClicked: page.currentSection = navItem.modelData.id
                    }
                }
            }
        }
    }

    // ---- Quit, pinned at the foot of the rail (#814) ----
    // The categories scroll above it; it's an action, not a category.
    Rectangle {
        visible: page.wideLayout
        x: categoryRail.x
        y: quitFooter.y - 5
        width: categoryRail.width
        height: 1
        color: Theme.outlineVariant
    }
    Rectangle {
        // On Hive and Glass the rail's footer sits on an opaque surface,
        // not on the comb or the wallpaper.
        visible: page.wideLayout && (Theme.hive || Theme.glass)
        x: quitFooter.x
        y: quitFooter.y
        width: quitFooter.width
        height: quitFooter.height
        radius: quitFooter.radius
        color: Theme.surface
    }
    QuitRow {
        id: quitFooter
        visible: page.wideLayout
        x: categoryRail.x
        y: parent.height - Theme.contentPadding - height
        width: categoryRail.width
    }

    // Search and the settings:quit link find Quit NectarLink: focused and
    // flashed, never quit.
    function focusQuit() {
        if (page.wideLayout) {
            quitFooter.flash()
        } else {
            contentFlickable.contentY = Math.max(0, contentFlickable.contentHeight - contentFlickable.height)
            quitFooterNarrow.flash()
        }
    }

    Rectangle {
        visible: page.wideLayout
        x: categoryRail.x + categoryRail.width + 16
        y: Theme.contentPadding
        width: 1
        height: parent.height - Theme.contentPadding * 2
        color: Theme.outlineVariant
        opacity: 0.6
    }

    // ---- Compact Top Category Pills (narrow windows < 680px) ----
    // They wrap onto more lines rather than scroll sideways: a tiling window
    // manager can make the window narrower than its minimum, and a sideways
    // strip can't be scrolled with a mouse wheel, so the last pills were out
    // of reach.
    Item {
        id: compactCategoryBar
        visible: !page.wideLayout
        x: Theme.contentPadding
        y: 12
        width: parent.width - Theme.contentPadding * 2
        height: compactRow.implicitHeight

        Flow {
            id: compactRow
            width: parent.width
            spacing: 6
            Repeater {
                model: page.categories
                delegate: Rectangle {
                    id: compactTab
                    required property var modelData
                    readonly property bool selected: page.currentSection === modelData.id
                    readonly property color fg: selected
                        ? (Theme.graphite ? Theme.surface : Theme.secondaryContainerContent)
                        : Theme.surfaceContent
                    height: 34
                    width: compactTabRow.implicitWidth + 22
                    radius: Theme.pill(height)
                    activeFocusOnTab: true
                    Accessible.role: Accessible.PageTab
                    Accessible.name: modelData.title
                    Accessible.selected: selected
                    Accessible.onPressAction: page.currentSection = modelData.id
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            page.currentSection = compactTab.modelData.id
                            event.accepted = true
                        }
                    }
                    color: selected
                        ? (Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer)
                        : Theme.surfaceContainerHigh
                    border.width: Theme.focusVisible(compactTab) ? 2 : (Theme.graphite ? 1 : 0)
                    border.color: Theme.focusVisible(compactTab) ? Theme.primary : Theme.outlineVariant
                    Row {
                        id: compactTabRow
                        anchors.centerIn: parent
                        spacing: 6
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 15; height: 15
                            path: compactTab.modelData.icon
                            color: compactTab.fg
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "label"
                            size: 12
                            text: compactTab.modelData.title
                            color: compactTab.fg
                        }
                        NewPill {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: page.newSections.indexOf(compactTab.modelData.id) >= 0
                        }
                    }
                    HoverHandler { cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: page.currentSection = compactTab.modelData.id }
                }
            }
        }
    }

    // ---- Right Content Pane ----
    ScrollRail { flick: contentFlickable }
    Flickable {
        id: contentFlickable
        x: page.wideLayout ? (categoryRail.x + categoryRail.width + 33) : 0
        y: page.wideLayout ? 0 : (compactCategoryBar.y + compactCategoryBar.height + 8)
        width: parent.width - x
        height: parent.height - y
        contentHeight: column.height + Theme.contentPadding * 2
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // A found row flashes once (#522).
        Rectangle {
            id: rowFlash
            parent: column
            z: 10
            radius: Theme.radiusMd
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            opacity: 0
            SequentialAnimation {
                id: rowFlashAnim
                NumberAnimation { target: rowFlash; property: "opacity"; to: 1; duration: Theme.reduceMotion ? 0 : 120 }
                PauseAnimation { duration: 900 }
                NumberAnimation { target: rowFlash; property: "opacity"; to: 0; duration: Theme.reduceMotion ? 0 : 400 }
            }
        }

        Column {
            id: column
            width: Math.min(840, contentFlickable.width - Theme.contentPadding * 2)
            x: Math.max(Theme.contentPadding, Math.round((contentFlickable.width - width) / 2))
            y: Theme.contentPadding
            spacing: Theme.gutter
            transform: Translate { id: sectionTranslate; y: 0 }

            ParallelAnimation {
                id: sectionAnim
                NumberAnimation {
                    target: column
                    property: "opacity"
                    from: 0.45
                    to: 1.0
                    duration: 120
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: sectionTranslate
                    property: "y"
                    from: 5
                    to: 0
                    duration: 135
                    easing.type: Easing.OutCubic
                }
            }

            // Search across every section (#522).
            Rectangle {
                id: searchBox
                width: parent.width
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: searchInput.activeFocus ? 2 : 1
                border.color: searchInput.activeFocus ? Theme.primary : Theme.outlineVariant
                Icon {
                    id: searchIconSettings
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    width: 18; height: 18
                    path: Icons.search
                    color: Theme.surfaceContentVariant
                }
                TextInput {
                    id: searchInput
                    anchors.left: searchIconSettings.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.pixelSize: 14
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Accessible.name: qsTr("Search settings")
                    onTextChanged: page.searchQuery = text
                    Keys.onReturnPressed: if (page.searchResults.length > 0) page.openResult(page.searchResults[0])
                    Keys.onEnterPressed: if (page.searchResults.length > 0) page.openResult(page.searchResults[0])
                    Keys.onEscapePressed: text = ""
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: Theme.hintShown(searchInput)
                        role: "body"
                        muted: true
                        text: qsTr("Search settings")
                    }
                }
            }
            Card {
                width: parent.width
                visible: page.searchQuery.trim().length > 0
                Column {
                    width: parent.width
                    Txt {
                        visible: page.searchResults.length === 0
                        width: parent.width
                        topPadding: 8
                        bottomPadding: 8
                        role: "body"
                        muted: true
                        text: qsTr("No setting matches \"%1\".").arg(page.searchQuery.trim())
                    }
                    Repeater {
                        model: page.searchResults
                        delegate: Rectangle {
                            id: resultRow
                            required property var modelData
                            required property int index
                            width: parent.width
                            height: resultText.implicitHeight + 16
                            radius: Theme.radiusMd
                            color: resultMouse.containsMouse ? Theme.subtleFillSecondary : "transparent"
                            activeFocusOnTab: true
                            Accessible.role: Accessible.Button
                            Accessible.name: modelData.section === "quit"
                                ? modelData.title : modelData.title + ", " + page.sectionTitle(modelData.section)
                            Keys.onReturnPressed: page.openResult(modelData)
                            Keys.onSpacePressed: page.openResult(modelData)
                            Column {
                                id: resultText
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 2
                                Txt { width: parent.width; role: "label"; text: resultRow.modelData.title; elide: Text.ElideRight }
                                Txt {
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: resultRow.modelData.section === "quit"
                                        ? resultRow.modelData.description
                                        : page.sectionTitle(resultRow.modelData.section)
                                          + (resultRow.modelData.item && resultRow.modelData.description.length > 0
                                             ? " · " + resultRow.modelData.description : "")
                                }
                            }
                            MouseArea {
                                id: resultMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: page.openResult(resultRow.modelData)
                            }
                        }
                    }
                }
            }

            // Section Title Header
            Item {
                width: parent.width
                height: Math.max(sectionHeaderTitleTxt.implicitHeight, pairNewHeaderBtn.visible ? pairNewHeaderBtn.height : 0)
                Txt {
                    id: sectionHeaderTitleTxt
                    anchors.left: parent.left
                    anchors.right: pairNewHeaderBtn.visible ? pairNewHeaderBtn.left : parent.right
                    anchors.rightMargin: pairNewHeaderBtn.visible ? 12 : 0
                    anchors.verticalCenter: parent.verticalCenter
                    text: page.activeCategoryObj.title
                    role: "headline"
                    elide: Text.ElideRight
                }
                Button {
                    id: pairNewHeaderBtn
                    visible: page.currentSection === "devices"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    iconPath: Icons.plus
                    text: qsTr("Pair a new device")
                    onClicked: page.pairRequested()
                }
            }

            // ================================================================
            // 1. APPEARANCE
            // ================================================================
            Column {
                readonly property string settingsSection: "appearance"
                visible: page.currentSection === "appearance"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            title: qsTr("Theme")
                            Segmented {
                                options: [
                                    { value: "hive", label: qsTr("Hive") },
                                    { value: "bloom", label: qsTr("Bloom") },
                                    { value: "glass", label: qsTr("Glass") },
                                    { value: "graphite", label: qsTr("Graphite") },
                                    { value: "fluent", label: qsTr("Fluent") }
                                ]
                                value: Theme.hive ? "hive" : (Theme.glass ? "glass" : Preferences.theme)
                                onPicked: (value) => Preferences.theme = value
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.moon
                            title: qsTr("Mode")
                            Segmented {
                                options: [
                                    { value: "system", label: qsTr("System") },
                                    { value: "light", label: qsTr("Light") },
                                    { value: "dark", label: qsTr("Dark") }
                                ]
                                value: Preferences.colorMode
                                onPicked: (value) => Preferences.colorMode = value
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            title: qsTr("App size")
                            description: qsTr("Makes text and everything else bigger. Applies when you restart NectarLink.")
                            Segmented {
                                options: [
                                    { value: 100, label: "100%" },
                                    { value: 110, label: "110%" },
                                    { value: 125, label: "125%" },
                                    { value: 150, label: "150%" }
                                ]
                                value: Preferences.uiScale
                                onPicked: (value) => Preferences.uiScale = value
                            }
                        }
                        // Hive's colors are fixed, and Fluent follows Windows' accent: no seed to pick.
                        Divider { width: parent.width; visible: !Theme.graphite && !Theme.hive && !Theme.fluent }
                        ListRow {
                            id: colorRow
                            width: parent.width
                            visible: !Theme.graphite && !Theme.hive && !Theme.fluent
                            stackBelow: true
                            iconPath: Icons.colorSwatch
                            title: qsTr("Color")
                            Column {
                                id: colorControl
                                width: Math.max(
                                    swatchesRow.implicitWidth,
                                    phonePillsRow.implicitWidth
                                )
                                spacing: 8

                                Row {
                                    id: swatchesRow
                                    anchors.right: colorRow.stackTrailing ? undefined : parent.right
                                    spacing: 8

                                    // Wallpaper swatch
                                    Rectangle {
                                        id: wallpaperSwatch
                                        readonly property bool selected: Preferences.seed === "wallpaper"
                                        readonly property var wallpaperPalette: Theme.wallpaperSeed
                                            ? Theme.wallpaperSeed[Theme.dark ? "dark" : "light"] : null
                                        width: 28; height: 28; radius: 14
                                        activeFocusOnTab: true
                                        color: wallpaperPalette ? wallpaperPalette.primary : Theme.surfaceContainerHighest
                                        border.width: selected || Theme.focusVisible(wallpaperSwatch) ? 2 : 0
                                        border.color: Theme.focusVisible(wallpaperSwatch) ? Theme.primary : Theme.surfaceContent
                                        Accessible.role: Accessible.RadioButton
                                        Accessible.name: qsTr("Wallpaper")
                                        Accessible.checked: selected
                                        Accessible.onPressAction: Preferences.seed = "wallpaper"
                                        Keys.onPressed: (event) => {
                                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                                Preferences.seed = "wallpaper"
                                                event.accepted = true
                                            }
                                        }
                                        Icon {
                                            anchors.centerIn: parent
                                            width: 14; height: 14
                                            stroke: 2
                                            path: Icons.photo
                                            color: wallpaperSwatch.wallpaperPalette ? wallpaperSwatch.wallpaperPalette.onPrimary : Theme.surfaceContent
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: Preferences.seed = "wallpaper" }
                                    }

                                    // Preset seeds
                                    Repeater {
                                        model: Object.keys(Tokens.data.themes.bloom.seeds)
                                        delegate: Rectangle {
                                            id: swatch
                                            required property string modelData
                                            readonly property bool selected: Preferences.seed === modelData
                                                || (!Theme.isPhoneSeed && !Theme.isArtworkSeed && Preferences.seed !== "wallpaper" && Theme.seed === modelData)
                                            width: 28; height: 28; radius: 14
                                            activeFocusOnTab: true
                                            color: Tokens.data.themes.bloom.seeds[modelData].seed
                                            border.width: selected || Theme.focusVisible(swatch) ? 2 : 0
                                            border.color: Theme.focusVisible(swatch) ? Theme.primary : Theme.surfaceContent
                                            Accessible.role: Accessible.RadioButton
                                            Accessible.name: modelData.charAt(0).toUpperCase() + modelData.slice(1)
                                            Accessible.checked: selected
                                            Accessible.onPressAction: Preferences.seed = modelData
                                            Keys.onPressed: (event) => {
                                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                                    Preferences.seed = swatch.modelData
                                                    event.accepted = true
                                                }
                                            }
                                            Icon {
                                                anchors.centerIn: parent
                                                width: 14; height: 14
                                                stroke: 2
                                                path: Icons.check
                                                color: "white"
                                                visible: swatch.selected
                                            }
                                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: Preferences.seed = swatch.modelData }
                                        }
                                    }

                                    // Compact inline AMOLED toggle shown inside the Color row when Black seed is selected
                                    Rectangle {
                                        id: inlineAmoledPill
                                        visible: !Theme.graphite && Preferences.seed === "black"
                                        height: 28
                                        width: inlineAmoledRow.implicitWidth + 16
                                        radius: 14
                                        color: Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh
                                        border.width: Theme.glass || Preferences.amoled ? 1 : 0
                                        border.color: Preferences.amoled ? Theme.primary : Theme.cardBorder

                                        Row {
                                            id: inlineAmoledRow
                                            anchors.centerIn: parent
                                            spacing: 6

                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                role: "caption"
                                                weight: 600
                                                text: qsTr("AMOLED")
                                                color: Preferences.amoled ? Theme.primary : Theme.surfaceContentVariant
                                            }

                                            Toggle {
                                                anchors.verticalCenter: parent.verticalCenter
                                                scale: 0.78
                                                checked: Preferences.amoled
                                                label: qsTr("Pure black (AMOLED)")
                                                onToggled: (on) => Preferences.amoled = on
                                            }
                                        }
                                    }
                                }

                                // Dynamic pills row: Playing media artwork + paired phone color pills
                                Row {
                                    id: phonePillsRow
                                    anchors.right: colorRow.stackTrailing ? undefined : parent.right
                                    spacing: 8

                                    // Media artwork dynamic sync pill
                                    Rectangle {
                                        id: artworkSwatch
                                        readonly property bool selected: Theme.isArtworkSeed
                                        readonly property var artworkPalette: Theme.artworkSeed
                                            ? Theme.artworkSeed[Theme.dark ? "dark" : "light"] : null
                                        height: 28
                                        width: artworkSwatchRow.implicitWidth + 14
                                        radius: Theme.pill(height)
                                        activeFocusOnTab: true
                                        color: selected ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                                        border.width: selected || Theme.focusVisible(artworkSwatch) ? 2 : 0
                                        border.color: Theme.focusVisible(artworkSwatch) ? Theme.primary : Theme.surfaceContent
                                        Accessible.role: Accessible.RadioButton
                                        Accessible.name: qsTr("Media artwork")
                                        Accessible.checked: selected
                                        Accessible.onPressAction: Preferences.seed = "artwork"
                                        Keys.onPressed: (event) => {
                                            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                                Preferences.seed = "artwork"
                                                event.accepted = true
                                            }
                                        }
                                        Row {
                                            id: artworkSwatchRow
                                            anchors.centerIn: parent
                                            spacing: 6
                                            Rectangle {
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: 18; height: 18; radius: 9
                                                color: Theme.artworkSeed && Theme.artworkSeed.seed
                                                    ? Theme.artworkSeed.seed
                                                    : (artworkSwatch.artworkPalette ? artworkSwatch.artworkPalette.primary : Theme.primary)
                                                Icon {
                                                    anchors.centerIn: parent
                                                    width: 11; height: 11
                                                    stroke: 2
                                                    path: Icons.music
                                                    color: "white"
                                                }
                                            }
                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                role: "label"
                                                size: 12
                                                text: qsTr("Media artwork")
                                                color: artworkSwatch.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                                            }
                                        }
                                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                                        TapHandler { onTapped: Preferences.seed = "artwork" }
                                    }

                                    Repeater {
                                        model: Theme.phoneSeeds
                                        delegate: Rectangle {
                                            id: phoneSwatch
                                            required property var modelData
                                            required property int index
                                            readonly property bool selected: Preferences.seed === modelData.key
                                                || (Preferences.seed === "phone" && index === 0)
                                                || (modelData.id.length > 0 && Preferences.seed === "phone:" + modelData.id)
                                            readonly property var phonePalette: modelData.scheme
                                                ? modelData.scheme[Theme.dark ? "dark" : "light"] : null
                                            height: 28
                                            width: phoneSwatchRow.implicitWidth + 14
                                            radius: Theme.pill(height)
                                            activeFocusOnTab: true
                                            color: selected ? Theme.secondaryContainer : Theme.surfaceContainerHigh
                                            border.width: selected || Theme.focusVisible(phoneSwatch) ? 2 : 0
                                            border.color: Theme.focusVisible(phoneSwatch) ? Theme.primary : Theme.surfaceContent
                                            Accessible.role: Accessible.RadioButton
                                            Accessible.name: modelData.label
                                            Accessible.checked: selected
                                            Accessible.onPressAction: Preferences.seed = modelData.key
                                            Keys.onPressed: (event) => {
                                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                                    Preferences.seed = phoneSwatch.modelData.key
                                                    event.accepted = true
                                                }
                                            }
                                            Row {
                                                id: phoneSwatchRow
                                                anchors.centerIn: parent
                                                spacing: 6
                                                Rectangle {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    width: 18; height: 18; radius: 9
                                                    color: phoneSwatch.modelData.scheme && phoneSwatch.modelData.scheme.seed
                                                        ? phoneSwatch.modelData.scheme.seed
                                                        : (phoneSwatch.phonePalette ? phoneSwatch.phonePalette.primary : Theme.primary)
                                                    Icon {
                                                        anchors.centerIn: parent
                                                        width: 11; height: 11
                                                        stroke: 2
                                                        path: Icons.phone
                                                        color: "white"
                                                    }
                                                }
                                                Txt {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    role: "label"
                                                    size: 12
                                                    text: phoneSwatch.modelData.label
                                                    color: phoneSwatch.selected ? Theme.secondaryContainerContent : Theme.surfaceContent
                                                }
                                            }
                                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: Preferences.seed = phoneSwatch.modelData.key }
                                        }
                                    }
                                }
                            }
                        }
                        Divider { width: parent.width; visible: Theme.hive || appearanceBottomPair.visible }

                        // Hive: the comb's motion instead of Mica (Hive keeps its own colors).
                        ListRow {
                            width: parent.width
                            visible: Theme.hive
                            iconPath: Icons.sparkle
                            title: qsTr("Animated comb")
                            description: AppController.reduceMotion
                                ? (Qt.platform.os === "windows"
                                    ? qsTr("Still while animations are off in Windows.")
                                    : qsTr("Still while animations are off in system settings."))
                                : (AppController.powerSaver
                                    ? qsTr("Still while energy saver is on.")
                                    : qsTr("The honeycomb breathes and pulses."))
                            Toggle {
                                label: qsTr("Animated comb")
                                checked: Preferences.combMotion
                                onToggled: (on) => Preferences.combMotion = on
                            }
                        }

                        // Side-by-side when Graphite Dark shows Pure Black + Mica backdrop
                        Item {
                            id: appearanceBottomPair
                            readonly property bool showGraphiteAmoled: Theme.graphite && Theme.dark
                            // Fluent always uses Mica, so there's nothing to switch.
                            readonly property bool showMica: Qt.platform.os === "windows" && !Theme.fluent
                                && !!Window.window && Window.window.systemBackdropSupported === true
                            visible: !Theme.hive && (showMica || showGraphiteAmoled)
                            width: parent.width
                            readonly property bool splitCols: showGraphiteAmoled && showMica && width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: !showGraphiteAmoled
                                ? (showMica ? micaRow.implicitHeight : 0)
                                : (!showMica
                                    ? graphiteAmoledRow.implicitHeight
                                    : (splitCols
                                        ? Math.max(graphiteAmoledRow.implicitHeight, micaRow.implicitHeight)
                                        : (graphiteAmoledRow.implicitHeight + 1 + micaRow.implicitHeight)))

                            ListRow {
                                id: graphiteAmoledRow
                                visible: appearanceBottomPair.showGraphiteAmoled
                                x: 0
                                y: appearanceBottomPair.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: appearanceBottomPair.colWidth
                                iconPath: Icons.moon
                                title: qsTr("Pure black (AMOLED)")
                                description: qsTr("Pitch-black #000000 surfaces.")
                                Toggle {
                                    checked: Preferences.amoled
                                    label: qsTr("Pure black (AMOLED)")
                                    onToggled: (on) => Preferences.amoled = on
                                }
                            }

                            Rectangle {
                                visible: appearanceBottomPair.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: appearanceBottomPair.showGraphiteAmoled && appearanceBottomPair.showMica && !appearanceBottomPair.splitCols
                                y: graphiteAmoledRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: micaRow
                                visible: appearanceBottomPair.showMica
                                x: appearanceBottomPair.splitCols ? (parent.width - width) : 0
                                y: !appearanceBottomPair.showGraphiteAmoled
                                    ? 0
                                    : (appearanceBottomPair.splitCols
                                        ? Math.round((parent.height - height) / 2)
                                        : (graphiteAmoledRow.implicitHeight + 1))
                                width: appearanceBottomPair.colWidth
                                iconPath: Icons.desktop
                                title: qsTr("Mica backdrop")
                                description: Qt.platform.os === "windows"
                                    ? qsTr("Tint window with desktop wallpaper.")
                                    : qsTr("Only on Windows 11.")
                                opacity: Qt.platform.os === "windows" ? 1.0 : 0.5
                                Toggle {
                                    label: qsTr("Mica backdrop")
                                    enabled: Qt.platform.os === "windows"
                                    checked: Preferences.backdrop
                                    onToggled: (on) => Preferences.backdrop = on
                                }
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 2. GENERAL
            // ================================================================
            Column {
                readonly property string settingsSection: "general"
                visible: page.currentSection === "general"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        // Language: the system's, English, or another one the app
                        // speaks, picked from a list (each named in its own language).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.globe
                            title: qsTr("Language")
                            description: Qt.platform.os === "windows"
                                ? qsTr("NectarLink follows Windows unless you pick one.")
                                : qsTr("NectarLink follows the system unless you pick one.")
                            Segmented {
                                readonly property var other: page.languages.find(
                                    (l) => l.code === Preferences.language && l.code !== "en")
                                options: [
                                    { value: "", label: qsTr("System") },
                                    { value: "en", label: "English" },
                                    other ? { value: other.code, label: other.name }
                                          : { value: "more", label: qsTr("More") }
                                ]
                                value: Preferences.language
                                onPicked: (v) => {
                                    if (v === "" || v === "en")
                                        Preferences.language = v
                                    else
                                        languageSheet.open()
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // This PC's own name on the phones and PCs it's paired with (#648).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.laptop
                            title: qsTr("This PC's name")
                            newKey: "own-name"
                            description: qsTr("How this PC shows on your phones and other PCs. Leave it empty to use the computer's name, %1.").arg(Preferences.hostName())
                            Rectangle {
                                width: 200
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: ownNameInput.activeFocus ? 2 : 1
                                border.color: ownNameInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: ownNameInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    font.pixelSize: 12
                                    clip: true
                                    maximumLength: 64
                                    text: Preferences.ownName
                                    Accessible.name: qsTr("This PC's name")
                                    onEditingFinished: {
                                        const name = text.trim()
                                        if (name !== Preferences.ownName)
                                            Preferences.ownName = name
                                        text = Qt.binding(() => Preferences.ownName)
                                    }
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: parent.width
                                        elide: Text.ElideRight
                                        visible: Theme.hintShown(ownNameInput) && !ownNameInput.activeFocus
                                        role: "bodySmall"
                                        muted: true
                                        text: Preferences.hostName()
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // The right-hand time on Home's Now playing card (#658).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.play
                            title: qsTr("Now playing time")
                            newKey: "media-time"
                            description: qsTr("What the time on the right of Now playing on Home shows. Clicking it there switches too.")
                            Segmented {
                                options: [
                                    { value: "remaining", label: qsTr("Remaining") },
                                    { value: "total", label: qsTr("Total") },
                                    { value: "both", label: qsTr("Both") }
                                ]
                                value: ["total", "both"].indexOf(Preferences.mediaTime) >= 0 ? Preferences.mediaTime : "remaining"
                                onPicked: (v) => Preferences.mediaTime = v
                            }
                        }

                        Divider { width: parent.width }

                        // Play in NectarLink pauses the other players (#867).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.pause
                            title: qsTr("Play one at a time")
                            newKey: "play-one-at-a-time"
                            description: qsTr("Pressing Play in NectarLink pauses whatever else is playing on this PC and your phones.")
                            Toggle {
                                label: qsTr("Play one at a time")
                                checked: Preferences.exclusivePlayback
                                onToggled: (on) => Preferences.exclusivePlayback = on
                            }
                        }

                        Divider { width: parent.width }

                        // Now playing in the app's colours, not the artwork's (#909).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.colorSwatch
                            title: qsTr("Plain Now playing")
                            newKey: "media-solid-colour"
                            description: qsTr("Now playing on Home and in the tray flyout uses the app's colors instead of the artwork's.")
                            Toggle {
                                label: qsTr("Plain Now playing")
                                checked: Preferences.mediaSolidColour
                                onToggled: (on) => Preferences.mediaSolidColour = on
                            }
                        }

                        Divider { width: parent.width }

                        // The order of this PC's player buttons in Now playing (#910).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.listBullets
                            title: qsTr("Player order")
                            newKey: "media-player-order"
                            description: qsTr("The order of this PC's player buttons in Now playing. With Custom, drag a button there to move it.")
                            Segmented {
                                options: [
                                    { value: "auto", label: qsTr("Automatic") },
                                    { value: "alphabetical", label: qsTr("A to Z") },
                                    { value: "custom", label: qsTr("Custom") }
                                ]
                                value: ["alphabetical", "custom"].indexOf(Preferences.mediaPlayerOrder) >= 0 ? Preferences.mediaPlayerOrder : "auto"
                                onPicked: (v) => Preferences.mediaPlayerOrder = v
                            }
                        }

                        Divider { width: parent.width }

                        // Row 1: Start with Windows | When closing the window
                        Item {
                            id: startupPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(startWinRow.implicitHeight, closeChoiceRow.implicitHeight)
                                : (startWinRow.implicitHeight + 1 + closeChoiceRow.implicitHeight)

                            ListRow {
                                id: startWinRow
                                x: 0
                                y: startupPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: startupPairRow.colWidth
                                iconPath: Icons.play
                                title: Qt.platform.os === "windows" ? qsTr("Start with Windows") : qsTr("Start at login")
                                description: qsTr("Launch in the tray when you sign in.")
                                Toggle {
                                    label: Qt.platform.os === "windows" ? qsTr("Start with Windows") : qsTr("Start at login")
                                    checked: Preferences.startWithWindows
                                    onToggled: (on) => Preferences.startWithWindows = on
                                }
                            }

                            Rectangle {
                                visible: startupPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !startupPairRow.splitCols
                                y: startWinRow.implicitHeight
                                width: parent.width
                            }

                            CloseChoiceRow {
                                id: closeChoiceRow
                                x: startupPairRow.splitCols ? (parent.width - width) : 0
                                y: startupPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (startWinRow.implicitHeight + 1)
                                width: startupPairRow.colWidth
                                trayAvailable: page.trayAvailable
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            title: qsTr("Tray icon")
                            description: Qt.platform.os === "windows"
                                ? qsTr("One color turns white or black to match the taskbar.")
                                : Qt.platform.os === "osx"
                                    ? qsTr("One color turns white or black to match the menu bar.")
                                    : qsTr("One color takes the panel's colors where the desktop recolors tray icons, as KDE Plasma does.")
                            Segmented {
                                options: [
                                    { value: "colour", label: qsTr("Color") },
                                    { value: "one", label: qsTr("One color") }
                                ]
                                value: Preferences.trayOneColour ? "one" : "colour"
                                onPicked: (val) => Preferences.trayOneColour = val === "one"
                            }
                        }

                        Column {
                            visible: Qt.platform.os !== "osx"
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            ListRow {
                                id: trayLeftRow
                                width: parent.width
                                iconPath: Icons.music
                                newKey: "tray-media"
                                title: qsTr("Tray left-click")
                                description: qsTr("Right-click still opens the menu, which also has Now playing.")
                                Segmented {
                                    maxWidth: Math.max(180, trayLeftRow.width - 32)
                                    options: [
                                        { value: "open", label: qsTr("Open NectarLink") },
                                        { value: "flyout", label: qsTr("Now playing") }
                                    ]
                                    value: Preferences.trayLeftClick
                                    onPicked: (val) => Preferences.trayLeftClick = val
                                }
                            }

                            Divider { width: parent.width }

                            ListRow {
                                id: trayMiddleRow
                                width: parent.width
                                iconPath: Icons.play
                                title: qsTr("Tray middle-click")
                                description: qsTr("Acts on what's playing. The phone comes first when both play.")
                                Segmented {
                                    maxWidth: Math.max(180, trayMiddleRow.width - 32)
                                    options: [
                                        { value: "none", label: qsTr("Nothing") },
                                        { value: "play_pause", label: qsTr("Play or pause") },
                                        { value: "flyout", label: qsTr("Now playing") }
                                    ]
                                    value: Preferences.trayMiddleClick
                                    onPicked: (val) => Preferences.trayMiddleClick = val
                                }
                            }

                            Column {
                                visible: Qt.platform.os === "windows"
                                width: parent.width
                                spacing: 0

                                Divider { width: parent.width }

                                ListRow {
                                    id: trayHoverRow
                                    width: parent.width
                                    iconPath: Icons.window
                                    title: qsTr("Tray hover")
                                    description: qsTr("Rest the pointer on the tray icon to show Now playing. It replaces the icon's tooltip.")
                                    Segmented {
                                        maxWidth: Math.max(180, trayHoverRow.width - 32)
                                        options: [
                                            { value: "off", label: qsTr("Off") },
                                            { value: "flyout", label: qsTr("Now playing") }
                                        ]
                                        value: Preferences.trayHover
                                        onPicked: (val) => Preferences.trayHover = val
                                    }
                                }

                                Divider { width: parent.width }

                                ListRow {
                                    id: trayWheelRow
                                    width: parent.width
                                    iconPath: Icons.volumeUp
                                    title: qsTr("Tray mouse wheel")
                                    description: qsTr("Scroll over the tray icon to change the volume of what's playing. The phone comes first when both play.")
                                    Segmented {
                                        maxWidth: Math.max(180, trayWheelRow.width - 32)
                                        options: [
                                            { value: "none", label: qsTr("Nothing") },
                                            { value: "volume", label: qsTr("Volume") }
                                        ]
                                        value: Preferences.trayWheel
                                        onPicked: (val) => Preferences.trayWheel = val
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // Row 2: Nectar Island | Battery alerts
                        Item {
                            id: islandBatteryPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(islandRow.implicitHeight, batteryAlertsRow.implicitHeight)
                                : (islandRow.implicitHeight + 1 + batteryAlertsRow.implicitHeight)

                            ListRow {
                                id: islandRow
                                x: 0
                                y: islandBatteryPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: islandBatteryPairRow.colWidth
                                iconPath: Icons.island
                                title: qsTr("Nectar Island")
                                description: qsTr("Top-screen pill for calls, transfers & media.")
                                Toggle {
                                    label: qsTr("Nectar Island")
                                    checked: Preferences.nectarIsland
                                    onToggled: (on) => Preferences.nectarIsland = on
                                }
                            }

                            Rectangle {
                                visible: islandBatteryPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !islandBatteryPairRow.splitCols
                                y: islandRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: batteryAlertsRow
                                x: islandBatteryPairRow.splitCols ? (parent.width - width) : 0
                                y: islandBatteryPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (islandRow.implicitHeight + 1)
                                width: islandBatteryPairRow.colWidth
                                iconPath: Icons.battery
                                title: qsTr("Battery alerts")
                                description: qsTr("Notify when phone battery is low or full.")
                                Toggle {
                                    label: qsTr("Battery alerts")
                                    checked: Preferences.batteryAlerts
                                    onToggled: (on) => Preferences.batteryAlerts = on
                                }
                            }
                        }

                        // Sub-row: Granular Nectar Island triggers (Calls, Transfers, Media, Notifications)
                        Column {
                            id: islandTriggersBlock
                            visible: Preferences.nectarIsland
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            ListRow {
                                id: islandTriggersRow
                                width: parent.width
                                title: qsTr("Island triggers")
                                description: qsTr("Choose when the top pill appears.")

                                Row {
                                    id: islandTriggersRowItems
                                    spacing: 8

                                    Repeater {
                                        model: [
                                            { key: "calls", label: qsTr("Calls"), icon: Icons.call },
                                            { key: "transfers", label: qsTr("Transfers"), icon: Icons.send },
                                            { key: "media", label: qsTr("Media"), icon: Icons.music },
                                            { key: "notifications", label: qsTr("Alerts"), icon: Icons.bell }
                                        ]
                                        delegate: Rectangle {
                                            id: trigChip
                                            required property var modelData
                                            readonly property bool active: {
                                                if (modelData.key === "calls") return Preferences.nectarIslandCalls
                                                if (modelData.key === "transfers") return Preferences.nectarIslandTransfers
                                                if (modelData.key === "media") return Preferences.nectarIslandMedia
                                                return Preferences.nectarIslandNotifications
                                            }
                                            function toggleTrigger(nextVal) {
                                                if (modelData.key === "calls") Preferences.nectarIslandCalls = nextVal
                                                else if (modelData.key === "transfers") Preferences.nectarIslandTransfers = nextVal
                                                else if (modelData.key === "media") Preferences.nectarIslandMedia = nextVal
                                                else Preferences.nectarIslandNotifications = nextVal
                                            }
                                            height: 30
                                            width: trigChipRow.implicitWidth + 16
                                            radius: 15
                                            color: active
                                                ? (Theme.glass ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.16) : Theme.secondaryContainer)
                                                : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
                                            border.width: 1
                                            border.color: active ? Theme.primary : Theme.cardBorder

                                            Behavior on color { ColorAnimation { duration: 150 } }
                                            Behavior on border.color { ColorAnimation { duration: 150 } }

                                            Row {
                                                id: trigChipRow
                                                anchors.centerIn: parent
                                                spacing: 5

                                                Icon {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    width: 13; height: 13
                                                    stroke: 1.9
                                                    path: trigChip.modelData.icon
                                                    color: trigChip.active ? Theme.primary : Theme.surfaceContentVariant
                                                }

                                                Txt {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    role: "caption"
                                                    weight: 600
                                                    text: trigChip.modelData.label
                                                    color: trigChip.active ? Theme.surfaceContent : Theme.surfaceContentVariant
                                                }

                                                Toggle {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    scale: 0.72
                                                    checked: trigChip.active
                                                    label: trigChip.modelData.label
                                                    onToggled: (on) => trigChip.toggleTrigger(on)
                                                }
                                            }

                                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                                            TapHandler { onTapped: trigChip.toggleTrigger(!trigChip.active) }
                                        }
                                    }
                                }
                            }

                            // Wayland puts windows where it likes: the pill is dragged there instead.
                            Divider { width: parent.width; visible: islandPositionRow.visible }

                            // #472: so it doesn't sit over another app's own bar.
                            ListRow {
                                id: islandPositionRow
                                visible: !Qt.platform.pluginName.startsWith("wayland")
                                width: parent.width
                                title: qsTr("Island position")
                                description: qsTr("Where the pill sits along the top of the screen.")
                                Segmented {
                                    options: [
                                        { value: "left", label: qsTr("Left") },
                                        { value: "center", label: qsTr("Center") },
                                        { value: "right", label: qsTr("Right") }
                                    ]
                                    value: Preferences.nectarIslandPosition
                                    onPicked: (val) => Preferences.nectarIslandPosition = val
                                }
                            }

                            Divider { width: parent.width }

                            // #325: dark always, or light when the app is.
                            ListRow {
                                width: parent.width
                                title: qsTr("Island look")
                                description: qsTr("Always dark, or light and dark with the app.")
                                Segmented {
                                    options: [
                                        { value: "dark", label: qsTr("Dark") },
                                        { value: "theme", label: qsTr("Like the app") }
                                    ]
                                    value: Preferences.nectarIslandLook
                                    onPicked: (val) => Preferences.nectarIslandLook = val
                                }
                            }

                            Divider { width: parent.width; visible: Preferences.nectarIslandMedia }

                            // #472: Spotify, a browser, any player Windows' media controls know.
                            ListRow {
                                width: parent.width
                                visible: Preferences.nectarIslandMedia
                                title: qsTr("This PC's players too")
                                description: qsTr("Also show music and videos playing on this PC. With more than one, a button switches between them.")
                                Toggle {
                                    label: qsTr("This PC's players too")
                                    checked: Preferences.nectarIslandPcMedia
                                    onToggled: (on) => Preferences.nectarIslandPcMedia = on
                                }
                            }
                        }

                        // Sub-row: Full charge alert target (100% or 80% Protect battery)
                        Column {
                            id: batteryThresholdBlock
                            visible: Preferences.batteryAlerts
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            ListRow {
                                width: parent.width
                                iconPath: Icons.battery
                                title: qsTr("Low battery at")
                                description: qsTr("Alert once when a phone gets down to this level.")
                                Segmented {
                                    options: [5, 10, 15, 20, 30].map(v => ({ value: v, label: v + "%" }))
                                    value: Preferences.batteryLowThreshold
                                    onPicked: (val) => Preferences.batteryLowThreshold = val
                                }
                            }

                            Divider { width: parent.width }

                            ListRow {
                                width: parent.width
                                iconPath: Icons.bolt
                                title: qsTr("Full charge target")
                                description: qsTr("Alert at 100%, or at 80% if your phone has battery protection enabled.")
                                Segmented {
                                    options: [
                                        { value: 100, label: qsTr("100% (Standard)") },
                                        { value: 80, label: qsTr("80% (Protect battery)") }
                                    ]
                                    value: Preferences.batteryFullThreshold <= 80 ? 80 : 100
                                    onPicked: (val) => Preferences.batteryFullThreshold = val
                                }
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.keyboard
                            title: qsTr("Enter sends messages")
                            description: qsTr("In mirroring and app windows, Enter presses the app's Send and Ctrl+Enter makes a new line. Needs Assist on the phone.")
                            Toggle {
                                label: qsTr("Enter sends messages")
                                checked: Preferences.enterSends
                                onToggled: (on) => Preferences.enterSends = on
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.mirror
                            title: qsTr("Right-click is a long press")
                            description: qsTr("In mirroring and app windows, right-click holds a finger down, for menus and selecting. Esc is Back. Shift+click is a long press either way.")
                            Toggle {
                                label: qsTr("Right-click is a long press")
                                checked: Preferences.rightClickLongPress
                                onToggled: (on) => Preferences.rightClickLongPress = on
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.eyeOff
                            title: qsTr("Toolbar in mirroring and app windows")
                            description: qsTr("Shows when the pointer is near the top of the window. Off, Ctrl+Shift+T in a window shows it again.")
                            Toggle {
                                label: qsTr("Toolbar in mirroring and app windows")
                                checked: !Preferences.hideMirrorToolbar
                                onToggled: (on) => Preferences.hideMirrorToolbar = !on
                            }
                        }
                        // #729: a row, a side bar, or a compact row with More.
                        ListRow {
                            id: toolbarLayoutRow
                            width: parent.width
                            visible: !Preferences.hideMirrorToolbar
                            iconPath: Icons.more
                            title: qsTr("Toolbar layout")
                            newKey: "toolbar-layout"
                            description: qsTr("Top bar keeps every button in one row. Side bar puts them down the window's left or right edge. Compact shows the ones used most and keeps the rest behind More. A right-click on the toolbar changes it too.")
                            Segmented {
                                maxWidth: toolbarLayoutRow.width
                                options: [
                                    { value: "top", label: qsTr("Top bar") },
                                    { value: "side", label: qsTr("Side bar") },
                                    { value: "compact", label: qsTr("Compact") }
                                ]
                                value: Preferences.mirrorToolbarLayout === "side" || Preferences.mirrorToolbarLayout === "compact"
                                    ? Preferences.mirrorToolbarLayout : "top"
                                onPicked: (val) => Preferences.mirrorToolbarLayout = val
                            }
                        }
                        ListRow {
                            width: parent.width
                            visible: !Preferences.hideMirrorToolbar
                            iconPath: Icons.window
                            title: qsTr("Toolbar beside the picture")
                            newKey: "toolbar-beside"
                            description: qsTr("Gives the toolbar a strip of the window beside the phone's picture, so it never covers the app. The window grows to make room for it.")
                            Toggle {
                                label: qsTr("Toolbar beside the picture")
                                checked: Preferences.mirrorToolbarOutside
                                onToggled: (on) => Preferences.mirrorToolbarOutside = on
                            }
                        }

                        Divider { width: parent.width }

                        // Row 3: Sync clipboard
                        ListRow {
                            width: parent.width
                            iconPath: Icons.clipboard
                            title: qsTr("Sync clipboard")
                            description: qsTr("Share copied text and images with your phone and paired PCs.")
                            Toggle {
                                label: qsTr("Sync clipboard")
                                checked: Preferences.autoClipboard
                                onToggled: (on) => Preferences.autoClipboard = on
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.clipboard
                            title: qsTr("Clipboard follows control")
                            description: qsTr("Send your clipboard to the phone when you start controlling it, or when the mouse moves into its window.")
                            Toggle {
                                label: qsTr("Clipboard follows control")
                                checked: Preferences.flowFollowClipboard
                                onToggled: (on) => Preferences.flowFollowClipboard = on
                            }
                        }

                        Divider { width: parent.width }

                        // Row 4: Copy one-time codes | Copy received files
                        Item {
                            id: copyPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(copyOtpRow.implicitHeight, copyFilesRow.implicitHeight)
                                : (copyOtpRow.implicitHeight + 1 + copyFilesRow.implicitHeight)

                            ListRow {
                                id: copyOtpRow
                                x: 0
                                y: copyPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: copyPairRow.colWidth
                                iconPath: Icons.lock
                                title: qsTr("Copy one-time codes")
                                description: qsTr("Auto-copy verification codes from texts.")
                                Toggle {
                                    label: qsTr("Copy one-time codes")
                                    checked: Preferences.autoCopyOtp
                                    onToggled: (on) => Preferences.autoCopyOtp = on
                                }
                            }

                            Rectangle {
                                visible: copyPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !copyPairRow.splitCols
                                y: copyOtpRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: copyFilesRow
                                x: copyPairRow.splitCols ? (parent.width - width) : 0
                                y: copyPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (copyOtpRow.implicitHeight + 1)
                                width: copyPairRow.colWidth
                                iconPath: Icons.copy
                                title: qsTr("Copy received files")
                                description: qsTr("Ready to Ctrl+V incoming files anywhere.")
                                Toggle {
                                    label: qsTr("Copy received files")
                                    checked: Preferences.clipboardAutoCopyReceivedFiles
                                    onToggled: (on) => Preferences.clipboardAutoCopyReceivedFiles = on
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // A code copied automatically comes off the clipboard again (#744).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.lock
                            title: qsTr("Clear copied codes")
                            description: Qt.platform.os === "linux"
                                ? qsTr("Take a code copied automatically off the clipboard after 45 seconds, unless anything was copied since. On Linux this needs a Wayland desktop that lets apps use the clipboard in the background, such as KDE Plasma or Sway; elsewhere the code stays.")
                                : qsTr("Take a code copied automatically off the clipboard after 45 seconds, unless anything was copied since.")
                            opacity: Preferences.autoCopyOtp ? 1.0 : 0.5
                            Toggle {
                                label: qsTr("Clear copied codes")
                                enabled: Preferences.autoCopyOtp
                                checked: Preferences.clearCopiedOtp
                                onToggled: (on) => Preferences.clearCopiedOtp = on
                            }
                        }

                        Divider { width: parent.width }

                        // Mark read on the phone
                        ListRow {
                            width: parent.width
                            iconPath: Icons.messages
                            title: qsTr("Sync read state with the phone")
                            newKey: "mark-read-on-phone"
                            description: qsTr("Reading a conversation here marks it read on the phone, and marking it unread here marks it unread there. Messaging apps such as Google Messages keep their own state too, so their badge may not change.")
                            Toggle {
                                label: qsTr("Sync read state with the phone")
                                checked: Preferences.markReadOnPhone
                                onToggled: (on) => Preferences.markReadOnPhone = on
                            }
                        }

                        Divider { width: parent.width }

                        // Show chat apps in Messages (#865)
                        ListRow {
                            width: parent.width
                            iconPath: Icons.messages
                            title: qsTr("Show chat apps in Messages")
                            description: qsTr("Include conversations from messaging apps like Telegram and WhatsApp alongside SMS. Notifications still appear when off.")
                            Toggle {
                                label: qsTr("Show chat apps in Messages")
                                checked: Preferences.showChatAppsInMessages
                                onToggled: (on) => Preferences.showChatAppsInMessages = on
                            }
                        }

                        Divider { width: parent.width }

                        // Row 5: Suggest clipboard actions
                        ListRow {
                            width: parent.width
                            iconPath: Icons.openExternal
                            title: qsTr("Suggest clipboard actions")
                            description: qsTr("Open links, maps, numbers & emails from phone clips.")
                            Toggle {
                                label: qsTr("Suggest clipboard actions")
                                checked: Preferences.suggestClipboardActions
                                onToggled: (on) => Preferences.suggestClipboardActions = on
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 3. DEVICES
            // ================================================================
            Column {
                readonly property string settingsSection: "devices"
                visible: page.currentSection === "devices"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                // Device Selector Pill Bar when more than 1 phone is paired
                Flow {
                    width: parent.width
                    visible: DeviceList.count > 1
                    spacing: 8
                    Repeater {
                        model: page.currentSection === "devices" ? DeviceList : null
                        delegate: Rectangle {
                            id: deviceTabPill
                            required property int index
                            required property string deviceId
                            required property string name
                            required property bool online
                            readonly property bool selected: page.selectedDeviceIndex === index
                            readonly property color fg: selected
                                ? (Theme.graphite ? Theme.surface : Theme.secondaryContainerContent)
                                : Theme.surfaceContent
                            height: 36
                            width: deviceTabRow.implicitWidth + 24
                            radius: Theme.pill(height)
                            activeFocusOnTab: true
                            color: selected
                                ? (Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer)
                                : Theme.surfaceContainerHigh
                            border.width: Theme.focusVisible(deviceTabPill) ? 2 : (Theme.graphite || selected ? 1 : 0)
                            border.color: Theme.focusVisible(deviceTabPill) ? Theme.primary : (selected ? Theme.primary : Theme.outlineVariant)
                            Row {
                                id: deviceTabRow
                                anchors.centerIn: parent
                                spacing: 8
                                StatusDot {
                                    anchors.verticalCenter: parent.verticalCenter
                                    online: deviceTabPill.online
                                }
                                Txt {
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "label"
                                    text: deviceTabPill.name
                                    color: deviceTabPill.fg
                                }
                            }
                            HoverHandler { cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: page.selectedDeviceIndex = deviceTabPill.index }
                        }
                    }
                }

                // Empty state when 0 devices are paired
                Card {
                    width: parent.width
                    visible: DeviceList.count === 0
                    Column {
                        width: parent.width
                        spacing: 10
                        Txt {
                            width: parent.width
                            text: qsTr("No phones paired yet")
                            role: "title"
                        }
                        Txt {
                            width: parent.width
                            text: qsTr("Pair your phone to get started.")
                            role: "bodySmall"
                            muted: true
                            wrapMode: Text.WordWrap
                        }
                        Button {
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTr("Pair a phone")
                            onClicked: page.pairRequested()
                        }
                    }
                }

                // Selected device card (only the selected device is shown at a time)
                Repeater {
                    model: page.currentSection === "devices" ? DeviceList : null
                    delegate: Card {
                        id: deviceCard
                        required property int index
                        required property string deviceId
                        required property string name
                        required property bool online
                        required property string kind
                        required property string os
                        required property string proximity
                        required property bool awayControl
                        visible: index === page.selectedDeviceIndex
                        width: visible ? column.width : 0

                        // Another PC (#432): its clipboard and files switches, and remote input for its mouse and keyboard here.
                        readonly property bool isPc: kind === "desktop" || kind === "laptop"
                            || (kind === "unknown" && (os === "windows" || os === "macos" || os === "linux"))

                        // Re-read when toggles (and so capabilities) change.
                        readonly property var toggles: AppController.capsRevision >= 0 && AppController.togglesRevision >= 0
                                                       ? AppController.deviceToggles(deviceId)
                                                             .filter(t => !isPc || t.name === "clipboard" || t.name === "files" || t.name === "remote_input")
                                                       : []

                        Column {
                            width: parent.width
                            spacing: 14
                            Row {
                                width: parent.width
                                spacing: 12
                                Avatar {
                                    iconPath: !deviceCard.isPc ? Icons.phone : deviceCard.kind === "laptop" ? Icons.laptop : Icons.desktop
                                    emphasized: deviceCard.online
                                }
                                Column {
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: parent.width - 36 - 12 - unpair.width - 12
                                    Txt { width: parent.width; text: deviceCard.name; role: "title"; elide: Text.ElideRight }
                                    Row {
                                        spacing: 6
                                        StatusDot {
                                            anchors.verticalCenter: parent.verticalCenter
                                            online: deviceCard.online
                                        }
                                        Txt {
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: deviceCard.online ? qsTr("Connected") : qsTr("Not connected")
                                            role: "bodySmall"
                                            muted: true
                                        }
                                    }
                                }
                                Button {
                                    id: unpair
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "outline"
                                    size: "sm"
                                    iconPath: Icons.unlink
                                    text: qsTr("Unpair")
                                    onClicked: {
                                        unpairSheet.deviceId = deviceCard.deviceId
                                        unpairSheet.deviceName = deviceCard.name
                                        unpairSheet.open()
                                    }
                                }
                            }
                            // Set on the phone (#862): read-only here.
                            ListRow {
                                width: parent.width
                                visible: !deviceCard.isPc && deviceCard.online && deviceCard.proximity.length > 0 && deviceCard.awayControl
                                iconPath: Icons.location
                                title: qsTr("Mirroring and control: only while near")
                                description: qsTr("Set on %1. Mirroring, app windows, control from this PC and file browsing need it nearby.").arg(deviceCard.name)
                                Button {
                                    visible: AppController.canAskProximityOnPhone(deviceCard.deviceId)
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Ask on phone")
                                    onClicked: AppController.askProximityOnPhone(deviceCard.deviceId)
                                }
                            }
                            // Instant Hotspot: the saved Wi-Fi network the PC joins
                            // after this phone turns its hotspot on.
                            ListRow {
                                id: hotspotRow
                                width: parent.width
                                visible: !deviceCard.isPc
                                property string network: AppController.hotspotNetwork(deviceCard.deviceId)
                                iconPath: Icons.wifi
                                title: qsTr("Join this phone's hotspot")
                                description: Qt.platform.os === "osx"
                                    ? qsTr("Not on macOS yet.")
                                    : hotspotRow.network.length > 0
                                    ? qsTr("When Instant Hotspot turns it on, this PC joins %1.").arg(hotspotRow.network)
                                    : (Qt.platform.os === "linux"
                                        ? qsTr("Join the phone's hotspot once from your system Wi-Fi list, then choose it here.")
                                        : qsTr("Join the phone's hotspot once from Windows' Wi-Fi list, then choose it here."))
                                opacity: Qt.platform.os === "osx" ? 0.5 : 1.0
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    enabled: Qt.platform.os !== "osx"
                                    text: qsTr("Choose network")
                                    onClicked: {
                                        hotspotSheet.deviceId = deviceCard.deviceId
                                        hotspotSheet.row = hotspotRow
                                        hotspotSheet.networks = JSON.parse(AppController.wifiNetworks() || "[]")
                                        hotspotSheet.open()
                                    }
                                }
                            }
                            ListRow {
                                width: parent.width
                                visible: !deviceCard.isPc
                                iconPath: Icons.screenOff
                                title: qsTr("Keep phone screen off")
                                description: qsTr("Mirroring and app windows start with this phone's screen off. Needs Elevated.")
                                Toggle {
                                    label: qsTr("Keep phone screen off")
                                    checked: JSON.parse(Mirror.keepScreenOffPhones || "[]").indexOf(deviceCard.deviceId) >= 0
                                    onToggled: (on) => Mirror.setKeepScreenOff(deviceCard.deviceId, on)
                                }
                            }
                            // The phone beside the PC: the mouse goes over the edge of the screen to it (#107).
                            // Another PC too: its mouse and keyboard, over that edge (D432).
                            ListRow {
                                width: parent.width
                                visible: Qt.platform.os === "windows"
                                iconPath: Icons.desktop
                                title: qsTr("Beside this PC")
                                newKey: "beside-this-pc"
                                description: deviceCard.isPc
                                    ? qsTr("Move the mouse past that edge of the screen to use it on that PC, and type there with this keyboard. Move it back, or press Ctrl+Alt+Esc, to return. That PC asks the first time, or turn on Remote mouse, keyboard & Deck for this PC there.")
                                    : qsTr("Move the mouse past that edge of the screen to use it on this phone, and type there. Move it back, or press Ctrl+Alt+Esc, to return. Needs Elevated.")
                                Segmented {
                                    options: [
                                        { value: "", label: qsTr("Off") },
                                        { value: "left", label: qsTr("Left") },
                                        { value: "right", label: qsTr("Right") }
                                    ]
                                    value: Preferences.phoneBeside === deviceCard.deviceId ? Preferences.phoneBesideSide : ""
                                    onPicked: (side) => {
                                        if (side === "") {
                                            if (Preferences.phoneBeside === deviceCard.deviceId)
                                                Preferences.phoneBeside = ""
                                            return
                                        }
                                        Preferences.phoneBesideSide = side
                                        Preferences.phoneBeside = deviceCard.deviceId
                                    }
                                }
                            }
                            // The core offers this for phones with compatible biometric keys.
                            ListRow {
                                id: unlockRow
                                readonly property var item: deviceCard.toggles.find(t => t.name === "unlock")
                                // Windows loads the sign-in part only from Program Files (#783).
                                readonly property bool needsProgramFiles: Qt.platform.os === "windows" && AppController.unlockNeedsProgramFiles()
                                width: parent.width
                                visible: (Qt.platform.os === "windows" || Qt.platform.os === "linux") && item !== undefined
                                iconPath: Icons.lock
                                title: qsTr("Unlock this PC with the phone")
                                newKey: "unlock-pc"
                                description: needsProgramFiles ? qsTr("Needs NectarLink in its default folder, Program Files. Reinstall it there to use this; your settings and pairings stay.")
                                                               : page.toggleDescriptions.unlock
                                Toggle {
                                    label: qsTr("Unlock this PC with the phone")
                                    // Still turns off if it was on.
                                    enabled: !unlockRow.needsProgramFiles || checked
                                    checked: unlockRow.item !== undefined && unlockRow.item.on
                                    onToggled: (on) => AppController.setDeviceToggle(deviceCard.deviceId, "unlock", on)
                                }
                            }
                            // Unlock with phone (#36): set up with the Windows password once the switch is on.
                            Column {
                                id: unlockSetup
                                readonly property bool switchOn: deviceCard.toggles.some(t => t.name === "unlock" && t.on)
                                property bool done: switchOn && AppController.togglesRevision >= 0 && AppController.unlockSetUp(deviceCard.deviceId)
                                property bool busy: false
                                property string message: ""
                                visible: Qt.platform.os === "windows" && switchOn
                                width: parent.width
                                // Lined up with the row's text above (icon 20 + 14).
                                leftPadding: 34
                                bottomPadding: 8
                                spacing: 8
                                Connections {
                                    target: AppController
                                    function onUnlockResult(device, result) {
                                        if (device !== deviceCard.deviceId)
                                            return
                                        unlockSetup.busy = false
                                        unlockPassword.text = ""
                                        const messages = {
                                            done: qsTr("Done. On the lock screen, pick Unlock with phone, then confirm on the phone."),
                                            wrong_password: qsTr("That isn't this account's Windows password."),
                                            declined: qsTr("Not confirmed on the phone."),
                                            phone_away: qsTr("The phone isn't connected on this network."),
                                            phone_cant: qsTr("Turn on Unlock this PC with your fingerprint for this PC on the phone too."),
                                            no_biometric: qsTr("The phone can't do this: it needs Android 11 or later and a fingerprint that Android counts as strong."),
                                            failed: qsTr("Couldn't set it up. Try again."),
                                            registered: "",
                                            register_failed: qsTr("Windows didn't allow it. Turn it off and on to try again."),
                                            needs_program_files: qsTr("Windows only loads this from NectarLink in Program Files. Reinstall it in its default folder, then turn this off and on.")
                                        }
                                        unlockSetup.message = messages[result] !== undefined ? messages[result] : ""
                                        unlockSetup.done = AppController.unlockSetUp(deviceCard.deviceId)
                                    }
                                }
                                Txt {
                                    width: parent.width - unlockSetup.leftPadding
                                    wrapMode: Text.WordWrap
                                    role: "bodySmall"
                                    muted: true
                                    text: unlockSetup.done
                                        ? qsTr("Set up for this Windows account. Type the password again here if you change it.")
                                        : qsTr("Type this account's Windows password once. It's kept locked with a key only the phone has, and the phone asks for your fingerprint every time.")
                                }
                                Row {
                                    spacing: 8
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 220
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHighest
                                        border.width: unlockPassword.activeFocus ? 2 : 1
                                        border.color: unlockPassword.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: unlockPassword
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            color: Theme.surfaceContent
                                            selectionColor: Theme.primaryContainer
                                            selectedTextColor: Theme.primaryContainerContent
                                            font.pixelSize: 12
                                            echoMode: TextInput.Password
                                            passwordCharacter: "\u2022"
                                            enabled: !unlockSetup.busy
                                            Accessible.name: qsTr("Windows password")
                                            onAccepted: unlockSetUpButton.clicked()
                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                visible: Theme.hintShown(unlockPassword) && !unlockPassword.activeFocus
                                                role: "bodySmall"
                                                muted: true
                                                text: qsTr("Windows password")
                                            }
                                        }
                                    }
                                    Button {
                                        id: unlockSetUpButton
                                        size: "sm"
                                        text: unlockSetup.busy ? qsTr("Confirm on the phone…") : (unlockSetup.done ? qsTr("Update") : qsTr("Set up"))
                                        enabled: !unlockSetup.busy && unlockPassword.text.length > 0
                                        onClicked: {
                                            unlockSetup.busy = true
                                            unlockSetup.message = ""
                                            AppController.setUpUnlock(deviceCard.deviceId, unlockPassword.text)
                                        }
                                    }
                                }
                                Txt {
                                    visible: unlockSetup.message.length > 0
                                    width: parent.width - unlockSetup.leftPadding
                                    wrapMode: Text.WordWrap
                                    role: "bodySmall"
                                    text: unlockSetup.message
                                }
                            }
                            Repeater {
                                model: page.toggleGroups
                                delegate: Column {
                                    id: groupCol
                                    required property var modelData
                                    required property int index
                                    readonly property var groupItems: page.groupTogglesFor(
                                        deviceCard.toggles,
                                        modelData.keys,
                                        index === page.toggleGroups.length - 1,
                                        page.allGroupedKeys
                                    )
                                    visible: groupItems.length > 0
                                    width: parent.width
                                    spacing: 6
                                    Txt {
                                        text: groupCol.modelData.title
                                        role: "label"
                                        muted: true
                                    }
                                    Rectangle {
                                        width: parent.width
                                        height: groupInnerCol.height + 8
                                        radius: Theme.radiusMd
                                        color: Theme.surfaceContainerLow
                                        border.width: 1
                                        border.color: Theme.outlineVariant
                                        Column {
                                            id: groupInnerCol
                                            x: 14
                                            y: 4
                                            width: parent.width - 28
                                            readonly property bool splitCols: width >= 440
                                            readonly property int rowCount: splitCols
                                                ? Math.ceil(groupCol.groupItems.length / 2)
                                                : groupCol.groupItems.length

                                            Repeater {
                                                model: groupInnerCol.rowCount
                                                delegate: Column {
                                                    id: permPairWrap
                                                    required property int index
                                                    width: parent.width
                                                    readonly property int leftIdx: groupInnerCol.splitCols ? index * 2 : index
                                                    readonly property int rightIdx: groupInnerCol.splitCols ? index * 2 + 1 : -1
                                                    readonly property var leftItem: leftIdx < groupCol.groupItems.length ? groupCol.groupItems[leftIdx] : null
                                                    readonly property var rightItem: (rightIdx >= 0 && rightIdx < groupCol.groupItems.length) ? groupCol.groupItems[rightIdx] : null
                                                    readonly property bool hasRight: rightItem !== null
                                                    readonly property real colWidth: (groupInnerCol.splitCols && hasRight)
                                                        ? Math.floor((width - 33) / 2)
                                                        : width

                                                    Divider {
                                                        width: parent.width
                                                        visible: permPairWrap.index > 0
                                                    }

                                                    Item {
                                                        width: parent.width
                                                        implicitHeight: permPairWrap.hasRight
                                                            ? Math.max(leftPermRow.implicitHeight, rightPermRow.implicitHeight)
                                                            : leftPermRow.implicitHeight

                                                        ListRow {
                                                            id: leftPermRow
                                                            visible: permPairWrap.leftItem !== null
                                                            x: 0
                                                            y: Math.round((parent.height - height) / 2)
                                                            width: permPairWrap.colWidth
                                                            iconPath: permPairWrap.leftItem ? (page.toggleIcons[permPairWrap.leftItem.name] || "") : ""
                                                            title: permPairWrap.leftItem ? (page.toggleNames[permPairWrap.leftItem.name] || permPairWrap.leftItem.name) : ""
                                                            description: permPairWrap.leftItem ? (page.toggleDescriptions[permPairWrap.leftItem.name] || "") : ""
                                                            Row {
                                                                spacing: 8
                                                                Button {
                                                                    visible: permPairWrap.leftItem !== null && permPairWrap.leftItem.name === "storage" && permPairWrap.leftItem.on
                                                                    anchors.verticalCenter: parent.verticalCenter
                                                                    variant: "tonal"
                                                                    size: "sm"
                                                                    iconPath: Icons.folder
                                                                    text: qsTr("Open")
                                                                    onClicked: AppController.openPhoneStorage(deviceCard.deviceId)
                                                                }
                                                                Toggle {
                                                                    anchors.verticalCenter: parent.verticalCenter
                                                                    label: permPairWrap.leftItem ? (page.toggleNames[permPairWrap.leftItem.name] || permPairWrap.leftItem.name) : ""
                                                                    checked: permPairWrap.leftItem ? Boolean(permPairWrap.leftItem.on) : false
                                                                    onToggled: (on) => {
                                                                        if (permPairWrap.leftItem)
                                                                            AppController.setDeviceToggle(deviceCard.deviceId, permPairWrap.leftItem.name, on)
                                                                    }
                                                                }
                                                            }
                                                        }

                                                        Rectangle {
                                                            visible: permPairWrap.hasRight
                                                            x: Math.floor(parent.width / 2)
                                                            y: 8
                                                            width: 1
                                                            height: Math.max(24, parent.height - 16)
                                                            color: Theme.outlineVariant
                                                        }

                                                        ListRow {
                                                            id: rightPermRow
                                                            visible: permPairWrap.hasRight
                                                            x: parent.width - width
                                                            y: Math.round((parent.height - height) / 2)
                                                            width: permPairWrap.colWidth
                                                            iconPath: permPairWrap.rightItem ? (page.toggleIcons[permPairWrap.rightItem.name] || "") : ""
                                                            title: permPairWrap.rightItem ? (page.toggleNames[permPairWrap.rightItem.name] || permPairWrap.rightItem.name) : ""
                                                            description: permPairWrap.rightItem ? (page.toggleDescriptions[permPairWrap.rightItem.name] || "") : ""
                                                            Row {
                                                                spacing: 8
                                                                Button {
                                                                    visible: permPairWrap.rightItem !== null && permPairWrap.rightItem.name === "storage" && permPairWrap.rightItem.on
                                                                    anchors.verticalCenter: parent.verticalCenter
                                                                    variant: "tonal"
                                                                    size: "sm"
                                                                    iconPath: Icons.folder
                                                                    text: qsTr("Open")
                                                                    onClicked: AppController.openPhoneStorage(deviceCard.deviceId)
                                                                }
                                                                Toggle {
                                                                    anchors.verticalCenter: parent.verticalCenter
                                                                    label: permPairWrap.rightItem ? (page.toggleNames[permPairWrap.rightItem.name] || permPairWrap.rightItem.name) : ""
                                                                    checked: permPairWrap.rightItem ? Boolean(permPairWrap.rightItem.on) : false
                                                                    onToggled: (on) => {
                                                                        if (permPairWrap.rightItem)
                                                                            AppController.setDeviceToggle(deviceCard.deviceId, permPairWrap.rightItem.name, on)
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                        }
                    }
                }
            }

            // ================================================================
            // 4. CAMERA & AUDIO
            // ================================================================
            Column {
                readonly property string settingsSection: "camera_audio"
                visible: page.currentSection === "camera_audio"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.screenOff
                            title: qsTr("Mirror quality")
                            description: Preferences.mirrorQuality === "sharper"
                                ? qsTr("The phone's full resolution. Uses more of its battery, and needs good Wi-Fi or USB and a GPU on this PC.")
                                : Preferences.mirrorQuality === "smoother"
                                ? qsTr("A softer picture that holds up better on weak Wi-Fi.")
                                : Preferences.mirrorQuality === "adaptive"
                                ? qsTr("Starts at Balanced and lowers the picture while this PC can't keep up, then goes back up once it can.")
                                : qsTr("For the phone's screen and app windows, from the next time you open them.")
                            Segmented {
                                options: [
                                    { value: "balanced", label: qsTr("Balanced") },
                                    { value: "sharper", label: qsTr("Sharper") },
                                    { value: "smoother", label: qsTr("Smoother") },
                                    { value: "adaptive", label: qsTr("Adaptive") }
                                ]
                                value: Preferences.mirrorQuality
                                onPicked: (value) => Preferences.mirrorQuality = value
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.bolt
                            title: qsTr("Frame rate")
                            newKey: "frame-rate"
                            description: Preferences.mirrorFps > 60
                                ? qsTr("Smoother motion where the phone's screen refreshes that fast. Uses more battery, Wi-Fi and PC.")
                                : Preferences.mirrorFps < 60
                                ? qsTr("Half the frames: easier on the phone's battery and weak Wi-Fi.")
                                : qsTr("For the phone's screen and app windows, from the next time you open them.")
                            Segmented {
                                options: [
                                    { value: "30", label: "30" },
                                    { value: "60", label: "60" },
                                    { value: "90", label: "90" },
                                    { value: "120", label: "120" }
                                ]
                                value: String(Preferences.mirrorFps)
                                onPicked: (value) => Preferences.mirrorFps = parseInt(value)
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        // Row 1: Stream PC audio to phone | Pause media during phone calls
                        Item {
                            id: audioCallsPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(streamAudioRow.implicitHeight, pauseOnCallRow.implicitHeight)
                                : (streamAudioRow.implicitHeight + 1 + pauseOnCallRow.implicitHeight)

                            ListRow {
                                id: streamAudioRow
                                x: 0
                                y: audioCallsPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: audioCallsPairRow.colWidth
                                iconPath: Icons.speaker
                                title: qsTr("Stream PC audio to phone")
                                description: qsTr("Listen to PC audio through your phone.")
                                Toggle {
                                    label: qsTr("Stream PC audio to phone")
                                    checked: Preferences.streamPcAudioToPhone
                                    onToggled: (on) => Preferences.streamPcAudioToPhone = on
                                }
                            }

                            Rectangle {
                                visible: audioCallsPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !audioCallsPairRow.splitCols
                                y: streamAudioRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: pauseOnCallRow
                                x: audioCallsPairRow.splitCols ? (parent.width - width) : 0
                                y: audioCallsPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (streamAudioRow.implicitHeight + 1)
                                width: audioCallsPairRow.colWidth
                                iconPath: Icons.pause
                                title: qsTr("Pause media during calls")
                                description: qsTr("Auto-pause PC media when phone rings.")
                                Toggle {
                                    label: qsTr("Pause media during calls")
                                    checked: Preferences.pauseMediaOnCall
                                    onToggled: (on) => Preferences.pauseMediaOnCall = on
                                }
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.soundOff
                            title: qsTr("Mute this PC while a phone watches")
                            description: qsTr("With Play on phone or Sound on phone, the phone still gets the sound.")
                            Toggle {
                                label: qsTr("Mute this PC while a phone watches")
                                checked: Preferences.muteWhileWatched
                                onToggled: (on) => Preferences.muteWhileWatched = on
                            }
                        }

                        Divider { width: parent.width }

                        // What plays when a phone rings this PC to find it.
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: Icons.ring
                            title: qsTr("Ring sound")
                            newKey: "ring-sound"
                            description: Preferences.ringSoundName.length === 0
                                ? qsTr("The default sound plays when a phone rings this PC.")
                                : Preferences.ringSoundMissing
                                ? qsTr("Can't find %1, so the default sound plays.").arg(Preferences.ringSoundName)
                                : qsTr("Plays %1 when a phone rings this PC.").arg(Preferences.ringSoundName)
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    iconPath: ringPreview.running ? Icons.stopSquare : Icons.play
                                    text: ringPreview.running ? qsTr("Stop") : qsTr("Play")
                                    Accessible.name: ringPreview.running ? qsTr("Stop the ring sound") : qsTr("Play the ring sound")
                                    onClicked: {
                                        if (ringPreview.running) {
                                            page.stopRingPreview()
                                        } else {
                                            Preferences.previewRingSound()
                                            ringPreview.start()
                                        }
                                    }
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Preferences.ringSoundName.length > 0
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Use default")
                                    onClicked: {
                                        page.stopRingPreview()
                                        Preferences.resetRingSound()
                                    }
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTr("Choose file")
                                    onClicked: ringSoundPicker.open()
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // #321: more buffer survives a busy Wi-Fi, less is closer to live.
                        ListRow {
                            width: parent.width
                            iconPath: Icons.speaker
                            title: qsTr("Phone sound buffer")
                            description: qsTr("If phone sound on this PC skips on a busy Wi-Fi, a bigger buffer smooths it out, with a little more delay.")
                            Segmented {
                                options: [
                                    { value: 40, label: qsTr("Low") },
                                    { value: 100, label: qsTr("Medium") },
                                    { value: 200, label: qsTr("High") }
                                ]
                                value: Preferences.phoneSoundBufferMs
                                onPicked: (val) => Preferences.phoneSoundBufferMs = val
                            }
                        }

                        Divider { width: parent.width }

                        // Phone as microphone: its sound plays into an output; a
                        // virtual audio cable's other end is a microphone apps can pick.
                        ListRow {
                            width: parent.width
                            iconPath: Icons.mic
                            title: qsTr("Phone as microphone")
                            description: PhoneMic.phase === "live"
                                ? qsTr("Live from %1, playing into %2.").arg(PhoneMic.deviceName).arg(PhoneMic.outputName)
                                : PhoneMic.phase === "asking"
                                    ? qsTr("Tap Start on %1.").arg(PhoneMic.deviceName)
                                    : PhoneMic.cable
                                        ? qsTr("Plays into %1, so apps can pick its other end as a microphone.").arg(PhoneMic.outputName)
                                        : qsTr("Plays into %1. To use it as a microphone in other apps, install a virtual audio cable such as VB-CABLE.").arg(PhoneMic.outputName)
                            Row {
                                spacing: 8
                                Button {
                                    variant: "outline"
                                    size: "sm"
                                    text: qsTr("Output")
                                    onClicked: {
                                        PhoneMic.refresh()
                                        micOutputSheet.open()
                                    }
                                }
                                Button {
                                    size: "sm"
                                    variant: PhoneMic.phase === "off" ? "fill" : "tonal"
                                    enabled: PhoneMic.phase !== "off" || PhoneMic.device !== ""
                                    text: PhoneMic.phase === "off" ? qsTr("Start") : qsTr("Stop")
                                    onClicked: PhoneMic.phase === "off" ? PhoneMic.start(PhoneMic.device) : PhoneMic.stop()
                                }
                            }
                        }

                        ListRow {
                            width: parent.width
                            iconPath: Icons.speaker
                            title: qsTr("Microphone volume")
                            description: qsTr("%1%").arg(PhoneMic.gain)
                            ValueSlider {
                                width: 200
                                from: PhoneMic.minGain
                                to: PhoneMic.maxGain
                                step: 10
                                value: PhoneMic.gain
                                label: qsTr("Microphone volume")
                                valueText: qsTr("%1%").arg(PhoneMic.gain)
                                onMoved: (v) => PhoneMic.setLoudness(v)
                            }
                        }

                        Divider { width: parent.width }

                        // Row 2: Virtual camera add-on
                        ListRow {
                            width: parent.width
                            iconPath: Icons.video
                            title: qsTr("Virtual camera add-on")
                            description: Webcam.addonStatus !== ""
                                ? Webcam.addonStatus
                                : Webcam.addonRegistered
                                    ? qsTr("Registered for Zoom, Teams & Meet.")
                                    : Qt.platform.os === "osx"
                                        ? qsTr("One-time setup for Zoom, Teams & Meet. macOS asks you to approve it.")
                                        : qsTr("One-time setup (admin required) for Zoom, Teams & Meet.")
                            Row {
                                spacing: 12
                                Spinner {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Webcam.addonBusy
                                }
                                Row {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Webcam.addonRegistered
                                    spacing: 6
                                    StatusDot {
                                        anchors.verticalCenter: parent.verticalCenter
                                        online: true
                                    }
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "bodySmall"
                                        muted: true
                                        text: qsTr("Ready")
                                    }
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Webcam.addonNeedsApproval
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTr("Open System Settings")
                                    onClicked: Webcam.openApprovalSettings()
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: Webcam.addonRegistered ? "outline" : "tonal"
                                    size: "sm"
                                    enabled: !Webcam.addonBusy
                                    text: Webcam.addonRegistered ? qsTr("Remove") : qsTr("Set up")
                                    onClicked: Webcam.addonRegistered ? Webcam.removeAddon() : Webcam.setupAddon()
                                }
                            }
                        }

                        Divider { width: parent.width; visible: DeviceList.count > 1 }
                        ListRow {
                            width: parent.width
                            visible: DeviceList.count > 1
                            iconPath: Icons.phone
                            title: qsTr("Phone")
                            Row {
                                spacing: 8
                                Repeater {
                                    model: DeviceList
                                    delegate: Chip {
                                        required property string deviceId
                                        required property string name
                                        interactive: true
                                        text: name
                                        selected: Webcam.selectedPhone === deviceId
                                        onClicked: Webcam.selectPhone(deviceId)
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // Row 3: Camera (Back | Front) | Mirror image
                        Item {
                            id: camMirrorPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(cameraSelectRow.implicitHeight, mirrorCamRow.implicitHeight)
                                : (cameraSelectRow.implicitHeight + 1 + mirrorCamRow.implicitHeight)

                            ListRow {
                                id: cameraSelectRow
                                x: 0
                                y: camMirrorPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: camMirrorPairRow.colWidth
                                iconPath: Icons.camera
                                title: qsTr("Camera")
                                Segmented {
                                    options: [
                                        { value: "back", label: qsTr("Back") },
                                        { value: "front", label: qsTr("Front") }
                                    ]
                                    value: Webcam.camera
                                    onPicked: (value) => Webcam.setCamera(value)
                                }
                            }

                            Rectangle {
                                visible: camMirrorPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !camMirrorPairRow.splitCols
                                y: cameraSelectRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: mirrorCamRow
                                x: camMirrorPairRow.splitCols ? (parent.width - width) : 0
                                y: camMirrorPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (cameraSelectRow.implicitHeight + 1)
                                width: camMirrorPairRow.colWidth
                                iconPath: Icons.mirror
                                title: qsTr("Mirror image")
                                Toggle {
                                    label: qsTr("Mirror image")
                                    checked: Webcam.mirror
                                    onToggled: (on) => Webcam.setMirrorImage(on)
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.camera
                            title: qsTr("Resolution")
                            Segmented {
                                // 4K only when the phone's camera in use can stream it.
                                options: [
                                    { value: "720", label: "720p" },
                                    { value: "1080", label: "1080p" }
                                ].concat(Webcam.uhd ? [{ value: "2160", label: "4K" }] : [])
                                value: String(Webcam.height)
                                onPicked: (value) => Webcam.setResolution(Number(value))
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.flashlight
                            title: qsTr("Torch on with the back camera")
                            description: qsTr("Turns the phone's torch on when the webcam starts with the back camera.")
                            Toggle {
                                label: qsTr("Torch on with the back camera")
                                checked: Webcam.torch
                                onToggled: (on) => Webcam.setTorchOnStart(on)
                            }
                        }

                        Divider { width: parent.width }
                        Column {
                            width: parent.width
                            spacing: 10
                            topPadding: 8
                            Item {
                                width: parent.width
                                height: Math.max(webcamStatusLabel.height, webcamStartBtn.height)
                                Txt {
                                    id: webcamStatusLabel
                                    anchors.left: parent.left
                                    anchors.right: webcamStartBtn.left
                                    anchors.rightMargin: 12
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "bodySmall"
                                    muted: Webcam.phase !== "streaming"
                                    elide: Text.ElideRight
                                    text: Webcam.statusText.length > 0
                                        ? Webcam.statusText
                                        : (Webcam.selectedPhoneName.length > 0
                                           ? qsTr("Preview · %1").arg(Webcam.selectedPhoneName)
                                           : qsTr("Pair a phone to use its camera as a webcam"))
                                }
                                Button {
                                    id: webcamStartBtn
                                    anchors.right: parent.right
                                    anchors.verticalCenter: parent.verticalCenter
                                    enabled: DeviceList.count > 0
                                    variant: Webcam.phase === "streaming" || Webcam.phase === "asking" ? "outline" : "tonal"
                                    size: "sm"
                                    iconPath: Webcam.phase === "streaming" || Webcam.phase === "asking" ? Icons.close : Icons.video
                                    text: Webcam.phase === "streaming" || Webcam.phase === "asking"
                                        ? qsTr("Stop webcam")
                                        : qsTr("Start webcam")
                                    onClicked: {
                                        if (Webcam.phase === "streaming" || Webcam.phase === "asking")
                                            Webcam.stop()
                                        else
                                            Webcam.start("")
                                    }
                                }
                            }
                            Rectangle {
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
                        }
                    }
                }

                // Calls through this PC (call.audio): what a phone call uses here.
                Card {
                    visible: Qt.platform.os === "windows" || Qt.platform.os === "osx"
                    width: parent.width
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTr("Calls through this PC"); role: "label"; muted: true }
                        ListRow {
                            id: callMicRow
                            width: parent.width
                            iconPath: Icons.mic
                            title: qsTr("Microphone for calls")
                            readonly property var mics: { try { return JSON.parse(PhoneCall.callMics) } catch (e) { return [] } }
                            readonly property string micName: {
                                const mic = mics.find(m => m.id === PhoneCall.callMic)
                                return mic ? mic.name : (Qt.platform.os === "windows" ? qsTr("Windows default") : qsTr("System default"))
                            }
                            description: qsTr("Talking through this PC on a call records %1.").arg(micName)
                            Component.onCompleted: PhoneCall.refreshCallMics()
                            Button {
                                variant: "outline"
                                size: "sm"
                                text: qsTr("Microphone")
                                onClicked: {
                                    PhoneCall.refreshCallMics()
                                    callMicSheet.open()
                                }
                            }
                        }
                        Divider { width: parent.width; visible: PhoneCall.callAudioTestAvailable }
                        ListRow {
                            visible: PhoneCall.callAudioTestAvailable
                            width: parent.width
                            iconPath: Icons.call
                            title: qsTr("Test call audio")
                            description: qsTr("Speak into this PC's microphone and hear it come back through your phone, with the levels and numbers a call would use. Works without a call.")
                            Button {
                                variant: "outline"
                                size: "sm"
                                text: qsTr("Test")
                                onClicked: callAudioTestSheet.open()
                            }
                        }
                    }
                }
                // The Mac's own contacts, next to the phone's (which are asked of the phone as needed).
                Card {
                    visible: Qt.platform.os === "osx"
                    width: parent.width
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTr("Contacts"); role: "label"; muted: true }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.person
                            title: qsTr("Also use the Mac's Contacts")
                            description: qsTr("The phone's contacts are always used, as they are on the phone. This adds the people only this Mac knows, for names and pictures on calls and messages and for new-message suggestions. macOS asks once.")
                            Toggle {
                                label: qsTr("Also use the Mac's Contacts")
                                checked: Preferences.localContactsSystem
                                onToggled: (on) => Preferences.localContactsSystem = on
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 5. NOTIFICATIONS
            // ================================================================
            Column {
                readonly property string settingsSection: "notifications"
                visible: page.currentSection === "notifications"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        ListRow {
                            width: parent.width
                            iconPath: Icons.bell
                            title: qsTr("Quiet while this PC is locked")
                            description: qsTr("No pop-ups while it's locked. Notifications still collect on Home.")
                            Toggle {
                                label: qsTr("Quiet while this PC is locked")
                                checked: Preferences.quietWhenLocked
                                onToggled: (on) => Preferences.quietWhenLocked = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.lock
                            title: qsTr("Don't receive while this PC is locked")
                            description: qsTr("The phone sends nothing until you unlock. Then Home shows what's still on the phone.")
                            Toggle {
                                label: qsTr("Don't receive while this PC is locked")
                                checked: Preferences.holdWhenLocked
                                onToggled: (on) => Preferences.holdWhenLocked = on
                            }
                        }
                        // Each phone owns this switch (#862); the PC shows it.
                        Repeater {
                            model: page.currentSection === "notifications" ? DeviceList : null
                            delegate: Column {
                                id: awayRow
                                required property string deviceId
                                required property string name
                                required property bool online
                                required property string proximity
                                required property string proximityLevel
                                required property int proximityRssi
                                required property bool awayNotify
                                readonly property bool shown: online && proximity.length > 0
                                readonly property bool canAsk: shown && AppController.canAskProximityOnPhone(deviceId)
                                readonly property bool noSignal: AppController.pcBeacon === "no_adapter" || AppController.pcBeacon === "cant_advertise"
                                // "At the desk": the phone's signal while this is on screen.
                                readonly property bool measuring: shown && page.active && proximityLevel === "desk"
                                onMeasuringChanged: AppController.setProximityCalibrating(measuring ? deviceId : "")
                                Component.onDestruction: if (measuring) AppController.setProximityCalibrating("")
                                width: parent.width
                                visible: shown
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: Icons.location
                                    title: qsTr("Don't receive while your phone is away")
                                    description: [
                                        awayRow.awayNotify ? qsTr("Set on %1: On").arg(awayRow.name) : qsTr("Set on %1: Off").arg(awayRow.name),
                                        awayRow.canAsk ? "" : qsTr("Change this in NectarLink on %1").arg(awayRow.name),
                                        awayRow.measuring && awayRow.proximityRssi > -999 ? qsTr("Signal from %1 now: %2 dBm").arg(awayRow.name).arg(awayRow.proximityRssi) : "",
                                        awayRow.noSignal ? qsTr("This PC can't send a Bluetooth signal, so your phone can only check that it's on the same network.") : ""
                                    ].filter(line => line.length > 0).join("\n")
                                    Button {
                                        visible: awayRow.canAsk
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Ask on phone")
                                        onClicked: AppController.askProximityOnPhone(awayRow.deviceId)
                                    }
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.pause
                            title: qsTr("Keep pop-ups paused after a restart")
                            newKey: "keep-popups-paused"
                            description: qsTr("Pause pop-ups on Home stays on until you resume them, even when NectarLink or the PC restarts.")
                            Toggle {
                                label: qsTr("Keep pop-ups paused after a restart")
                                checked: Preferences.keepPopupsPaused
                                onToggled: (on) => Preferences.keepPopupsPaused = on
                            }
                        }
                        Divider { width: parent.width }

                        // Row 1: Follow phone Do not disturb | Forward PC notifications
                        Item {
                            id: notifPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(syncDndRow.implicitHeight, forwardPcNotifRow.implicitHeight)
                                : (syncDndRow.implicitHeight + 1 + forwardPcNotifRow.implicitHeight)

                            ListRow {
                                id: syncDndRow
                                x: 0
                                y: notifPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: notifPairRow.colWidth
                                iconPath: Icons.moon
                                title: qsTr("Follow phone Do not disturb")
                                description: qsTr("Mute pop-ups while phone is on DND.")
                                Toggle {
                                    label: qsTr("Follow phone Do not disturb")
                                    checked: Preferences.syncDnd
                                    onToggled: (on) => Preferences.syncDnd = on
                                }
                            }

                            Rectangle {
                                visible: notifPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !notifPairRow.splitCols
                                y: syncDndRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: forwardPcNotifRow
                                x: notifPairRow.splitCols ? (parent.width - width) : 0
                                y: notifPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (syncDndRow.implicitHeight + 1)
                                width: notifPairRow.colWidth
                                iconPath: Icons.bell
                                title: qsTr("Forward PC notifications")
                                // Other apps' notifications are only read on Linux (#604).
                                description: Qt.platform.os === "linux"
                                    ? qsTr("Send PC alerts to phone while away.")
                                    : qsTr("Send your automations' alerts to the phone. Other apps' alerts are Linux only for now.")
                                Toggle {
                                    label: qsTr("Forward PC notifications")
                                    checked: Preferences.forwardPcNotificationsToPhone
                                    onToggled: (on) => Preferences.forwardPcNotificationsToPhone = on
                                }
                            }
                        }

                        Divider { width: parent.width; visible: Qt.platform.os === "windows" }
                        ListRow {
                            width: parent.width
                            visible: Qt.platform.os === "windows"
                            iconPath: Icons.moon
                            title: qsTr("Quiet hours")
                            description: qsTr("Configure automatic DND schedule in Windows.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Set a schedule")
                                onClicked: Qt.openUrlExternally("ms-settings:notifications")
                            }
                        }
                        Repeater {
                            model: { try { return JSON.parse(NotificationList.apps) } catch (e) { return [] } }
                            delegate: Column {
                                id: appRow
                                required property var modelData
                                width: parent.width
                                Divider { width: parent.width }
                                Item {
                                    width: parent.width
                                    height: 54
                                    Item {
                                        id: appIcon
                                        x: 4
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 28; height: 28
                                        Image {
                                            id: appImage
                                            anchors.fill: parent
                                            source: appRow.modelData.icon
                                            sourceSize: Qt.size(56, 56)
                                            mipmap: true
                                            visible: status === Image.Ready
                                        }
                                        Avatar { anchors.fill: parent; visible: appImage.status !== Image.Ready; name: appRow.modelData.name }
                                    }
                                    Txt {
                                        anchors.left: appIcon.right
                                        anchors.leftMargin: 14
                                        anchors.right: appChoice.left
                                        anchors.rightMargin: 12
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "body"
                                        text: appRow.modelData.name
                                        elide: Text.ElideRight
                                    }
                                    Segmented {
                                        id: appChoice
                                        anchors.right: parent.right
                                        anchors.verticalCenter: parent.verticalCenter
                                        options: [
                                            { value: "show", label: qsTr("Show") },
                                            { value: "quiet", label: qsTr("No pop-ups") },
                                            { value: "hidden", label: qsTr("Hide") }
                                        ]
                                        value: appRow.modelData.rule
                                        onPicked: (value) => NotificationList.setAppRule(appRow.modelData.app, value)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 6. FILES & SYNC
            // ================================================================
            Column {
                readonly property string settingsSection: "files_sync"
                visible: page.currentSection === "files_sync"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        // Row 1: Show phones in File Explorer | Your PC in your pocket
                        Item {
                            id: filesSharePairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(sendToMenuRow.implicitHeight, pcInPocketRow.implicitHeight)
                                : (sendToMenuRow.implicitHeight + 1 + pcInPocketRow.implicitHeight)

                            ListRow {
                                id: sendToMenuRow
                                x: 0
                                y: filesSharePairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: filesSharePairRow.colWidth
                                iconPath: Icons.send
                                title: Qt.platform.os === "windows" ? qsTr("File Explorer Send to")
                                    : Qt.platform.os === "osx" ? qsTr("Finder Send to") : qsTr("File manager Send to")
                                description: Qt.platform.os === "osx"
                                    ? qsTr("Not on macOS yet.")
                                    : qsTr("Send files from right-click menu.")
                                opacity: Qt.platform.os === "osx" ? 0.5 : 1.0
                                Toggle {
                                    label: Qt.platform.os === "windows" ? qsTr("File Explorer Send to")
                                        : Qt.platform.os === "osx" ? qsTr("Finder Send to") : qsTr("File manager Send to")
                                    enabled: Qt.platform.os !== "osx"
                                    checked: Preferences.sendToMenu
                                    onToggled: (on) => Preferences.sendToMenu = on
                                }
                            }

                            Rectangle {
                                visible: filesSharePairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !filesSharePairRow.splitCols
                                y: sendToMenuRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: pcInPocketRow
                                x: filesSharePairRow.splitCols ? (parent.width - width) : 0
                                y: filesSharePairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (sendToMenuRow.implicitHeight + 1)
                                width: filesSharePairRow.colWidth
                                iconPath: Icons.folder
                                title: qsTr("Your PC in your pocket")
                                description: qsTr("Share Downloads, Documents, Desktop & Pictures.")
                                Toggle {
                                    label: qsTr("Your PC in your pocket")
                                    checked: Preferences.sharePcStorage
                                    onToggled: (on) => Preferences.sharePcStorage = on
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.globe
                            title: qsTr("LocalSend on local network")
                            description: qsTr("Share with nearby LocalSend devices without pairing.")
                            Toggle {
                                label: qsTr("LocalSend on local network")
                                checked: AppController.localsendEnabled
                                onToggled: (on) => AppController.toggleLocalsend(on)
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.openExternal
                            title: qsTr("Open files shared from the phone")
                            description: qsTr("Opens a shared photo or document as soon as it arrives.")
                            Toggle {
                                label: qsTr("Open files shared from the phone")
                                checked: Preferences.openSharedFiles
                                onToggled: (on) => Preferences.openSharedFiles = on
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            objectName: "receivedFolderRow"
                            width: parent.width
                            newKey: "received-folder"
                            stackBelow: true
                            iconPath: Icons.download
                            title: qsTr("Save received files in")
                            description: Preferences.receivedFolderUnavailable
                                ? qsTr("The folder you chose isn't available, so files are saved in %1 for now.").arg(Preferences.receivedFolder)
                                : Preferences.receivedFolder
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: !Preferences.receivedFolderIsDefault
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Reset to default")
                                    onClicked: Preferences.resetReceivedFolder()
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTr("Choose folder")
                                    Accessible.name: qsTr("Choose where received files are saved")
                                    onClicked: receivedFolderPicker.open()
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: Icons.mic
                            title: qsTr("Voice recordings")
                            description: Preferences.recordingsFolder
                            Row {
                                spacing: 8
                                Segmented {
                                    anchors.verticalCenter: parent.verticalCenter
                                    options: [
                                        { value: "m4a", label: "M4A" },
                                        { value: "mp3", label: "MP3" },
                                        { value: "wav", label: "WAV" },
                                        { value: "flac", label: "FLAC" }
                                    ]
                                    value: Preferences.recordingsFormat
                                    onPicked: (value) => Preferences.recordingsFormat = value
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: !Preferences.recordingsFolderIsDefault
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Reset")
                                    onClicked: Preferences.resetRecordingsFolder()
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    text: qsTr("Choose folder")
                                    onClicked: recordingsFolderPicker.open()
                                }
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    ListRow {
                        width: parent.width
                        iconPath: Icons.wifi
                        title: qsTr("Sync on Wi-Fi only")
                        description: qsTr("Folder sync and photo backup wait while the phone is away, so they don't use its mobile data.")
                        Toggle {
                            label: qsTr("Sync on Wi-Fi only")
                            checked: Preferences.syncWifiOnly
                            onToggled: (on) => Preferences.syncWifiOnly = on
                        }
                    }
                }

                // Photo backup: every album, by year and month, never deleting.
                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.photo
                            title: qsTr("Photo backup")
                            description: qsTr("Copies new photos from every album into a folder on this PC, by year and month. Nothing is deleted, here or on the phone. Needs only the phone's photos permission.")
                        }
                        Repeater {
                            // By id: the status changes with every file copied, and rebuilding
                            // the rows would drop a click on a switch.
                            model: page.backupPhoneIds ? page.backupPhoneIds.split(",") : []
                            delegate: Column {
                                id: backupDelegate
                                required property string modelData
                                readonly property var phone: page.backupPhones.find((p) => p.id === modelData) || ({})
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: Icons.phone
                                    title: backupDelegate.phone.name
                                    description: backupDelegate.phone.status
                                    Toggle {
                                        label: qsTr("Back up photos from %1").arg(backupDelegate.phone.name)
                                        checked: Boolean(backupDelegate.phone.enabled)
                                        onToggled: (on) => PhotoBackup.setEnabled(backupDelegate.phone.id, on)
                                    }
                                }
                                ListRow {
                                    width: parent.width
                                    visible: Boolean(backupDelegate.phone.enabled)
                                    iconPath: Icons.folder
                                    title: backupDelegate.phone.folder
                                    description: qsTr("Backup folder")
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            text: qsTr("Open")
                                            onClicked: PhotoBackup.openFolder(backupDelegate.phone.id)
                                        }
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "tonal"
                                            size: "sm"
                                            text: qsTr("Choose folder")
                                            onClicked: {
                                                photoBackupFolderPicker.deviceId = backupDelegate.phone.id
                                                photoBackupFolderPicker.open()
                                            }
                                        }
                                    }
                                }
                                ListRow {
                                    width: parent.width
                                    visible: Boolean(backupDelegate.phone.enabled)
                                    iconPath: Icons.video
                                    title: qsTr("Include videos")
                                    description: qsTr("Videos can be large. Copied one at a time, so a lost connection costs at most one file.")
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.refresh
                                            text: qsTr("Back up now")
                                            enabled: Boolean(backupDelegate.phone.online)
                                            onClicked: PhotoBackup.backUpNow(backupDelegate.phone.id)
                                        }
                                        Toggle {
                                            anchors.verticalCenter: parent.verticalCenter
                                            label: qsTr("Include videos")
                                            checked: Boolean(backupDelegate.phone.videos)
                                            onToggled: (on) => PhotoBackup.setVideos(backupDelegate.phone.id, on)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.folder
                            title: qsTr("Synced folders")
                            description: qsTr("One-way or two-way folder sync between phone and PC.")
                            Row {
                                spacing: 8
                                Button {
                                    variant: "text"
                                    size: "sm"
                                    iconPath: Icons.refresh
                                    text: qsTr("Sync now")
                                    onClicked: Preferences.syncFoldersNow()
                                }
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.plus
                                    text: qsTr("Add folder")
                                    // For the phone selected in the app: a rule needs one.
                                    readonly property string phoneId: DeviceList.count > 0
                                        ? DeviceList.deviceIdAt(Math.min(Math.max(0, AppController.currentDevice), DeviceList.count - 1)) || ""
                                        : ""
                                    enabled: phoneId.length > 0
                                    onClicked: folderSyncSheet.openFor(phoneId)
                                }
                            }
                        }
                        Repeater {
                            model: { try { return JSON.parse(Preferences.folderSyncRulesJson || "[]") } catch (e) { return [] } }
                            delegate: Column {
                                id: syncRuleDelegate
                                required property var modelData
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: Icons.folder
                                    title: syncRuleDelegate.modelData.phoneFolder + (syncRuleDelegate.modelData.mode === "two_way" ? " ⇄ " : syncRuleDelegate.modelData.mode === "one_way_pc_to_phone" ? " ← " : " → ") + syncRuleDelegate.modelData.pcFolder
                                    description: syncRuleDelegate.modelData.mode === "two_way" && syncRuleDelegate.modelData.removeDeleted ? qsTr("Two-way sync · conflict copies kept · deletions go across")
                                        : syncRuleDelegate.modelData.mode === "two_way" ? qsTr("Two-way sync · conflict copies kept")
                                        : syncRuleDelegate.modelData.mode === "one_way_pc_to_phone" ? qsTr("One-way · PC to phone")
                                        : syncRuleDelegate.modelData.removeDeleted ? qsTr("One-way · phone to PC · removes files deleted on the phone")
                                        : qsTr("One-way · phone to PC")
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.edit
                                            text: qsTr("Edit")
                                            onClicked: folderSyncSheet.openToEdit(syncRuleDelegate.modelData)
                                        }
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.trash
                                            text: qsTr("Remove")
                                            onClicked: Preferences.removeFolderSyncRule(syncRuleDelegate.modelData.id)
                                        }
                                        Toggle {
                                            anchors.verticalCenter: parent.verticalCenter
                                            label: syncRuleDelegate.modelData.phoneFolder
                                            checked: Boolean(syncRuleDelegate.modelData.enabled)
                                            onToggled: (on) => Preferences.setFolderSyncRuleEnabled(syncRuleDelegate.modelData.id, on)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 7. SHORTCUTS & RULES
            // ================================================================
            Column {
                readonly property string settingsSection: "shortcuts"
                visible: page.currentSection === "shortcuts"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        // Row 1: Command palette | File shelf
                        Item {
                            id: shortcutsPairRow1
                            width: parent.width
                            readonly property bool splitCols: width >= 540
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(paletteShortcutRow.implicitHeight, shelfShortcutRow.implicitHeight)
                                : (paletteShortcutRow.implicitHeight + 1 + shelfShortcutRow.implicitHeight)

                            ListRow {
                                id: paletteShortcutRow
                                x: 0
                                y: shortcutsPairRow1.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: shortcutsPairRow1.colWidth
                                iconPath: Icons.search
                                title: qsTr("Command palette")
                                description: qsTr("Open from any app.")
                                Row {
                                    spacing: 6
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Preferences.commandPaletteHotkey !== "Ctrl+Alt+Space"
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Reset")
                                        onClicked: {
                                            paletteHotkeyInput.text = "Ctrl+Alt+Space"
                                            Preferences.commandPaletteHotkey = "Ctrl+Alt+Space"
                                        }
                                    }
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 124
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHighest
                                        border.width: paletteHotkeyInput.activeFocus ? 2 : 1
                                        border.color: paletteHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: paletteHotkeyInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            horizontalAlignment: TextInput.AlignHCenter
                                            font.family: Theme.fontUi
                                            font.pixelSize: 12
                                            color: Theme.surfaceContent
                                            selectionColor: Theme.primaryContainer
                                            selectedTextColor: Theme.primaryContainerContent
                                            clip: true
                                            text: Preferences.commandPaletteHotkey
                                            Keys.onPressed: (event) => {
                                                const combo = page.formatKeyCombo(event)
                                                if (combo.length > 0) {
                                                    text = combo
                                                    Preferences.commandPaletteHotkey = combo
                                                    event.accepted = true
                                                }
                                            }
                                            onEditingFinished: Preferences.commandPaletteHotkey = text.trim()
                                            Accessible.name: qsTr("Command palette shortcut")
                                        }
                                    }
                                }
                            }

                            Rectangle {
                                visible: shortcutsPairRow1.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !shortcutsPairRow1.splitCols
                                y: paletteShortcutRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: shelfShortcutRow
                                x: shortcutsPairRow1.splitCols ? (parent.width - width) : 0
                                y: shortcutsPairRow1.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (paletteShortcutRow.implicitHeight + 1)
                                width: shortcutsPairRow1.colWidth
                                iconPath: Icons.folder
                                title: qsTr("File shelf")
                                description: qsTr("Toggle screen-edge shelf.")
                                Row {
                                    spacing: 6
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Preferences.shelfHotkey !== "Ctrl+Alt+S"
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Reset")
                                        onClicked: {
                                            shelfHotkeyInput.text = "Ctrl+Alt+S"
                                            Preferences.shelfHotkey = "Ctrl+Alt+S"
                                        }
                                    }
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 124
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHighest
                                        border.width: shelfHotkeyInput.activeFocus ? 2 : 1
                                        border.color: shelfHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: shelfHotkeyInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            horizontalAlignment: TextInput.AlignHCenter
                                            font.family: Theme.fontUi
                                            font.pixelSize: 12
                                            color: Theme.surfaceContent
                                            selectionColor: Theme.primaryContainer
                                            selectedTextColor: Theme.primaryContainerContent
                                            clip: true
                                            text: Preferences.shelfHotkey
                                            Keys.onPressed: (event) => {
                                                const combo = page.formatKeyCombo(event)
                                                if (combo.length > 0) {
                                                    text = combo
                                                    Preferences.shelfHotkey = combo
                                                    event.accepted = true
                                                }
                                            }
                                            onEditingFinished: Preferences.shelfHotkey = text.trim()
                                            Accessible.name: qsTr("Shelf shortcut")
                                        }
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // Row 2: Take photo | Scan document
                        Item {
                            id: shortcutsPairRow2
                            width: parent.width
                            readonly property bool splitCols: width >= 540
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(photoShortcutRow.implicitHeight, scanShortcutRow.implicitHeight)
                                : (photoShortcutRow.implicitHeight + 1 + scanShortcutRow.implicitHeight)

                            ListRow {
                                id: photoShortcutRow
                                x: 0
                                y: shortcutsPairRow2.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: shortcutsPairRow2.colWidth
                                iconPath: Icons.camera
                                title: qsTr("Take photo")
                                description: qsTr("Capture & paste photo.")
                                Row {
                                    spacing: 6
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Preferences.continuityPhotoHotkey !== "Ctrl+Alt+C"
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Reset")
                                        onClicked: {
                                            photoHotkeyInput.text = "Ctrl+Alt+C"
                                            Preferences.continuityPhotoHotkey = "Ctrl+Alt+C"
                                        }
                                    }
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 124
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHighest
                                        border.width: photoHotkeyInput.activeFocus ? 2 : 1
                                        border.color: photoHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: photoHotkeyInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            horizontalAlignment: TextInput.AlignHCenter
                                            font.family: Theme.fontUi
                                            font.pixelSize: 12
                                            color: Theme.surfaceContent
                                            selectionColor: Theme.primaryContainer
                                            selectedTextColor: Theme.primaryContainerContent
                                            clip: true
                                            text: Preferences.continuityPhotoHotkey
                                            Keys.onPressed: (event) => {
                                                const combo = page.formatKeyCombo(event)
                                                if (combo.length > 0) {
                                                    text = combo
                                                    Preferences.continuityPhotoHotkey = combo
                                                    event.accepted = true
                                                }
                                            }
                                            onEditingFinished: Preferences.continuityPhotoHotkey = text.trim()
                                            Accessible.name: qsTr("Take photo shortcut")
                                        }
                                    }
                                }
                            }

                            Rectangle {
                                visible: shortcutsPairRow2.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !shortcutsPairRow2.splitCols
                                y: photoShortcutRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: scanShortcutRow
                                x: shortcutsPairRow2.splitCols ? (parent.width - width) : 0
                                y: shortcutsPairRow2.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (photoShortcutRow.implicitHeight + 1)
                                width: shortcutsPairRow2.colWidth
                                iconPath: Icons.clipboardList
                                title: qsTr("Scan document")
                                description: qsTr("Scan & paste document.")
                                Row {
                                    spacing: 6
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Preferences.continuityScanHotkey !== "Ctrl+Alt+D"
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Reset")
                                        onClicked: {
                                            scanHotkeyInput.text = "Ctrl+Alt+D"
                                            Preferences.continuityScanHotkey = "Ctrl+Alt+D"
                                        }
                                    }
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 124
                                        height: 32
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHighest
                                        border.width: scanHotkeyInput.activeFocus ? 2 : 1
                                        border.color: scanHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                        TextInput {
                                            id: scanHotkeyInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 8
                                            anchors.rightMargin: 8
                                            verticalAlignment: TextInput.AlignVCenter
                                            horizontalAlignment: TextInput.AlignHCenter
                                            font.family: Theme.fontUi
                                            font.pixelSize: 12
                                            color: Theme.surfaceContent
                                            selectionColor: Theme.primaryContainer
                                            selectedTextColor: Theme.primaryContainerContent
                                            clip: true
                                            text: Preferences.continuityScanHotkey
                                            Keys.onPressed: (event) => {
                                                const combo = page.formatKeyCombo(event)
                                                if (combo.length > 0) {
                                                    text = combo
                                                    Preferences.continuityScanHotkey = combo
                                                    event.accepted = true
                                                }
                                            }
                                            onEditingFinished: Preferences.continuityScanHotkey = text.trim()
                                            Accessible.name: qsTr("Scan document shortcut")
                                        }
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // Types the newest one-time code (#744). Windows only for now:
                        // elsewhere the shortcut's keys are still down when typing starts.
                        ListRow {
                            id: typeOtpShortcutRow
                            readonly property bool supported: Qt.platform.os === "windows"
                            width: parent.width
                            iconPath: Icons.lock
                            title: qsTr("Type latest code")
                            description: supported
                                ? qsTr("Types the newest one-time code from the last 2 minutes into the field you're in. The clipboard isn't used.")
                                : qsTr("Typing a code with a shortcut works on Windows for now.")
                            opacity: supported ? 1.0 : 0.5
                            Row {
                                spacing: 6
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                                        && Preferences.typeOtpHotkey !== "Ctrl+Alt+O"
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Reset")
                                    onClicked: {
                                        typeOtpHotkeyInput.text = "Ctrl+Alt+O"
                                        Preferences.typeOtpHotkey = "Ctrl+Alt+O"
                                    }
                                }
                                Rectangle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                                    width: 124
                                    height: 32
                                    radius: Theme.radiusSm
                                    color: Theme.surfaceContainerHighest
                                    border.width: typeOtpHotkeyInput.activeFocus ? 2 : 1
                                    border.color: typeOtpHotkeyInput.activeFocus ? Theme.primary : Theme.outlineVariant
                                    TextInput {
                                        id: typeOtpHotkeyInput
                                        anchors.fill: parent
                                        anchors.leftMargin: 8
                                        anchors.rightMargin: 8
                                        verticalAlignment: TextInput.AlignVCenter
                                        horizontalAlignment: TextInput.AlignHCenter
                                        font.family: Theme.fontUi
                                        font.pixelSize: 12
                                        color: Theme.surfaceContent
                                        selectionColor: Theme.primaryContainer
                                        selectedTextColor: Theme.primaryContainerContent
                                        clip: true
                                        text: Preferences.typeOtpHotkey
                                        Keys.onPressed: (event) => {
                                            const combo = page.formatKeyCombo(event)
                                            if (combo.length > 0) {
                                                text = combo
                                                Preferences.typeOtpHotkey = combo
                                                event.accepted = true
                                            }
                                        }
                                        onEditingFinished: Preferences.typeOtpHotkey = text.trim()
                                        Accessible.name: qsTr("Type latest code shortcut")
                                    }
                                }
                                Toggle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: qsTr("Type latest code")
                                    enabled: typeOtpShortcutRow.supported
                                    checked: typeOtpShortcutRow.supported && Preferences.typeOtpHotkeyOn
                                    onToggled: (on) => Preferences.typeOtpHotkeyOn = on
                                }
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.bolt
                            title: qsTr("Trigger-action rules")
                            description: qsTr("Run actions when your phone connects, disconnects, moves away, or rings.")
                            Row {
                                spacing: 8
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.plus
                                    text: qsTr("Lock PC on disconnect")
                                    onClicked: Preferences.addAutomationRule("phone_disconnected", "lock_pc", "")
                                }
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.plus
                                    text: qsTr("Lock PC when phone moves away")
                                    onClicked: Preferences.addAutomationRule("phone_moved_away", "lock_pc", "")
                                }
                                Button {
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.plus
                                    text: qsTr("Pause media on ring")
                                    onClicked: Preferences.addAutomationRule("call_ringing", "pause_pc_media", "")
                                }
                            }
                        }
                        Repeater {
                            model: { try { return JSON.parse(Preferences.automationRulesJson || "[]") } catch (e) { return [] } }
                            delegate: Column {
                                id: autoRuleDelegate
                                required property var modelData
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: Icons.bolt
                                    title: page.formatTrigger(autoRuleDelegate.modelData.trigger) + " → " + page.formatAction(autoRuleDelegate.modelData.actionKind)
                                    description: autoRuleDelegate.modelData.actionArg && autoRuleDelegate.modelData.actionArg.length > 0
                                        ? autoRuleDelegate.modelData.actionArg
                                        : ""
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.trash
                                            text: qsTr("Remove")
                                            onClicked: Preferences.removeAutomationRule(autoRuleDelegate.modelData.id)
                                        }
                                        Toggle {
                                            anchors.verticalCenter: parent.verticalCenter
                                            label: autoRuleDelegate.modelData.trigger
                                            checked: Boolean(autoRuleDelegate.modelData.enabled)
                                            onToggled: (on) => Preferences.setAutomationRuleEnabled(autoRuleDelegate.modelData.id, on)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // OBS Studio, for Deck tiles that run "obs:" commands.
                Card {
                    id: obsCard
                    width: parent.width
                    property bool hasPassword: Preferences.obsHasPassword()
                    Column {
                        width: parent.width
                        spacing: 12
                        ListRow {
                            width: parent.width
                            iconPath: Icons.terminal
                            title: qsTr("OBS Studio")
                            description: qsTr("For Deck tiles that run obs: commands. Turn on OBS's WebSocket server in Tools › WebSocket Server Settings.")
                        }
                        Row {
                            spacing: 10
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: qsTr("Port")
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 76
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: obsPortEdit.activeFocus ? 2 : 1
                                border.color: obsPortEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: obsPortEdit
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    horizontalAlignment: TextInput.AlignHCenter
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    font.family: Theme.fontMono
                                    font.pixelSize: 12
                                    text: String(Preferences.obsPort())
                                    validator: IntValidator { bottom: 1024; top: 65535 }
                                    Accessible.name: qsTr("OBS WebSocket port")
                                }
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: qsTr("Password")
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: 180
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.surfaceContainerHighest
                                border.width: obsPasswordEdit.activeFocus ? 2 : 1
                                border.color: obsPasswordEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                                TextInput {
                                    id: obsPasswordEdit
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    font.pixelSize: 12
                                    echoMode: TextInput.Password
                                    passwordCharacter: "\u2022"
                                    Accessible.name: qsTr("OBS WebSocket password")
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Theme.hintShown(obsPasswordEdit) && !obsPasswordEdit.activeFocus
                                        role: "bodySmall"
                                        muted: true
                                        text: obsCard.hasPassword ? qsTr("Saved") : qsTr("None")
                                    }
                                }
                            }
                        }
                        Row {
                            spacing: 8
                            Button {
                                size: "sm"
                                text: qsTr("Save")
                                onClicked: {
                                    Preferences.saveObs(parseInt(obsPortEdit.text) || Preferences.obsPort(),
                                                        obsPasswordEdit.text, obsPasswordEdit.text.length > 0)
                                    obsPasswordEdit.text = ""
                                    obsCard.hasPassword = Preferences.obsHasPassword()
                                }
                            }
                            Button {
                                size: "sm"
                                variant: "tonal"
                                text: qsTr("Test connection")
                                onClicked: Preferences.testObs()
                            }
                            Button {
                                size: "sm"
                                variant: "tonal"
                                visible: obsCard.hasPassword
                                text: qsTr("Remove password")
                                onClicked: {
                                    Preferences.saveObs(Preferences.obsPort(), "", true)
                                    obsCard.hasPassword = Preferences.obsHasPassword()
                                }
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 8. STORAGE & PRIVACY
            // ================================================================
            Column {
                readonly property string settingsSection: "storage"
                visible: page.currentSection === "storage"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        ListRow {
                            width: parent.width
                            visible: Qt.platform.os !== "osx"
                            iconPath: Icons.lock
                            title: qsTr("Sync copied passwords")
                            description: qsTr("Also sends what password managers mark private. It leaves the phone's clipboard after a minute where Android allows it, and is never kept in history.")
                            Toggle {
                                label: qsTr("Sync copied passwords")
                                checked: Preferences.syncPasswords
                                onToggled: (on) => Preferences.syncPasswords = on
                            }
                        }
                        Divider {
                            width: parent.width
                            visible: Qt.platform.os !== "osx"
                        }
                        ListRow {
                            width: parent.width
                            visible: Preferences.hideFromScreenCaptureSupported
                            iconPath: Icons.eyeOff
                            title: qsTr("Hide from screen sharing")
                            description: qsTr("Keep NectarLink windows, mirrored screens, and popups out of screen shares and screenshots.")
                            Toggle {
                                label: qsTr("Hide from screen sharing")
                                checked: Preferences.hideFromScreenCapture
                                onToggled: (on) => Preferences.hideFromScreenCapture = on
                            }
                        }
                        Divider {
                            width: parent.width
                            visible: Preferences.hideFromScreenCaptureSupported
                        }
                        // The one call home that isn't asked for each time (#534).
                        ListRow {
                            width: parent.width
                            iconPath: Icons.shield
                            title: qsTr("Send an anonymous daily count")
                            newKey: "daily-count"
                            description: qsTr("Once a day: the app's version, the platform and model, and how often each feature worked or failed. No ID and nothing personal.")
                            Toggle {
                                label: qsTr("Send an anonymous daily count")
                                checked: Preferences.dailyCount
                                onToggled: (on) => Preferences.dailyCount = on
                            }
                        }
                        Divider { width: parent.width }

                        // Row 1: Clipboard history | Notification history
                        Item {
                            id: historyPairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(clipHistRow.implicitHeight, notifHistRow.implicitHeight)
                                : (clipHistRow.implicitHeight + 1 + notifHistRow.implicitHeight)

                            ListRow {
                                id: clipHistRow
                                x: 0
                                y: historyPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: historyPairRow.colWidth
                                iconPath: Icons.clipboard
                                title: qsTr("Clipboard history")
                                description: {
                                    const count = Number(page.retentionSummary.clipboardItems || 0)
                                    const size = page.formatRetentionBytes(page.retentionSummary.clipboardBytes)
                                    return qsTr("%1 clips · %2 · kept 7 days").arg(count).arg(size)
                                }
                                Row {
                                    spacing: 8
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Number(page.retentionSummary.clipboardItems || 0) > 0
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Clear")
                                        onClicked: clearOneSheet.ask(
                                            qsTr("Clear clipboard history?"),
                                            qsTr("Deletes the clips kept on this PC. What's on the clipboard now stays."),
                                            () => {
                                                AppController.clearClipboardHistory()
                                                AppController.refreshDataRetention()
                                            })
                                    }
                                    Toggle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        label: qsTr("Clipboard history")
                                        checked: Preferences.clipboardHistory
                                        onToggled: (on) => {
                                            Preferences.clipboardHistory = on
                                            AppController.refreshDataRetention()
                                        }
                                    }
                                }
                            }

                            Rectangle {
                                visible: historyPairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !historyPairRow.splitCols
                                y: clipHistRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: notifHistRow
                                x: historyPairRow.splitCols ? (parent.width - width) : 0
                                y: historyPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (clipHistRow.implicitHeight + 1)
                                width: historyPairRow.colWidth
                                iconPath: Icons.bell
                                title: qsTr("Notification history")
                                description: {
                                    const count = Number(page.retentionSummary.notificationHistory || 0)
                                    const size = page.formatRetentionBytes(page.retentionSummary.notificationImageBytes)
                                    return qsTr("%1 alerts · %2").arg(count).arg(size)
                                }
                                Row {
                                    spacing: 8
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Number(page.retentionSummary.notificationHistory || 0) > 0
                                                 || Number(page.retentionSummary.notificationImageBytes || 0) > 0
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Clear")
                                        onClicked: clearOneSheet.ask(
                                            qsTr("Clear notification history?"),
                                            qsTr("Deletes the notifications kept after they went away. Ones still showing stay."),
                                            () => AppController.clearNotificationHistory())
                                    }
                                    Toggle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        label: qsTr("Notification history")
                                        checked: NotificationList.historyEnabled
                                        onToggled: (on) => {
                                            NotificationList.setHistoryEnabled(on)
                                            AppController.refreshDataRetention()
                                        }
                                    }
                                }
                            }
                        }

                        // How long it's kept (#442).
                        Divider { width: parent.width; visible: NotificationList.historyEnabled }
                        ListRow {
                            width: parent.width
                            visible: NotificationList.historyEnabled
                            iconPath: Icons.history
                            title: qsTr("Keep notification history for")
                            newKey: "notification-history"
                            description: qsTr("Notifications that went away stay in the feed's history this long.")
                            Segmented {
                                options: [
                                    { value: "1", label: qsTr("1 day") },
                                    { value: "3", label: qsTr("3 days") },
                                    { value: "7", label: qsTr("1 week") },
                                    { value: "30", label: qsTr("30 days") }
                                ]
                                value: String(Preferences.notificationHistoryDays)
                                onPicked: (days) => {
                                    Preferences.notificationHistoryDays = Number(days)
                                    AppController.refreshDataRetention()
                                }
                            }
                        }

                        Divider { width: parent.width }
                        // 2. Cross-device timeline
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: Icons.history
                            title: qsTr("Cross-device timeline")
                            description: {
                                const count = Number(page.retentionSummary.timelineItems || 0)
                                return count === 1
                                    ? qsTr("1 item stored (max 5,000).")
                                    : qsTr("%1 items stored (max 5,000).").arg(count)
                            }
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Number(page.retentionSummary.timelineItems || 0) > 0
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Clear")
                                    onClicked: clearOneSheet.ask(
                                        qsTr("Clear the Timeline?"),
                                        qsTr("Deletes the Timeline's entries on this PC. Files stay where they were saved."),
                                        () => {
                                            TimelineModel.clearAll()
                                            AppController.refreshDataRetention()
                                        })
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Open")
                                    onClicked: AppController.currentPage = "timeline"
                                }
                                Segmented {
                                    anchors.verticalCenter: parent.verticalCenter
                                    options: [
                                        { value: "30", label: qsTr("30d") },
                                        { value: "90", label: qsTr("90d") },
                                        { value: "365", label: qsTr("1y") },
                                        { value: "0", label: qsTr("All") }
                                    ]
                                    value: String(Preferences.timelineRetentionDays)
                                    onPicked: (value) => {
                                        Preferences.timelineRetentionDays = Number(value)
                                        AppController.refreshDataRetention()
                                    }
                                }
                            }
                        }
                        Divider { width: parent.width }
                        // 3. Cached messages & conversations
                        ListRow {
                            width: parent.width
                            iconPath: Icons.messages
                            title: qsTr("Cached messages")
                            description: {
                                const chatThreads = Number(page.retentionSummary.chatThreads || 0)
                                const smsThreads = Number(page.retentionSummary.cachedSmsThreads || 0)
                                const convs = chatThreads + smsThreads
                                const totalMsgs = Number(page.retentionSummary.chatMessages || 0)
                                                  + Number(page.retentionSummary.cachedSmsMessages || 0)
                                const size = page.formatRetentionBytes(page.retentionSummary.messageAttachmentBytes)
                                const convPart = convs === 1 ? qsTr("1 chat") : qsTr("%1 chats").arg(convs)
                                const msgPart = totalMsgs === 1 ? qsTr("1 message") : qsTr("%1 messages").arg(totalMsgs)
                                return qsTr("%1 · %2 · %3 · kept 90 days")
                                    .arg(convPart)
                                    .arg(msgPart)
                                    .arg(size)
                            }
                            Button {
                                variant: "text"
                                size: "sm"
                                visible: Number(page.retentionSummary.chatThreads || 0) > 0
                                         || Number(page.retentionSummary.cachedSmsThreads || 0) > 0
                                         || Number(page.retentionSummary.chatMessages || 0) > 0
                                         || Number(page.retentionSummary.cachedSmsMessages || 0) > 0
                                         || Number(page.retentionSummary.messageAttachmentBytes || 0) > 0
                                text: qsTr("Clear")
                                onClicked: AppController.clearMessageCache()
                            }
                        }
                        Divider { width: parent.width }
                        // 4. Photo thumbnails & Transfer history side-by-side
                        Item {
                            id: cachePairRow
                            width: parent.width
                            readonly property bool splitCols: width >= 460
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(photoCacheRow.implicitHeight, transferHistRow.implicitHeight)
                                : (photoCacheRow.implicitHeight + 1 + transferHistRow.implicitHeight)

                            ListRow {
                                id: photoCacheRow
                                x: 0
                                y: cachePairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: cachePairRow.colWidth
                                iconPath: Icons.photo
                                title: qsTr("Photo thumbnails")
                                description: {
                                    const files = Number(page.retentionSummary.photoThumbFiles || 0)
                                    const size = page.formatRetentionBytes(page.retentionSummary.photoThumbBytes)
                                    return qsTr("%1 cached · %2 · kept 30 days").arg(files).arg(size)
                                }
                                Button {
                                    variant: "text"
                                    size: "sm"
                                    visible: Number(page.retentionSummary.photoThumbFiles || 0) > 0
                                    text: qsTr("Clear")
                                    onClicked: AppController.clearPhotoThumbnails()
                                }
                            }

                            Rectangle {
                                visible: cachePairRow.splitCols
                                x: Math.floor(parent.width / 2)
                                y: 8
                                width: 1
                                height: Math.max(24, parent.height - 16)
                                color: Theme.outlineVariant
                            }

                            Divider {
                                visible: !cachePairRow.splitCols
                                y: photoCacheRow.implicitHeight
                                width: parent.width
                            }

                            ListRow {
                                id: transferHistRow
                                x: cachePairRow.splitCols ? (parent.width - width) : 0
                                y: cachePairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (photoCacheRow.implicitHeight + 1)
                                width: cachePairRow.colWidth
                                iconPath: Icons.send
                                title: qsTr("Transfer history")
                                description: {
                                    const records = Number(page.retentionSummary.receivedFileRecords || 0)
                                    return qsTr("%1 records · kept with timeline").arg(records)
                                }
                                Button {
                                    variant: "text"
                                    size: "sm"
                                    visible: Number(page.retentionSummary.receivedFileRecords || 0) > 0
                                    text: qsTr("Clear")
                                    onClicked: clearOneSheet.ask(
                                        qsTr("Clear transfer history?"),
                                        qsTr("Deletes the list of past transfers. The files stay where they were saved."),
                                        () => AppController.clearReceivedFileHistory())
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.photo
                            title: qsTr("Clear photo thumbnails when disconnected")
                            description: qsTr("Remove cached photo thumbnails from this PC as soon as a phone disconnects.")
                            Toggle {
                                label: qsTr("Clear photo thumbnails when disconnected")
                                checked: Preferences.clearPhotoThumbnailsOnDisconnect
                                onToggled: (on) => Preferences.clearPhotoThumbnailsOnDisconnect = on
                            }
                        }

                        Divider { width: parent.width }
                        // 5. Clear everything
                        ListRow {
                            width: parent.width
                            iconPath: Icons.trash
                            title: qsTr("Clear all local history & caches")
                            description: qsTr("Wipes local history and caches; keeps paired devices and settings.")
                            Button {
                                variant: "outline"
                                size: "sm"
                                iconPath: Icons.trash
                                text: qsTr("Clear everything…")
                                onClicked: clearEverythingSheet.open()
                            }
                        }
                    }
                }
            }

            // ================================================================
            // INSTALL ON A PHONE (over USB): loaded only while open, so its
            // checks for phones run only then.
            // ================================================================
            Loader {
                active: page.active && page.currentSection === "install_phone"
                visible: active
                width: visible ? parent.width : 0
                sourceComponent: Component {
                    PhoneInstallPane { width: parent ? parent.width : 0 }
                }
            }

            // ================================================================
            // AI AGENTS
            // ================================================================
            AgentsSection {
                readonly property string settingsSection: "agents"
                visible: page.currentSection === "agents"
                width: visible ? parent.width : 0
            }

            // ================================================================
            // 9. CONNECTION & ABOUT
            // ================================================================
            Column {
                readonly property string settingsSection: "connection"
                visible: page.currentSection === "connection"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.wifi
                            title: qsTr("Connection Doctor")
                            description: qsTr("Diagnose and fix firewall, network, or VPN issues.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Check")
                                onClicked: AppController.runDoctor()
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.signal
                            title: qsTr("Connect over mobile data")
                            description: qsTr("Stay connected over LTE/5G or relay when away from Wi-Fi.")
                            Toggle {
                                checked: Preferences.awayMode
                                onToggled: function(v) { Preferences.awayMode = v }
                            }
                        }
                        Divider { width: parent.width }
                        // #439: off, NectarLink never asks a phone on a cable for USB debugging.
                        ListRow {
                            width: parent.width
                            iconPath: Icons.usb
                            title: qsTr("Use USB debugging")
                            newKey: "usb-debugging"
                            description: Preferences.usbDebugging !== Preferences.usbDebuggingAtStart()
                                ? qsTr("Applies when NectarLink restarts.")
                                : Preferences.usbDebugging
                                    ? qsTr("Connect, pair, install the app and start Elevated over a USB cable. Your phone asks once to allow USB debugging.")
                                    : qsTr("Off: NectarLink never asks a phone on a cable for USB debugging. Wi-Fi works as usual.")
                            Toggle {
                                label: qsTr("Use USB debugging")
                                checked: Preferences.usbDebugging
                                onToggled: function(v) { Preferences.usbDebugging = v }
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os !== "osx" }
                        // #313: a phone paired over Bluetooth stays reachable without Wi-Fi or data.
                        ListRow {
                            width: parent.width
                            visible: Qt.platform.os !== "osx"
                            iconPath: Icons.bluetooth
                            title: qsTr("Bluetooth when there's no network")
                            newKey: "bluetooth-link"
                            description: qsTr("A phone paired with this PC in Bluetooth settings stays connected without Wi-Fi or data, for notifications, texts, calls and the clipboard. Turn it on in the phone's Settings too.")
                            Toggle {
                                label: qsTr("Bluetooth when there's no network")
                                checked: Preferences.bluetoothLink
                                onToggled: function(v) { Preferences.bluetoothLink = v }
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os === "linux" }
                        ListRow {
                            width: parent.width
                            visible: Qt.platform.os === "linux"
                            iconPath: Icons.wifi
                            title: qsTr("Network interface")
                            description: qsTr("Local connections switch after a restart. Relays switch right away if the app started with an interface selected.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: Preferences.networkInterface || qsTr("System default")
                                onClicked: {
                                    networkInterfaceSheet.options = JSON.parse(AppController.networkInterfaces())
                                    networkInterfaceSheet.failed = false
                                    networkInterfaceSheet.open()
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.globe
                            title: qsTr("Iroh relay servers")
                            description: qsTr("View active routes, check latency and manage relay servers.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Manage")
                                onClicked: relaySheet.open()
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.power
                            title: qsTr("Wake from your phone")
                            description: {
                                const adapter = AppController.wakeAdapter
                                const state = AppController.wakeState
                                if (state === "none" || adapter.length === 0)
                                    return qsTr("No active network adapter found.")
                                if (state === "enabled")
                                    return qsTr("%1 · Wake on Magic Packet ready.").arg(adapter)
                                return qsTr("%1 · Enable Wake on Magic Packet in Device Manager.").arg(adapter)
                            }
                            Row {
                                spacing: 6
                                StatusDot {
                                    anchors.verticalCenter: parent.verticalCenter
                                    online: AppController.wakeState === "enabled"
                                }
                                Txt {
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "bodySmall"
                                    muted: true
                                    text: AppController.wakeState === "enabled" ? qsTr("Ready")
                                        : AppController.wakeState === "disabled"
                                          ? (Qt.platform.os === "windows" ? qsTr("Off in Windows") : qsTr("Off in the adapter's settings"))
                                        : AppController.wakeState === "unknown" ? qsTr("Check settings")
                                        : qsTr("No adapter")
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.terminal
                            title: qsTr("Local automation API")
                            description: Preferences.localApiEnabled
                                ? qsTr("Listening on 127.0.0.1:%1 · Token in %2").arg(Preferences.localApiPort).arg(Preferences.localApiTokenPath)
                                : qsTr("Local HTTP/SSE server (127.0.0.1:%1) for scripts and tools.").arg(Preferences.localApiPort)
                            Row {
                                spacing: 10
                                Rectangle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 76
                                    height: 32
                                    radius: Theme.radiusSm
                                    color: Theme.surfaceContainerHighest
                                    border.width: localApiPortEdit.activeFocus ? 2 : 1
                                    border.color: localApiPortEdit.activeFocus ? Theme.primary : Theme.outlineVariant
                                    TextInput {
                                        id: localApiPortEdit
                                        anchors.fill: parent
                                        anchors.leftMargin: 8
                                        anchors.rightMargin: 8
                                        verticalAlignment: TextInput.AlignVCenter
                                        horizontalAlignment: TextInput.AlignHCenter
                                        color: Theme.surfaceContent
                                        selectionColor: Theme.primaryContainer
                                        selectedTextColor: Theme.primaryContainerContent
                                        font.family: Theme.fontMono
                                        font.pixelSize: 12
                                        text: String(Preferences.localApiPort)
                                        validator: IntValidator { bottom: 1024; top: 65535 }
                                        onEditingFinished: {
                                            const parsed = parseInt(text, 10)
                                            if (!isNaN(parsed) && parsed >= 1024 && parsed <= 65535)
                                                Preferences.localApiPort = parsed
                                            else
                                                text = String(Preferences.localApiPort)
                                        }
                                    }
                                }
                                Toggle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: qsTr("Local automation API")
                                    checked: Preferences.localApiEnabled
                                    onToggled: (on) => Preferences.localApiEnabled = on
                                }
                            }
                        }
                        Divider { width: parent.width; visible: Preferences.localApiEnabled }
                        ListRow {
                            width: parent.width
                            visible: Preferences.localApiEnabled
                            iconPath: Icons.bell
                            title: qsTr("Notifications and messages")
                            newKey: "api-notifications"
                            description: qsTr("Tools using the API can also read your phones' notifications and conversations. Apps you hide stay hidden.")
                            Toggle {
                                anchors.verticalCenter: parent.verticalCenter
                                label: qsTr("Notifications and messages")
                                checked: Preferences.localApiPrivate
                                onToggled: (on) => Preferences.localApiPrivate = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.desktop
                            title: qsTr("NectarLink %1").arg(AppController.version)
                            description: qsTr("This PC: %1").arg(AppController.deviceName)
                            Row {
                                spacing: 8
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "outline"
                                    size: "sm"
                                    iconPath: Icons.folder
                                    text: qsTr("Open logs")
                                    onClicked: Qt.openUrlExternally(AppController.logsUrl())
                                }
                                Button {
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "outline"
                                    size: "sm"
                                    iconPath: Icons.warning
                                    text: qsTr("Report a problem")
                                    onClicked: Report.open()
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.terminal
                            title: qsTr("Detailed log")
                            description: qsTr("Logs more about the USB cable, the connection and calls' sound, to find what went wrong. Names, numbers and messages are never logged.")
                            Toggle {
                                label: qsTr("Detailed log")
                                checked: Preferences.detailedLog
                                onToggled: (on) => Preferences.detailedLog = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.code
                            title: qsTr("View the log")
                            description: qsTr("The end of this app's log, as it goes. Pick a word to show only the lines with it, such as usb.")
                            Button {
                                variant: "outline"
                                size: "sm"
                                text: qsTr("View")
                                onClicked: logSheet.show()
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.compass
                            title: qsTr("Setup walkthrough")
                            description: qsTr("Re-open the setup guide.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Preferences.restartWalkthrough()
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.book
                            title: qsTr("Features guide")
                            description: qsTr("What each feature needs and where to find it.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: AppController.currentPage = "guide"
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 10. UPDATES (#558)
            // ================================================================
            Column {
                readonly property string settingsSection: "updates"
                visible: page.currentSection === "updates"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.download
                            title: qsTr("NectarLink %1").arg(AppController.version)
                            description: AppController.updateStatus.length > 0
                                         ? AppController.updateStatus
                                         : !AppController.canUpdate
                                         ? qsTr("This copy doesn't update itself: it runs from its folder, or it's the Mac app, which doesn't yet.")
                                         : AppController.updateCheckedAt > 0
                                         ? qsTr("Last checked %1").arg(new Date(AppController.updateCheckedAt * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat))
                                         : qsTr("Not checked yet.")
                            Row {
                                spacing: 8
                                // The download's progress, or a spinner while its size isn't known.
                                Rectangle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: AppController.updateBusy && AppController.updateProgress >= 0
                                    width: 120
                                    height: 4
                                    radius: 2
                                    color: Theme.surfaceContainerHighest
                                    Accessible.role: Accessible.ProgressBar
                                    Accessible.name: qsTr("Update download")
                                    Rectangle {
                                        height: parent.height
                                        radius: parent.radius
                                        width: parent.width * Math.max(0, Math.min(1, AppController.updateProgress))
                                        color: Theme.primary
                                        Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180 } }
                                    }
                                }
                                Spinner {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: AppController.updateBusy && AppController.updateProgress < 0
                                }
                                Button {
                                    visible: AppController.canUpdate
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: "sm"
                                    variant: AppController.updateVersion.length > 0 ? "fill" : "tonal"
                                    iconPath: Icons.refresh
                                    enabled: !AppController.updateBusy
                                    text: AppController.updateVersion.length > 0
                                          ? qsTr("Update to %1").arg(AppController.updateVersion)
                                          : qsTr("Check for updates")
                                    onClicked: AppController.updateVersion.length > 0
                                               ? AppController.installUpdate() : AppController.checkForUpdates()
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.whatsNew
                            title: qsTr("What's new")
                            description: qsTr("What changed since your last update.")
                            Button {
                                text: qsTr("Open")
                                variant: "tonal"
                                size: "sm"
                                onClicked: AppController.openWhatsNew()
                            }
                        }
                        Divider { width: parent.width; visible: AppController.canUpdate }
                        ListRow {
                            width: parent.width
                            visible: AppController.canUpdate
                            iconPath: Icons.refresh
                            title: qsTr("Check for updates")
                            description: Preferences.updateChannel === "nightly"
                                         ? qsTr("Looks for a new build every couple of hours, and tells your phone.")
                                         : qsTr("Looks for a new release twice a day, and tells your phone.")
                            Toggle {
                                label: qsTr("Check for updates")
                                checked: Preferences.autoUpdate
                                onToggled: (on) => Preferences.autoUpdate = on
                            }
                        }
                        ListRow {
                            width: parent.width
                            visible: AppController.canUpdate
                            iconPath: Icons.moon
                            title: qsTr("Update channel")
                            description: (Preferences.updateChannel === "nightly"
                                          ? qsTr("The newest build from every couple of hours, with the latest fixes and features, and sometimes new bugs. Back on Stable, this PC keeps its build until the next release is newer.")
                                          : qsTr("Releases, tested and less often."))
                                         + (Preferences.updateChannelShared
                                            ? " " + qsTr("It's the same for everyone who uses NectarLink on this PC.")
                                            : "")
                            Segmented {
                                options: [
                                    { value: "stable", label: qsTr("Stable") },
                                    { value: "nightly", label: qsTr("Nightly") }
                                ]
                                value: Preferences.updateChannel
                                onPicked: (value) => Preferences.updateChannel = value
                            }
                        }
                        ListRow {
                            width: parent.width
                            visible: AppController.canInstallUnattended
                            enabled: Preferences.autoUpdate
                            opacity: enabled ? 1 : 0.5
                            iconPath: Icons.download
                            title: qsTr("Install updates automatically")
                            description: qsTr("When nobody is using the PC and nothing is in progress.")
                            Toggle {
                                label: qsTr("Install updates automatically")
                                checked: Preferences.installUpdates
                                onToggled: (on) => Preferences.installUpdates = on
                            }
                        }
                    }
                }
            }

            // ================================================================
            // 11. COMMUNITY (id "support", as links to it already say)
            // ================================================================
            Column {
                readonly property string settingsSection: "support"
                visible: page.currentSection === "support"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.brandDiscord
                            iconFilled: true
                            title: qsTr("Discord")
                            description: qsTr("Our server. Ask questions, share ideas and try new builds with others.")
                            Button {
                                objectName: "discordButton"
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Links.open("discord")
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.brandX
                            iconFilled: true
                            title: "𝕏"
                            description: qsTr("Follow me. I post what's coming to NectarLink and other things I make.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Links.open("x")
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.brandGitHub
                            iconFilled: true
                            title: qsTr("GitHub")
                            description: qsTr("Source code, issues and releases.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Links.open("repo")
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.heart
                            title: qsTr("Support NectarLink")
                            description: qsTr("NectarLink is free and open source. If it makes your days a little easier, you can help keep it going. Thank you!")
                            Button {
                                objectName: "supportButton"
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Support")
                                onClicked: Links.open("donate")
                            }
                        }
                    }
                }
            }

            // ================================================================
            // REPORT A PROBLEM
            // ================================================================
            Column {
                readonly property string settingsSection: "report"
                visible: page.currentSection === "report"
                width: visible ? parent.width : 0
                spacing: Theme.gutter

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.warning
                            title: qsTr("Report a problem")
                            description: qsTr("Tell us what went wrong. You see the whole report before it goes anywhere.")
                            Button {
                                variant: "fill"
                                size: "sm"
                                text: qsTr("Start")
                                onClicked: Report.open()
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: Icons.messages
                            title: qsTr("Your reports")
                            description: qsTr("The reports you sent, the answers to them, and a place to reply without a GitHub account.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Report.openConversations("")
                            }
                        }
                    }
                }
            }

            // Quit NectarLink after the last section in a narrow window, where
            // there's no rail to pin it to (#814).
            Column {
                visible: !page.wideLayout
                width: parent.width
                spacing: 8
                Divider { width: parent.width }
                QuitRow {
                    id: quitFooterNarrow
                    width: parent.width
                }
            }
        }
    }

    Connections {
        target: AppController
        function onHighlightTargetChanged() { page.applyHighlight(AppController.highlightTarget) }
    }
    // A settings:<section>[:<row>] link (the Features guide, the Island menu).
    function applyHighlight(tgt) {
        if (tgt.startsWith("settings:")) {
            const parts = tgt.split(":")
            if (parts[1] === "quit") {
                page.focusQuit()
                return
            }
            if (parts.length > 1) {
                let sec = parts[1]
                if (sec === "camera") sec = "camera_audio"
                else if (sec === "clipboard") sec = "files_sync"
                else if (sec === "surfaces" || sec === "automation") sec = "shortcuts"
                page.currentSection = sec
                if (sec === "general" && parts[2] === "on-close") {
                    page.pendingRow = closeChoiceRow
                    scrollToRow.restart()
                }
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget.startsWith("settings:") ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }

    // Synced folders: which phone folder, where on this PC, and which way.
    Sheet {
        id: folderSyncSheet
        property string phoneId
        // Editing this rule, or adding when empty (#491).
        property string editId: ""
        // Phone folders picked from the chips (several at once when adding),
        // plus one typed in.
        property var picked: []
        property string typed: ""
        // The PC folder the user chose; empty until then, when each phone
        // folder gets its own suggested one.
        property string pcBase: ""
        // In the chosen folder, each phone folder gets a folder of its name (#491).
        property bool keepNames: true
        property string mode: "one_way_phone_to_pc"
        property bool removeDeleted: false
        readonly property var common: ["DCIM/Camera", "Pictures/Screenshots", "Download", "Documents", "Music", "Movies", "Recordings"]
        function tidy(folder) {
            return folder.split(/[\/\\]/).map(p => p.trim()).filter(p => p.length > 0 && p !== ".").join("/")
        }
        function folderOk(folder) { return folder.length > 0 && folder.split("/").indexOf("..") < 0 }
        readonly property var phoneFolders: {
            const all = picked.slice()
            const t = tidy(typed)
            if (folderOk(t) && all.indexOf(t) < 0) all.push(t)
            return all
        }
        // Where each phone folder goes on this PC.
        function pcFolderFor(folder) {
            if (pcBase.length === 0) return Preferences.suggestedSyncFolder(folder)
            return keepNames ? Preferences.pcFolderKeepingName(pcBase, folder) : pcBase
        }
        readonly property bool ready: phoneFolders.length > 0
            && phoneFolders.every(f => pcFolderFor(f).length > 0)
            && (editId.length > 0 ? phoneFolders.length === 1 : true)
        cardWidth: 480

        function openFor(id) {
            phoneId = id
            editId = ""
            mode = "one_way_phone_to_pc"
            removeDeleted = false
            pcBase = ""
            keepNames = true
            picked = ["DCIM/Camera"]
            typed = ""
            phoneFolderInput.text = ""
            open()
        }
        function openToEdit(rule) {
            phoneId = rule.phoneId
            editId = rule.id
            mode = rule.mode
            removeDeleted = Boolean(rule.removeDeleted)
            picked = [rule.phoneFolder]
            typed = ""
            phoneFolderInput.text = ""
            // Kept as it is: the chosen folder, exactly.
            pcBase = rule.pcFolder
            keepNames = false
            open()
        }
        function togglePhoneFolder(folder) {
            const at = picked.indexOf(folder)
            if (editId.length > 0) {
                picked = [folder]
            } else if (at >= 0) {
                picked = picked.filter(f => f !== folder)
            } else {
                picked = picked.concat([folder])
            }
        }

        Column {
            width: parent.width
            spacing: 12
            Txt {
                width: parent.width
                text: folderSyncSheet.editId.length > 0 ? qsTr("Edit synced folder") : qsTr("Sync folders")
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("The phone asks once to let this PC in. NectarLink there also needs All files access, or this folder under Selected folders only.")
            }

            Txt { text: qsTr("Folder on the phone"); role: "label" }
            Flow {
                width: parent.width
                spacing: 6
                Repeater {
                    model: folderSyncSheet.common
                    delegate: Chip {
                        required property string modelData
                        text: modelData
                        interactive: true
                        selected: folderSyncSheet.picked.indexOf(modelData) >= 0
                        onClicked: folderSyncSheet.togglePhoneFolder(modelData)
                    }
                }
            }
            Rectangle {
                width: parent.width
                height: 40
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: phoneFolderInput.activeFocus ? 2 : 1
                border.color: phoneFolderInput.activeFocus ? Theme.primary : Theme.outlineVariant
                TextInput {
                    id: phoneFolderInput
                    anchors.fill: parent
                    anchors.margins: 10
                    color: Theme.surfaceContent
                    font.pixelSize: 14
                    selectByMouse: true
                    clip: true
                    Accessible.role: Accessible.EditableText
                    Accessible.name: qsTr("Another folder on the phone")
                    onTextEdited: {
                        folderSyncSheet.typed = text
                        // Editing has one folder: what's typed replaces the chip.
                        if (folderSyncSheet.editId.length > 0 && text.trim().length > 0)
                            folderSyncSheet.picked = []
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: Theme.hintShown(phoneFolderInput)
                        role: "body"
                        muted: true
                        text: qsTr("Another folder, like WhatsApp/Media")
                    }
                }
            }

            Txt { text: qsTr("Folder on this PC"); role: "label" }
            Row {
                width: parent.width
                spacing: 8
                Txt {
                    width: parent.width - choosePcFolder.width - 8
                    anchors.verticalCenter: parent.verticalCenter
                    text: folderSyncSheet.pcBase.length > 0 ? folderSyncSheet.pcBase : qsTr("A folder of its own for each, in Pictures, Music, Videos or Documents")
                    elide: Text.ElideMiddle
                    wrapMode: folderSyncSheet.pcBase.length > 0 ? Text.NoWrap : Text.WordWrap
                    role: "body"
                    muted: folderSyncSheet.pcBase.length === 0
                }
                Button {
                    id: choosePcFolder
                    variant: "text"
                    size: "sm"
                    text: qsTr("Choose…")
                    onClicked: folderSyncPcPicker.open()
                }
            }
            ListRow {
                width: parent.width
                visible: folderSyncSheet.pcBase.length > 0
                title: qsTr("Keep each folder's name")
                description: qsTr("Each phone folder goes into a folder of its own name in the one you chose, instead of straight into it.")
                Toggle {
                    label: qsTr("Keep each folder's name")
                    checked: folderSyncSheet.keepNames
                    onToggled: (on) => folderSyncSheet.keepNames = on
                }
            }
            // Where each goes, when there's more than one or a name is added.
            Column {
                width: parent.width
                spacing: 2
                visible: folderSyncSheet.phoneFolders.length > 1
                    || (folderSyncSheet.pcBase.length > 0 && folderSyncSheet.keepNames)
                Repeater {
                    model: folderSyncSheet.phoneFolders
                    delegate: Txt {
                        required property string modelData
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideMiddle
                        text: modelData + "  →  " + folderSyncSheet.pcFolderFor(modelData)
                    }
                }
            }

            Segmented {
                options: [
                    { value: "one_way_phone_to_pc", label: qsTr("Phone to PC") },
                    { value: "one_way_pc_to_phone", label: qsTr("PC to phone") },
                    { value: "two_way", label: qsTr("Both ways") }
                ]
                value: folderSyncSheet.mode
                onPicked: (v) => folderSyncSheet.mode = v
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: folderSyncSheet.mode === "one_way_pc_to_phone"
                    ? qsTr("New and changed files on the PC are copied to the phone. Nothing on the phone comes to the PC, and nothing is deleted.")
                    : folderSyncSheet.mode === "two_way"
                    ? qsTr("Changes on either side are copied to the other. When a file changed on both, both versions are kept.")
                    : qsTr("New and changed files on the phone are copied to the PC. Nothing on the PC goes to the phone.")
            }

            ListRow {
                width: parent.width
                visible: folderSyncSheet.mode !== "one_way_pc_to_phone"
                title: folderSyncSheet.mode === "two_way" ? qsTr("Also remove deleted files") : qsTr("Also remove from the PC")
                description: folderSyncSheet.mode === "two_way"
                    ? qsTr("A synced file you delete on one side leaves the other. On the PC it goes to the Recycle Bin. On the phone, photos and videos go to its trash where Android has one, and other files are gone for good.")
                    : qsTr("A synced file you delete on the phone goes to the PC's Recycle Bin.")
                Toggle {
                    label: folderSyncSheet.mode === "two_way" ? qsTr("Also remove deleted files") : qsTr("Also remove from the PC")
                    checked: folderSyncSheet.removeDeleted
                    onToggled: (on) => folderSyncSheet.removeDeleted = on
                }
            }

            Row {
                anchors.right: parent.right
                spacing: 10
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: folderSyncSheet.close() }
                Button {
                    text: folderSyncSheet.editId.length > 0 ? qsTr("Save")
                        : folderSyncSheet.phoneFolders.length > 1 ? qsTr("Add %1 folders").arg(folderSyncSheet.phoneFolders.length)
                        : qsTr("Add")
                    enabled: folderSyncSheet.ready
                    onClicked: {
                        const sheet = folderSyncSheet
                        if (sheet.editId.length > 0) {
                            const folder = sheet.phoneFolders[0]
                            Preferences.updateFolderSyncRule(sheet.editId, folder, sheet.pcFolderFor(folder),
                                                             sheet.mode, sheet.removeDeleted)
                        } else {
                            for (const folder of sheet.phoneFolders)
                                Preferences.addFolderSyncRule(sheet.phoneId, folder, sheet.pcFolderFor(folder),
                                                              sheet.mode, sheet.removeDeleted)
                        }
                        sheet.close()
                    }
                }
            }
        }
    }

    Sheet {
        id: networkInterfaceSheet
        property var options: []
        property bool failed: false
        cardWidth: 420

        Column {
            width: parent.width
            spacing: 10
            Txt { role: "headline"; text: qsTr("Network interface") }
            Repeater {
                model: [{ name: "", direct: false }].concat(networkInterfaceSheet.options)
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    text: modelData.direct ? qsTr("%1 · Direct (without a VPN)").arg(modelData.name)
                                           : (modelData.name || qsTr("System default"))
                    variant: modelData.name === Preferences.networkInterface ? "tonal" : "text"
                    onClicked: {
                        if (modelData.name === Preferences.networkInterface) {
                            networkInterfaceSheet.close()
                            return
                        }
                        const result = AppController.selectRelayInterface(modelData.name)
                        if (result === "failed") {
                            networkInterfaceSheet.failed = true
                            return
                        }
                        Preferences.networkInterface = modelData.name
                        networkInterfaceSheet.close()
                        if (result === "applied")
                            relaySheet.open()
                    }
                }
            }
            Txt {
                width: parent.width
                wrapMode: Text.Wrap
                visible: networkInterfaceSheet.failed
                text: qsTr("Could not use this network interface.")
            }
            Button { variant: "text"; text: qsTr("Close"); onClicked: networkInterfaceSheet.close() }
        }
    }

    RelaySheet { id: relaySheet }

    Sheet {
        id: hotspotSheet
        property string deviceId
        property var row: null
        property var networks: []
        cardWidth: 420
        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Phone's hotspot network"); role: "headline"; wrapMode: Text.WordWrap }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: Qt.platform.os === "linux"
                    ? (hotspotSheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Your system keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from your system Wi-Fi list first."))
                    : (hotspotSheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Windows keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from Windows' Wi-Fi list first."))
            }
            // A PC can have saved dozens of networks: the list scrolls.
            ListView {
                width: parent.width
                height: Math.min(contentHeight, 320)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                spacing: 4
                model: hotspotSheet.networks
                delegate: Button {
                    required property var modelData
                    width: ListView.view.width
                    readonly property bool chosen: hotspotSheet.row !== null && hotspotSheet.row.network === modelData
                    variant: chosen ? "tonal" : "text"
                    iconPath: chosen ? Icons.check : Icons.wifi
                    text: modelData
                    onClicked: {
                        AppController.setHotspotNetwork(hotspotSheet.deviceId, modelData)
                        if (hotspotSheet.row !== null)
                            hotspotSheet.row.network = modelData
                        hotspotSheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Don't join")
                    visible: hotspotSheet.row !== null && hotspotSheet.row.network.length > 0
                    onClicked: {
                        AppController.setHotspotNetwork(hotspotSheet.deviceId, "")
                        if (hotspotSheet.row !== null)
                            hotspotSheet.row.network = ""
                        hotspotSheet.close()
                    }
                }
                Button { variant: "text"; text: qsTr("Close"); onClicked: hotspotSheet.close() }
            }
        }
    }

    Sheet {
        id: languageSheet
        cardWidth: 400
        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Language"); role: "headline"; wrapMode: Text.WordWrap }
            Repeater {
                model: page.languages
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    variant: modelData.code === Preferences.language ? "tonal" : "text"
                    iconPath: modelData.code === Preferences.language ? Icons.check : Icons.globe
                    text: modelData.name
                    onClicked: {
                        Preferences.language = modelData.code
                        languageSheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                Button { variant: "text"; text: qsTr("Close"); onClicked: languageSheet.close() }
            }
        }
    }

    Sheet {
        id: logSheet
        cardWidth: 820

        property string text: ""
        property bool live: true
        function show() {
            refresh()
            open()
        }
        function refresh() { text = AppController.readLog(logFilter.text) }

        // New lines come in while it's open.
        Timer {
            interval: 2000
            repeat: true
            running: logSheet.opened && logSheet.live
            onTriggered: logSheet.refresh()
        }

        Column {
            width: parent.width
            spacing: 10
            Txt { width: parent.width; text: qsTr("Log"); role: "headline" }
            Row {
                width: parent.width
                spacing: 10
                Rectangle {
                    width: parent.width - liveLog.width - parent.spacing
                    height: 36
                    radius: Theme.graphite ? Theme.radiusSm : height / 2
                    color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                    border.width: logFilter.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
                    border.color: logFilter.activeFocus ? Theme.primary : Theme.outlineVariant
                    TextInput {
                        id: logFilter
                        anchors.fill: parent
                        anchors.leftMargin: 14
                        anchors.rightMargin: 14
                        verticalAlignment: TextInput.AlignVCenter
                        font.family: Theme.fontUi
                        font.pixelSize: 14
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        clip: true
                        Accessible.name: qsTr("Show only lines with")
                        onTextChanged: logSheet.refresh()
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Theme.hintShown(logFilter)
                            role: "body"
                            muted: true
                            text: qsTr("Only lines with…")
                        }
                    }
                }
                Toggle {
                    id: liveLog
                    anchors.verticalCenter: parent.verticalCenter
                    label: qsTr("Live")
                    checked: logSheet.live
                    onToggled: (on) => logSheet.live = on
                }
            }
            Flickable {
                id: logFlick
                width: parent.width
                height: 380
                clip: true
                contentWidth: logText.width
                contentHeight: logText.height
                boundsBehavior: Flickable.StopAtBounds
                // Stays at the end while new lines come in, unless scrolled up.
                property bool atEnd: true
                onMovementEnded: atEnd = contentY + height >= contentHeight - 8
                onContentHeightChanged: if (atEnd) contentY = Math.max(0, contentHeight - height)
                TextEdit {
                    id: logText
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.NoWrap
                    text: logSheet.text.length > 0 ? logSheet.text : qsTr("Nothing logged that matches.")
                    font.family: Theme.fontMono
                    font.pixelSize: 12
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                }
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    variant: "text"
                    iconPath: Icons.folder
                    text: qsTr("Open folder")
                    onClicked: Qt.openUrlExternally(AppController.logsUrl())
                }
                Button {
                    variant: "tonal"
                    iconPath: Icons.copy
                    text: qsTr("Copy")
                    onClicked: AppController.copyText(logSheet.text)
                }
                Button { variant: "text"; text: qsTr("Close"); onClicked: logSheet.close() }
            }
        }
    }

    Sheet {
        id: callMicSheet
        cardWidth: 440
        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Talk on calls through"); role: "headline"; wrapMode: Text.WordWrap }
            Repeater {
                model: callMicRow.mics
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    variant: modelData.id === PhoneCall.callMic ? "tonal" : "text"
                    iconPath: modelData.id === PhoneCall.callMic ? Icons.check : Icons.mic
                    text: modelData.name
                    onClicked: {
                        PhoneCall.chooseCallMic(modelData.id)
                        callMicSheet.close()
                    }
                }
            }
            Txt {
                visible: callMicRow.mics.length === 0
                width: parent.width
                muted: true
                text: qsTr("No microphone found on this PC.")
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                Button { variant: "text"; text: qsTr("Close"); onClicked: callMicSheet.close() }
            }
        }
    }

    Sheet {
        id: callAudioTestSheet
        cardWidth: 520
        Column {
            width: parent.width
            spacing: 12
            CallAudioTestCard { width: parent.width }
            Row {
                anchors.right: parent.right
                Button { variant: "text"; text: qsTr("Close"); onClicked: callAudioTestSheet.close() }
            }
        }
    }

    Sheet {
        id: micOutputSheet
        cardWidth: 440
        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Play the phone's microphone into"); role: "headline"; wrapMode: Text.WordWrap }
            Repeater {
                model: { try { return JSON.parse(PhoneMic.outputs) } catch (e) { return [] } }
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    variant: modelData.id === PhoneMic.output ? "tonal" : "text"
                    iconPath: modelData.id === PhoneMic.output ? Icons.check : Icons.speaker
                    text: modelData.name
                    onClicked: {
                        PhoneMic.chooseOutput(modelData.id)
                        micOutputSheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                Button { variant: "text"; text: qsTr("Close"); onClicked: micOutputSheet.close() }
            }
        }
    }

    Sheet {
        id: unpairSheet
        property string deviceId
        property string deviceName
        cardWidth: 400
        Column {
            width: parent.width
            spacing: 16
            Txt { width: parent.width; text: qsTr("Unpair %1?").arg(unpairSheet.deviceName); role: "headline"; wrapMode: Text.WordWrap }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Both devices forget each other. You can pair them again any time.")
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: unpairSheet.close() }
                Button {
                    text: qsTr("Unpair")
                    onClicked: {
                        AppController.unpair(unpairSheet.deviceId)
                        unpairSheet.close()
                    }
                }
            }
        }
    }

    // Asks before clearing one kind of history: it can't be brought back.
    Sheet {
        id: clearOneSheet
        cardWidth: 420
        property string title: ""
        property string detail: ""
        property var action: null
        function ask(title, detail, action) {
            clearOneSheet.title = title
            clearOneSheet.detail = detail
            clearOneSheet.action = action
            open()
        }
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                text: clearOneSheet.title
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: clearOneSheet.detail
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: clearOneSheet.close() }
                Button {
                    iconPath: Icons.trash
                    text: qsTr("Clear")
                    onClicked: {
                        if (clearOneSheet.action)
                            clearOneSheet.action()
                        clearOneSheet.close()
                    }
                }
            }
        }
    }

    Sheet {
        id: clearEverythingSheet
        cardWidth: 420
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                text: qsTr("Clear all local history & caches?")
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Deletes clipboard history, Timeline, notification history, cached messages, photo thumbnails and transfer history on this PC. Paired devices, settings and downloaded files are kept.")
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button { variant: "text"; text: qsTr("Cancel"); onClicked: clearEverythingSheet.close() }
                Button {
                    iconPath: Icons.trash
                    text: qsTr("Clear everything")
                    onClicked: {
                        AppController.clearEverything()
                        clearEverythingSheet.close()
                    }
                }
            }
        }
    }
}
