// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Settings (#813, #293): 22 sections in three groups, your devices, the
// features and the app. Sidebar shows one section at a time; One page (an
// option in Appearance, and every narrow window) lists them all, each
// folding open where it is. A feature's section has a card for each paired
// device with its switches, greyed with the reason when that device hasn't
// allowed something yet, all read from the capability matrix. Opening it
// builds only what's on screen: the other sections build in the background
// after the first frame (SettingsSection), and each sheet the first time it
// opens (OnDemand).
Item {
    id: page
    property bool active: false
    // "Reset Home on all devices" ran, and its Undo is still offered (#476).
    property bool homeResetUndo: false
    // The section the sidebar shows, and the one a link or search opened last.
    property string currentSection: "devices"
    signal pairRequested

    readonly property bool wideLayout: page.width >= 680
    // Below 680 px both layouts fold (#813).
    readonly property bool onePage: Preferences.settingsLayout === "one_page" || !wideLayout
    // A right-to-left language: the sidebar on the right.
    readonly property bool rtl: LayoutMirroring.enabled

    SettingsLogic { id: settingsLogic }
    SettingsFolds {
        id: folds
        onFolded: (ids) => ids.forEach((id) => page.markSeen(id))
        onOpenChanged: page.syncSectionSideEffects()
    }

    function sectionShown(id) {
        return onePage ? folds.isOpen(id) : currentSection === id
    }

    // Nectar Island: the floating pill, or on a Mac the Island in the menu
    // bar, which is on unless the pill is chosen or the Island is turned off.
    readonly property bool onMac: Qt.platform.os === "osx"
    readonly property bool islandOn: Preferences.nectarIsland || (onMac && Preferences.menuBarStatus)
    readonly property bool islandInMenuBar: onMac && !Preferences.nectarIsland && Preferences.menuBarStatus
    function setIslandOn(on) {
        if (!onMac) {
            Preferences.nectarIsland = on
            return
        }
        // Turned on, a Mac's Island goes to the menu bar.
        Preferences.menuBarStatus = on
        if (!on)
            Preferences.nectarIsland = false
    }
    // A Mac's style: "menubar", or "floating" for the pill.
    function setIslandStyle(style) {
        Preferences.menuBarStatus = true
        Preferences.nectarIsland = style === "floating"
    }

    readonly property var groups: [
        { id: "devices", title: qsTr("Your devices") },
        { id: "features", title: qsTr("Features") },
        { id: "app", title: qsTr("App") }
    ]

    readonly property var categories: [
        { id: "devices", group: "devices", title: qsTr("Devices"), icon: StrokeIcons.settingsPhone, subtitle: qsTr("Paired devices, this PC's name and hotspots") },
        { id: "permissions", group: "devices", title: qsTr("Permissions"), icon: StrokeIcons.settingsShield, subtitle: qsTr("What your devices and this PC allow") },
        { id: "install_phone", group: "devices", title: qsTr("Install on a phone"), icon: StrokeIcons.settingsUsb, subtitle: qsTr("The phone app, over a USB cable") },
        { id: "calls", group: "features", title: qsTr("Calls"), icon: StrokeIcons.settingsCall, subtitle: qsTr("Answer and place calls on this PC") },
        { id: "messages", group: "features", title: qsTr("Messages"), icon: StrokeIcons.settingsMessage, subtitle: qsTr("Texts and chats, read and reply") },
        { id: "notifications", group: "features", title: qsTr("Notifications"), icon: StrokeIcons.settingsBell, subtitle: qsTr("Both ways, quiet times and battery alerts") },
        { id: "photos", group: "features", title: qsTr("Photos"), icon: Icons.photo, subtitle: qsTr("Recent photos and backup") },
        { id: "files", group: "features", title: qsTr("Files"), icon: StrokeIcons.settingsFolder, subtitle: qsTr("Both ways, folder sync and sending") },
        { id: "clipboard", group: "features", title: qsTr("Clipboard"), icon: StrokeIcons.clipboard, subtitle: qsTr("Copy on one device, paste on another") },
        { id: "screen", group: "features", title: qsTr("Screen"), icon: StrokeIcons.settingsScreen, subtitle: page.onMac ? qsTr("Share PC screen to phone") + ": " + qsTr("Not on macOS yet.") : qsTr("Mirroring, app windows and sharing this PC") },
        { id: "camera", group: "features", title: qsTr("Camera"), icon: StrokeIcons.settingsCamera, subtitle: qsTr("Webcam, photos and scans") },
        { id: "sound", group: "features", title: qsTr("Sound and media"), icon: StrokeIcons.settingsSound, subtitle: qsTr("Media controls, phone sound and the microphone") },
        { id: "control", group: "features", title: qsTr("Control"), icon: StrokeIcons.settingsPointer, subtitle: page.onMac ? qsTr("Mouse, keyboard and phone controls") : qsTr("Both ways: mouse, keyboard and Deck") },
        { id: "lock_wake", group: "features", title: qsTr("Lock, unlock and wake"), icon: StrokeIcons.settingsLock, subtitle: qsTr("From your phone, with your fingerprint") },
        { id: "appearance", group: "app", title: qsTr("Appearance"), icon: Icons.palette, light: true, subtitle: qsTr("Theme, mode, size and layout") },
        { id: "general", group: "app", title: qsTr("General"), icon: StrokeIcons.settingsLaptop, subtitle: qsTr("Language, startup, tray and Nectar Island") },
        { id: "shortcuts", group: "app", title: qsTr("Shortcuts and rules"), icon: Icons.bolt, subtitle: qsTr("Hotkeys and automations") },
        { id: "agents", group: "app", title: qsTr("AI agents"), icon: StrokeIcons.settingsTerminal, subtitle: qsTr("Assistants that use your devices") },
        { id: "storage", group: "app", title: qsTr("Storage and privacy"), icon: StrokeIcons.settingsList, subtitle: qsTr("History, caches and what leaves this PC") },
        { id: "connection", group: "app", title: qsTr("Connection"), icon: StrokeIcons.settingsWifi, subtitle: qsTr("Doctor, network, API and logs") },
        { id: "updates", group: "app", title: qsTr("Updates"), icon: StrokeIcons.settingsDownload, subtitle: qsTr("Checks, channel and what's new") },
        { id: "help", group: "app", title: qsTr("Help and about"), icon: StrokeIcons.settingsHelp, subtitle: qsTr("Report a problem, guides and community") }
    ]

    function category(id) {
        for (let i = 0; i < categories.length; i++)
            if (categories[i].id === id) return categories[i]
        return null
    }
    function sectionTitle(id) {
        const c = category(id)
        return c ? c.title : ""
    }
    function groupTitle(id) {
        for (let i = 0; i < groups.length; i++)
            if (groups[i].id === id) return groups[i].title
        return ""
    }
    // The group label goes above a group's first section.
    function groupLabelFor(id) {
        for (let i = 0; i < categories.length; i++) {
            if (categories[i].id !== id) continue
            return i === 0 || categories[i - 1].group !== categories[i].group ? groupTitle(categories[i].group) : ""
        }
        return ""
    }

    // ---- Each feature's switches for each device (#293) ----
    readonly property string storageTitle: Qt.platform.os === "windows" ? qsTr("Show the phone in File Explorer")
        : Qt.platform.os === "osx" ? qsTr("Show the phone in Finder") : qsTr("Show the phone in the file manager")
    readonly property var featureRows: ({
        calls: [
            { toggle: "calls", feature: "calls.alerts", icon: StrokeIcons.settingsCall, kinds: ["phone", "tablet"],
              title: qsTr("Calls"), description: qsTr("Ring here and answer from this PC.") },
            { toggle: "call_audio", feature: "calls.audio", icon: StrokeIcons.desktop, kinds: ["phone", "tablet"],
              title: qsTr("Talk through this PC"), description: qsTr("Move a call's sound to this PC: its speakers and microphone.") },
            { toggle: "contacts", feature: "contacts.read", icon: StrokeIcons.person, kinds: ["phone", "tablet"],
              title: qsTr("Contacts"), description: qsTr("Names and photos for calls and messages.") }
        ],
        messages: [
            { toggle: "messages", feature: "messages.sms", icon: StrokeIcons.settingsMessage, kinds: ["phone", "tablet"],
              title: qsTr("Messages"), description: qsTr("Your texts on this PC, with replies.") },
            // #755: read-only, off by default, and the phone allows it too.
            { toggle: "backup", feature: "messages.backup", icon: StrokeIcons.history, kinds: ["phone", "tablet"],
              title: qsTr("Back up texts and calls"),
              // Linux has no key store for its key yet: only file permissions protect it there.
              description: Qt.platform.os === "linux"
                  ? qsTr("Keep a copy of its texts, picture messages and call history on this PC, protected by your account's file permissions. Nothing on the phone changes.")
                  : qsTr("Keep an encrypted copy of its texts, picture messages and call history on this PC. Nothing on the phone changes.") }
        ],
        notifications: [
            { toggle: "notifications", feature: "notifications.mirror", icon: StrokeIcons.settingsBell, kinds: ["phone", "tablet"],
              title: qsTr("Notifications"), description: qsTr("Its notifications on this PC, with replies and actions.") }
        ],
        photos: [
            { toggle: "photos", feature: "files.recent_photos", icon: Icons.photo, kinds: ["phone", "tablet"],
              title: qsTr("Photos"), description: qsTr("Recent photos on this PC.") }
        ],
        files: [
            { toggle: "files", feature: "files.send", pcFeature: "pc.files", icon: StrokeIcons.send, kinds: ["phone", "tablet", "pc"],
              title: qsTr("Files"), description: qsTr("Send files both ways and browse its shared files.") },
            { toggle: "storage", feature: ["files.storage", "files.browse_phone"], icon: StrokeIcons.settingsFolder, kinds: ["phone", "tablet"],
              title: page.storageTitle, description: qsTr("Its storage as a drive on this PC.") },
            { toggle: "recordings", feature: "files.recordings", icon: StrokeIcons.mic, kinds: ["phone", "tablet"],
              title: qsTr("Voice recordings"), description: qsTr("Recordings from the phone land in a folder here.") },
            { toggle: "links", feature: "device.links_to_pc", icon: StrokeIcons.openExternal, kinds: ["phone", "tablet"],
              title: qsTr("Open links from this phone"), description: qsTr("Links sent from this phone open in your browser.") },
            // The same switch for another PC (#731); this PC's own Open a link is on that PC's page.
            { toggle: "links", icon: StrokeIcons.openExternal, kinds: ["pc"],
              title: qsTr("Open links from this PC"), description: qsTr("Links sent from this PC open in your browser.") },
            { toggle: "remote_files", feature: "remote.pc_files", icon: StrokeIcons.globe, kinds: ["phone", "tablet"],
              title: qsTr("Remote PC file access"), description: qsTr("Allow this phone to browse and download shared PC files over mobile data.") }
        ],
        clipboard: [
            { toggle: "clipboard", feature: ["clipboard.pc_to_phone", "clipboard.auto_phone_to_pc"], pcFeature: "pc.clipboard",
              icon: StrokeIcons.clipboard, kinds: ["phone", "tablet", "pc"],
              title: qsTr("Clipboard"), description: qsTr("Copied text and images, both ways.") }
        ],
        screen: [
            { toggle: "mirroring", feature: "mirroring.view", icon: StrokeIcons.mirror, kinds: ["phone", "tablet"],
              title: qsTr("Screen mirroring"), description: qsTr("Its screen and apps in windows on this PC.") },
            { toggle: "pc_mirror", platforms: ["windows", "linux"], icon: StrokeIcons.laptop, kinds: ["phone", "tablet"],
              title: qsTr("Share PC screen to phone"), description: qsTr("Allow this phone to view this PC's screen.") }
        ],
        camera: [
            { toggle: "webcam", feature: "camera.webcam", icon: StrokeIcons.video, kinds: ["phone", "tablet"],
              title: qsTr("Webcam"), description: qsTr("Use it as this PC's camera, as NectarLink Webcam.") },
            { toggle: "pc_camera", platforms: ["linux"], icon: StrokeIcons.video, kinds: ["phone", "tablet"],
              title: qsTr("Share PC webcam to phone"), description: qsTr("Allow this phone to view this PC's webcam.") }
        ],
        sound: [
            { toggle: "media", feature: "media.phone_control", icon: StrokeIcons.music, kinds: ["phone", "tablet"],
              title: qsTr("Media controls"), description: qsTr("Play, pause and skip what's playing.") },
            { toggle: "mic", feature: "media.phone_mic", icon: StrokeIcons.mic, kinds: ["phone", "tablet"],
              title: qsTr("Phone as microphone"), description: qsTr("Use the phone's microphone on this PC.") }
        ],
        control: [
            { toggle: "remote_input", icon: page.onMac ? StrokeIcons.settingsPointer : Icons.deck, kinds: ["phone", "tablet", "pc"],
              title: page.onMac ? qsTr("Remote mouse and keyboard") : qsTr("Remote mouse, keyboard & Deck"),
              description: qsTr("Use this device to control this PC.") },
            { toggle: "commands", platforms: ["windows", "linux"], feature: "input.deck", icon: StrokeIcons.terminal, kinds: ["phone", "tablet"],
              title: qsTr("Run Deck shell commands"), description: qsTr("Only enable for a phone you trust.") },
            { toggle: "toggles", icon: StrokeIcons.settingsPhone, kinds: ["phone", "tablet"],
              title: qsTr("Phone controls"), description: qsTr("Wi-Fi, Do not disturb, torch and volume from Home.") }
        ],
        lock_wake: [
            { toggle: "pc_actions", feature: "device.pc_actions", icon: StrokeIcons.power, kinds: ["phone", "tablet"],
              title: qsTr("Lock, sleep & wake PC"), description: qsTr("From the phone or its quick settings.") },
            // Checked here for the header; its row is lockExtra's, with its setup.
            { toggle: "unlock", feature: "device.unlock", kinds: [] }
        ]
    })

    // Every section's rows as the chips read them, for the Rust side.
    readonly property string chipRows: {
        const out = {}
        for (const id in featureRows) {
            // The unlock row is checked on phones, where it lives in lockExtra.
            const rows = featureRows[id].map((r) => r.toggle === "unlock" ? Object.assign({}, r, { kinds: ["phone"] }) : r)
            out[id] = settingsLogic.chipRows(rows)
        }
        return JSON.stringify(out)
    }
    // The problem chip on each header: something switched on that can't
    // work on some device yet, or works with a limit (#293).
    readonly property var statuses: {
        const out = settingsLogic.sectionStatuses(page.chipRows)
        const n = settingsLogic.missingPermissions()
        out.permissions = n > 0
            ? { kind: "need", text: n === 1 ? qsTr("1 to allow") : qsTr("%1 to allow").arg(n) }
            : { kind: "", text: "" }
        return out
    }
    function statusOf(id) {
        return statuses[id] || ({ kind: "", text: "" })
    }

    // ---- Search (#522): every row's title and description, in every section, folded or not ----
    property string searchQuery: ""
    property var searchResults: []
    onSearchQueryChanged: searchResults = findSettings(searchQuery)

    // Rows are anything with a title and a description (ListRow, SwitchBar...).
    function collectRows(item, section, into) {
        // A folded section is invisible too, so only skip platform exclusions.
        if (!item || item.platformExcluded === true) return
        if (typeof item.title === "string" && typeof item.description === "string" && item.title.length > 0)
            into.push({ section: section, title: item.title, description: item.description, item: item,
                        keywords: typeof item.searchKeywords === "string" ? item.searchKeywords : "" })
        const kids = item.children
        for (let i = 0; i < kids.length; i++)
            collectRows(kids[i], section, into)
    }

    function sectionItem(id) {
        const kids = column.children
        for (let i = 0; i < kids.length; i++)
            if (kids[i].settingsSection === id) return kids[i]
        return null
    }

    // Opening Settings builds only the section on screen; the others build
    // in the background once it has drawn (SettingsSection.prefetch).
    property bool buildRest: false
    Connections {
        target: page.Window.window
        enabled: !page.buildRest
        function onFrameSwapped() { page.buildRest = true }
    }
    // A window that never draws (hidden) still gets there.
    Timer {
        running: !page.buildRest
        interval: 500
        onTriggered: page.buildRest = true
    }

    // Search and links read the rows themselves: a section not built yet is
    // built now, and one building in the background finishes now.
    function loadSection(id) {
        const section = sectionItem(id)
        if (section)
            section.load()
        return section
    }
    function loadAllSections() {
        const kids = column.children
        for (let i = 0; i < kids.length; i++)
            if (typeof kids[i].settingsSection === "string" && kids[i].settingsSection.length > 0)
                kids[i].load()
    }

    // An item by its object name, anywhere under `item`.
    function findNamed(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children
        for (let i = 0; i < kids.length; i++) {
            const hit = findNamed(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    // Quit NectarLink, at the foot of General.
    function quitRow() {
        return findNamed(loadSection("general"), "quitFooter")
    }

    function findSettings(query) {
        const words = query.toLowerCase().split(/\s+/).filter(w => w.length > 0)
        if (words.length === 0) return []
        loadAllSections()
        const rows = []
        const kids = column.children
        for (let i = 0; i < kids.length; i++) {
            const section = kids[i].settingsSection
            if (typeof section === "string" && section.length > 0)
                collectRows(kids[i], section, rows)
        }
        // Sections by name too, so "camera" finds Camera.
        for (let i = 0; i < categories.length; i++)
            rows.push({ section: categories[i].id, title: categories[i].title, description: categories[i].subtitle, item: null })
        // Quit NectarLink, at the foot of General.
        rows.push({ section: "general", title: qsTr("Quit NectarLink"),
                    description: qsTr("Stop running on this PC until you open it again"), item: quitRow(),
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

    // Opens a result's section (without folding others), scrolls to its row and flashes it.
    function openResult(result) {
        searchQuery = ""
        searchInput.text = ""
        showSection(result.section, result.item)
    }

    // Opens a section, and scrolls to `row` (an item in it) or else its header.
    function showSection(id, row) {
        if (!category(id)) return
        if (onePage)
            folds.ensureOpen(id)
        currentSection = id
        const section = sectionItem(id)
        pendingRow = row || (onePage && section ? section.header : null)
        if (pendingRow)
            scrollToRow.restart()
    }

    // A link: "settings:<section>[:<row>]". Sections and rows from before
    // #813 open where those settings live now.
    function openTarget(target) {
        const parts = String(target || "").split(":")
        if (parts[0] !== "settings" || parts.length < 2) return
        // settings:quit points at Quit NectarLink, not at a section.
        if (parts[1] === "quit") {
            Qt.callLater(page.focusQuit)
            return
        }
        const to = settingsLogic.resolveTarget(parts[1], parts.slice(2).join(":"))
        showSection(to.section, to.row.length > 0 ? findRow(to.section, to.row) : null)
    }

    // A row in a section by its New key, object name, or (for rows links
    // name) its title.
    function findRow(section, key) {
        const titles = {
            island: qsTr("Nectar Island"), speaker: qsTr("Stream PC audio to phone"),
            webcam: qsTr("Virtual camera add-on"), folder_sync: qsTr("Synced folders"),
            recordings: qsTr("Voice recordings"), wol: qsTr("Wake from your phone"),
            report: qsTr("Report a problem"), palette: qsTr("Command palette"), shelf: qsTr("File shelf"),
            passwords: qsTr("Sync copied passwords"), battery: qsTr("Battery alerts"),
            "photo-backup": qsTr("Photo backup"), calls: qsTr("Microphone for calls"),
            "sync-clipboard": qsTr("Sync clipboard")
        }
        const rows = []
        collectRows(loadSection(section), section, rows)
        const hit = rows.find((r) => r.item.newKey === key || r.item.objectName === key || r.title === titles[key])
        return hit ? hit.item : null
    }

    property var pendingRow: null
    Timer {
        id: scrollToRow
        // After a section's own scroll-to-top and fade-in, or its unfolding.
        interval: 180
        onTriggered: {
            const row = page.pendingRow
            page.pendingRow = null
            if (!row || !row.visible) return
            page.scrollToFound(row)
            if (row.objectName === "quitFooter") {
                row.flash()
                return
            }
            page.flashRow = row
            page.placeFlash()
            rowFlashAnim.restart()
        }
    }

    // The row the flash is on. A section built in the background can still
    // be settling when the flash starts (rows above growing as their controls
    // arrive), so the flash follows its row each frame until it fades, and
    // the view keeps the row in place until it's scrolled by hand. Placed
    // once, it sat a row too high (Nightly 5).
    property Item flashRow: null
    property real flashScrollY: -1

    function scrollToFound(row) {
        const pos = row.mapToItem(column, 0, 0)
        const max = Math.max(0, contentFlickable.contentHeight - contentFlickable.height)
        contentFlickable.contentY = Math.max(0, Math.min(max, pos.y + column.y - 24))
        flashScrollY = contentFlickable.contentY
    }

    function placeFlash() {
        const row = flashRow
        if (!row || !row.visible) {
            flashRow = null
            rowFlashAnim.stop()
            rowFlash.opacity = 0
            return
        }
        if (!contentFlickable.moving && Math.abs(contentFlickable.contentY - flashScrollY) < 0.5)
            scrollToFound(row)
        const pos = row.mapToItem(rowFlash.parent, 0, 0)
        rowFlash.x = pos.x - 6
        rowFlash.y = pos.y - 4
        rowFlash.width = row.width + 12
        rowFlash.height = row.height + 8
    }

    // Folding a section whose header is above the view snaps back to it (#813).
    function toggleSection(id) {
        if (folds.isOpen(id)) {
            const section = sectionItem(id)
            folds.fold(id)
            if (section) {
                const top = section.mapToItem(column, 0, 0).y + column.y
                if (top < contentFlickable.contentY)
                    contentFlickable.contentY = Math.max(0, top - 12)
            }
        } else {
            folds.ensureOpen(id)
            currentSection = id
        }
    }

    // The languages the app speaks besides the system's ({ code, name }).
    readonly property var languages: { try { return JSON.parse(Preferences.languages()) } catch (e) { return [] } }
    readonly property var activeCategoryObj: category(page.currentSection) || categories[0]

    // The Camera section's preview, once that section is built (it registers
    // itself: the section loads lazily, so its ids aren't visible from here).
    property Item webcamPreview: null

    function syncWebcamPreview() {
        Webcam.setPreviewVisible("settings", page.active && page.sectionShown("camera")
                                 && page.webcamPreview !== null && page.webcamPreview.inView
                                 && page.Window.window !== null && page.Window.window.visible
                                 && page.Window.window.visibility !== Window.Minimized)
    }

    function syncSectionSideEffects() {
        syncWebcamPreview()
        if (page.active && (page.sectionShown("storage") || page.sectionShown("appearance")))
            AppController.refreshDataRetention()
        // Synced folders on screen: folder sync looks at its chosen pace again.
        if (page.active && page.sectionShown("files"))
            Preferences.folderSyncShown()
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
        case "deck_tile": return qsTr("Run Deck tile")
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
        else
            keyName = page.punctuationKeyName(event.key)
        if (keyName.length === 0)
            return ""
        return mods.join("+") + "+" + keyName
    }

    // A punctuation key by what it types on a US keyboard without Shift, as
    // the PC's shortcut parser reads it (hotkey_keys.rs): Ctrl+` (#1281), and
    // Ctrl+Shift+` rather than Ctrl+Shift+~. "" for any other key.
    function punctuationKeyName(key) {
        switch (key) {
        case Qt.Key_QuoteLeft: case Qt.Key_AsciiTilde: return "`"
        case Qt.Key_Minus: case Qt.Key_Underscore: return "-"
        case Qt.Key_Equal: case Qt.Key_Plus: return "="
        case Qt.Key_BracketLeft: case Qt.Key_BraceLeft: return "["
        case Qt.Key_BracketRight: case Qt.Key_BraceRight: return "]"
        case Qt.Key_Backslash: case Qt.Key_Bar: return "\\"
        case Qt.Key_Semicolon: case Qt.Key_Colon: return ";"
        case Qt.Key_Apostrophe: case Qt.Key_QuoteDbl: return "'"
        case Qt.Key_Comma: case Qt.Key_Less: return ","
        case Qt.Key_Period: case Qt.Key_Greater: return "."
        case Qt.Key_Slash: case Qt.Key_Question: return "/"
        default: return ""
        }
    }

    // New settings (#656): the sections with some not looked at yet. A
    // section's lose their pill once the user moves on from it, or folds it.
    readonly property var newSections: {
        let list = []
        try { list = JSON.parse(Preferences.newSettings || "[]") } catch (e) {}
        return list.map((n) => n.section)
    }
    function markSeen(id) {
        if (id.length > 0 && page.newSections.indexOf(id) >= 0)
            Preferences.markNewSettingsSeen(id)
    }
    property string visitedSection: ""
    function leaveSection() {
        if (!page.onePage)
            markSeen(page.visitedSection)
        page.visitedSection = page.active && !page.onePage ? page.currentSection : ""
    }

    // Whether the desktop shows a tray icon: without one (stock GNOME),
    // closing the window can only quit (#814). Checked again on each visit.
    property bool trayAvailable: AppController.hasTray()

    onActiveChanged: {
        if (!active && onePage)
            folds.open.forEach((id) => markSeen(id))
        leaveSection()
        syncSectionSideEffects()
        if (active)
            trayAvailable = AppController.hasTray()
        if (active && Preferences.settingsLayoutOffer)
            offerDelay.restart()
    }
    onOnePageChanged: {
        leaveSection()
        syncSectionSideEffects()
    }
    onCurrentSectionChanged: {
        leaveSection()
        syncSectionSideEffects()
        if (onePage)
            return
        contentFlickable.contentY = 0
        if (!Theme.reduceMotion) {
            // The same values sectionAnim starts from, so nothing jumps.
            column.opacity = 0.45
            sectionTranslate.y = 5
            Qt.callLater(() => sectionAnim.restart())
        } else {
            column.opacity = 1.0
            sectionTranslate.y = 0
        }
    }
    Component.onCompleted: {
        if (active) {
            syncSectionSideEffects()
            if (Preferences.settingsLayoutOffer)
                offerDelay.restart()
        }
        page.visitedSection = active && !onePage ? currentSection : ""
    }
    Component.onDestruction: {
        Webcam.setPreviewVisible("settings", false)
        if (onePage)
            folds.open.forEach((id) => markSeen(id))
        leaveSection()
    }

    Connections {
        target: page.Window.window
        function onVisibilityChanged() { page.syncSectionSideEffects() }
    }

    readonly property var retentionSummary: {
        try {
            return JSON.parse(AppController.dataRetentionSummary || "{}")
        } catch (e) {
            return ({})
        }
    }

    // Chat notes kept `days` days (0: off). A shorter period deletes the
    // older notes at once, so it asks first, saying how many; Cancel keeps
    // the setting as it was. Nothing to delete: no question.
    function pickChatRetention(days) {
        const n = Number(days)
        if (n === Preferences.chatRetentionDays)
            return
        const doomed = n > 0 ? Preferences.chatNotesOlderThan(n) : 0
        const apply = () => {
            Preferences.chatRetentionDays = n
            AppController.refreshDataRetention()
        }
        if (doomed === 0) {
            apply()
            return
        }
        const title = doomed === 1 ? qsTr("Delete 1 chat note?")
            : doomed > 1 ? qsTr("Delete %1 chat notes?").arg(doomed)
            : qsTr("Delete older chat notes?")
        const detail = n === 1
            ? qsTr("Chat notes on this PC older than a day are deleted now. Files stay, and your other devices keep their copies.")
            : n === 7
            ? qsTr("Chat notes on this PC older than a week are deleted now. Files stay, and your other devices keep their copies.")
            : qsTr("Chat notes on this PC older than %1 days are deleted now. Files stay, and your other devices keep their copies.").arg(n)
        clearOneSheet.load().ask(title, detail, apply, qsTr("Delete"))
    }

    readonly property var clipboardPolicy: {
        try {
            return JSON.parse(AppController.clipboardHistoryPolicy || "{}")
        } catch (e) {
            return ({})
        }
    }

    // Clipboard history's count and age limits. A tighter one deletes saved
    // clips at once, so it asks first, saying how many; Cancel keeps the
    // limits as they were. Nothing to delete: no question.
    function pickClipboardLimits(items, seconds) {
        if (items === clipboardPolicy.items && seconds === clipboardPolicy.seconds)
            return
        const doomed = AppController.clipboardHistoryPolicyRemoves(items, seconds)
        const apply = () => {
            AppController.applyClipboardHistoryPolicy(Boolean(page.clipboardPolicy.incognito), items, seconds)
            AppController.refreshDataRetention()
        }
        if (doomed === 0) {
            apply()
            return
        }
        const title = doomed === 1 ? qsTr("Delete 1 clip?")
            : doomed > 1 ? qsTr("Delete %1 clips?").arg(doomed)
            : qsTr("Delete older clips?")
        clearOneSheet.load().ask(title,
            qsTr("Saved clips on this PC that the new limit leaves out are deleted now. Pinned clips stay."),
            apply, qsTr("Delete"))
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
    // Texts and calls backup (#755): the phones that allow it or have one on this PC.
    readonly property var textsBackupPhones: {
        try { return JSON.parse(TextsBackup.phones || "[]") } catch (e) { return [] }
    }
    readonly property string textsBackupPhoneIds: textsBackupPhones.filter((p) => p.allowed || p.exists).map((p) => p.id).join(",")
    // Folder sync and automation rules. Their rows are made from how many
    // there are, which changes only when a rule comes or goes, and read
    // their rule by position: turning one on or off doesn't make the rows
    // (and the switch in each) again.
    readonly property var folderSyncRules: {
        try { return JSON.parse(Preferences.folderSyncRulesJson || "[]") } catch (e) { return [] }
    }
    readonly property int folderSyncRuleCount: folderSyncRules.length
    readonly property var automationRules: {
        try { return JSON.parse(Preferences.automationRulesJson || "[]") } catch (e) { return [] }
    }
    readonly property int automationRuleCount: automationRules.length
    readonly property string unlockDescription: qsTr("Unlock the lock screen with your fingerprint on the phone. Off by default; asks for an administrator once.")

    OnDemand {
        id: textsBackupSaver
        FileDialog {
            property string deviceId
            title: qsTr("Save texts and calls as")
            fileMode: FileDialog.SaveFile
            nameFilters: [qsTr("JSON files (*.json)")]
            defaultSuffix: "json"
            onAccepted: TextsBackup.exportTo(deviceId, selectedFile.toString())
        }
    }

    OnDemand {
        id: photoBackupFolderPicker
        FolderDialog {
        property string deviceId
        title: qsTr("Back up photos to")
        onAccepted: PhotoBackup.chooseFolder(deviceId, selectedFolder.toString())
    }
    }

    OnDemand {
        id: folderSyncPcPicker
        FolderDialog {
        title: qsTr("Sync into")
            onAccepted: folderSyncSheet.load().pcBase = Preferences.localFolder(selectedFolder.toString())
        }
    }

    // Both open in the folder used now, a real folder on a drive, and pass
    // on where the picker ended up if it names no folder of its own (#1102).
    OnDemand {
        id: recordingsFolderPicker
        FolderDialog {
            id: picker
        title: qsTr("Save recordings in")
        currentFolder: Preferences.folderUrl(Preferences.recordingsFolder)
            onAccepted: Preferences.chooseRecordingsFolder(page.pickedFolder(picker))
        }
    }

    OnDemand {
        id: ringSoundPicker
        FileDialog {
        title: qsTr("Choose a ring sound")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Sounds (%1)").arg(Preferences.ringSoundPatterns())]
        onAccepted: {
            page.stopRingPreview()
            Preferences.chooseRingSound(selectedFile.toString())
        }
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

    OnDemand {
        id: receivedFolderPicker
        FolderDialog {
            id: picker
        title: qsTr("Save received files in")
        currentFolder: Preferences.folderUrl(Preferences.receivedFolder)
            onAccepted: Preferences.chooseReceivedFolder(page.pickedFolder(picker))
        }
    }

    OnDemand {
        id: webcamVideoPicker
        FileDialog {
            title: qsTr("Choose a video file")
            fileMode: FileDialog.OpenFile
            nameFilters: [
                qsTr("Videos (*.mp4 *.m4v *.mov *.mkv *.webm *.avi *.wmv)"),
                qsTr("All files (*)")
            ]
            onAccepted: Webcam.chooseVideoFile(selectedFile.toString())
        }
    }

    // The folder a FolderDialog was accepted with, as a URL string.
    function pickedFolder(dialog) {
        const picked = dialog.selectedFolder.toString()
        return picked.length > 0 ? picked : dialog.currentFolder.toString()
    }

    // ---- The sidebar: the sections in their groups (wide windows, Sidebar layout) ----
    SettingsNav {
        id: categoryRail
        objectName: "settingsSidebar"
        visible: !page.onePage
        // On the right in a right-to-left language, as the pages follow.
        anchors.left: parent.left
        anchors.leftMargin: Theme.contentPadding
        y: Theme.contentPadding
        width: 232
        height: parent.height - Theme.contentPadding * 2
        groups: page.groups
        categories: page.categories
        currentSection: page.currentSection
        statuses: page.statuses
        newSections: page.newSections
        onPicked: (id) => page.showSection(id)
    }

    // Search and the settings:quit link find Quit NectarLink in General:
    // scrolled into view, focused and flashed, never quit.
    function focusQuit() {
        showSection("general", quitRow())
    }

    Rectangle {
        visible: !page.onePage
        x: page.rtl ? categoryRail.x - 16 - width : categoryRail.x + categoryRail.width + 16
        y: Theme.contentPadding
        width: 1
        height: parent.height - Theme.contentPadding * 2
        color: Theme.outlineVariant
        opacity: 0.6
    }

    // ---- The sections ----
    ScrollRail { flick: contentFlickable }
    Flickable {
        id: contentFlickable
        objectName: "settingsContent"
        x: page.onePage || page.rtl ? 0 : (categoryRail.x + categoryRail.width + 33)
        y: 0
        width: page.onePage ? parent.width : parent.width - Theme.contentPadding - categoryRail.width - 33
        height: parent.height
        contentHeight: column.height + Theme.contentPadding * 2
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // Overlay the column without taking a row in its layout (#522).
        Rectangle {
            id: rowFlash
            objectName: "rowFlash"
            visible: opacity > 0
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
                onFinished: page.flashRow = null
            }
            FrameAnimation {
                running: rowFlashAnim.running && page.flashRow !== null
                onTriggered: page.placeFlash()
            }
        }

        Column {
            id: column
            width: Math.min(840, contentFlickable.width - Theme.contentPadding * 2)
            x: Math.max(Theme.contentPadding, Math.round((contentFlickable.width - width) / 2))
            y: Theme.contentPadding
            spacing: page.onePage ? 0 : Theme.gutter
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

            // The page's heading on one page; the section's in the sidebar layout.
            Column {
                width: parent.width
                bottomPadding: page.onePage ? 14 : 0
                spacing: 2
                Txt {
                    width: parent.width
                    text: page.onePage ? qsTr("Settings") : page.activeCategoryObj.title
                    role: "headline"
                    wrapMode: Text.WordWrap
                    elide: Text.ElideNone
                    Accessible.role: Accessible.Heading
                }
                Txt {
                    visible: !page.onePage
                    width: parent.width
                    text: page.activeCategoryObj.subtitle
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                }
            }

            // Search across every section (#522), and Fold all beside it (#813).
            Item {
                id: searchRow
                readonly property bool stacked: foldAllButton.visible && width < 460
                width: parent.width
                height: stacked ? searchBox.height + 8 + foldAllButton.height : searchBox.height

                Rectangle {
                    id: searchBox
                    anchors.left: parent.left
                    width: parent.width - (foldAllButton.visible && !searchRow.stacked ? foldAllButton.width + 8 : 0)
                    height: 40
                    radius: Theme.graphite ? Theme.radiusSm : height / 2
                    color: Theme.graphite ? "transparent"
                        : (Theme.glass ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(1, 1, 1, 0.50)) : Theme.surfaceContainerHighest)
                    border.width: searchInput.activeFocus ? 2 : 1
                    border.color: searchInput.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                    StrokeIcon {
                        id: searchIconSettings
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
                        width: 18; height: 18
                        path: StrokeIcons.search
                        color: Theme.surfaceContentVariant
                    }
                    TextInput {
                        id: searchInput
                        objectName: "settingsSearchInput"
                        anchors.left: searchIconSettings.right
                        anchors.leftMargin: 10
                        anchors.right: parent.right
                        anchors.rightMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
                        font.family: Theme.fontUi
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(14)
                        renderType: Theme.textRenderType
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        clip: true
                        Accessible.name: qsTr("Search settings")
                        Timer {
                            id: searchDelay
                            interval: 100
                            onTriggered: page.searchQuery = searchInput.text
                        }
                        onTextChanged: {
                            if (text.trim().length > 0)
                                searchDelay.restart()
                            else {
                                searchDelay.stop()
                                page.searchQuery = ""
                            }
                        }
                        function openFirst() {
                            searchDelay.stop()
                            page.searchQuery = text
                            if (page.searchResults.length > 0)
                                page.openResult(page.searchResults[0])
                        }
                        Keys.onReturnPressed: openFirst()
                        Keys.onEnterPressed: openFirst()
                        Keys.onEscapePressed: text = ""
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            visible: Theme.hintShown(searchInput)
                            role: "body"
                            muted: true
                            text: qsTr("Search settings")
                        }
                    }
                }

                Button {
                    id: foldAllButton
                    visible: page.onePage && folds.open.length > 0
                    // After the search box, or under its start when stacked;
                    // mirrored in a right-to-left language.
                    x: page.rtl ? (searchRow.stacked ? searchRow.width - width : 0)
                        : (searchRow.stacked ? 0 : searchRow.width - width)
                    y: searchRow.stacked ? searchBox.height + 8 : Math.round((searchBox.height - height) / 2)
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.chevronUp
                    text: qsTr("Fold all")
                    onClicked: folds.foldAll()
                }
            }
            Item { width: 1; height: page.onePage ? 12 : 0; visible: page.onePage }

            Card {
                width: parent.width
                visible: page.searchQuery.trim().length > 0
                enabled: !searchDelay.running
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
                            Accessible.name: modelData.item ? page.sectionTitle(modelData.section) + ", " + modelData.title : modelData.title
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
                                // "Section › Setting", or the section itself.
                                Txt {
                                    width: parent.width
                                    role: "label"
                                    text: resultRow.modelData.item
                                        ? page.sectionTitle(resultRow.modelData.section) + " › " + resultRow.modelData.title
                                        : resultRow.modelData.title
                                    elide: Text.ElideRight
                                }
                                Txt {
                                    visible: text.length > 0
                                    width: parent.width
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                    text: resultRow.modelData.description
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

            // ================================================================
            // YOUR DEVICES: Devices
            // ================================================================
            SettingsSection {
                id: devicesSection
                settingsSection: "devices"
                iconPath: page.category("devices").icon
                title: page.sectionTitle("devices")
                subtitle: page.category("devices").subtitle
                groupLabel: page.groupLabelFor("devices")
                onePage: page.onePage
                shown: page.sectionShown("devices")
                isNew: page.newSections.indexOf("devices") >= 0
                badgeText: DeviceList.count > 0 ? String(DeviceList.count) : ""
                prefetch: page.buildRest
                onToggled: page.toggleSection("devices")

                SettingsBody {
                // No devices yet.
                Card {
                    width: parent.width
                    visible: DeviceList.count === 0
                    Column {
                        width: parent.width
                        spacing: 10
                        Txt {
                            width: parent.width
                            text: qsTr("No devices paired yet")
                            role: "title"
                        }
                        Txt {
                            width: parent.width
                            text: qsTr("Pair your phone to get started.")
                            role: "bodySmall"
                            muted: true
                            wrapMode: Text.WordWrap
                        }
                        Row {
                            spacing: 8
                            Button {
                                variant: "tonal"
                                size: "sm"
                                iconPath: Icons.plus
                                text: qsTr("Pair a device")
                                onClicked: page.pairRequested()
                            }
                            Button {
                                variant: "text"
                                size: "sm"
                                iconPath: Icons.usb
                                text: qsTr("Install on a phone")
                                onClicked: page.showSection("install_phone")
                            }
                        }
                    }
                }

                // Every paired device, stacked. By ID: a phone coming near or
                // going would otherwise make its card, and its switch, again.
                Repeater {
                    model: settingsLogic.deviceIds.length > 0 ? settingsLogic.deviceIds.split(",") : []
                    delegate: Card {
                        id: deviceCard
                        // The device's ID.
                        required property string modelData
                        readonly property var device: settingsLogic.device(modelData) || ({})
                        readonly property string deviceId: modelData
                        readonly property string name: device.name || ""
                        readonly property bool online: Boolean(device.online)
                        readonly property bool isPc: device.role === "pc"
                        readonly property string proximity: device.proximity || ""
                        readonly property bool awayControl: Boolean(device.awayControl)
                        width: parent.width

                        Accessible.role: Accessible.Grouping
                        Accessible.name: name

                        Column {
                            width: parent.width
                            spacing: 14
                            Row {
                                width: parent.width
                                spacing: 12
                                Avatar {
                                    strokeIconPath: deviceCard.device.role === "tablet" ? StrokeIcons.settingsTablet
                                        : deviceCard.isPc ? StrokeIcons.settingsPc : StrokeIcons.settingsPhone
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
                                    Accessible.name: qsTr("Unpair %1").arg(deviceCard.name)
                                    onClicked: {
                                            const sheet = unpairSheet.load()
                                            sheet.deviceId = deviceCard.deviceId
                                            sheet.deviceName = deviceCard.name
                                            sheet.open()
                                    }
                                }
                            }
                            // Kept in the sidebar, a click away (#873).
                            ListRow {
                                id: railRow
                                width: parent.width
                                // Paired ones only: those are what count toward the limit.
                                readonly property var pinned: {
                                    let ids = []
                                    try { ids = JSON.parse(Preferences.railDevices || "[]") } catch (e) { ids = [] }
                                    return Array.isArray(ids) && DeviceList.revision >= 0
                                        ? ids.filter(id => DeviceList.rowOf(id) >= 0) : []
                                }
                                readonly property bool isPinned: pinned.indexOf(deviceCard.deviceId) >= 0
                                readonly property bool full: !isPinned && pinned.length >= Preferences.maxRailDevices()
                                iconPath: Icons.pin
                                newKey: "pin-to-sidebar"
                                title: qsTr("Pin to the sidebar")
                                description: railRow.full
                                    ? qsTr("Up to %n devices can be pinned.", "", Preferences.maxRailDevices())
                                    : qsTr("Keeps it in the sidebar, for switching in one click.")
                                Toggle {
                                    label: qsTr("Pin %1 to the sidebar", "%1 is a device name").arg(deviceCard.name)
                                    checked: railRow.isPinned
                                    enabled: !railRow.full
                                    onToggled: (on) => Preferences.setRailPinned(deviceCard.deviceId, on)
                                }
                            }
                            // Set on the phone (#862): read-only here.
                            ListRow {
                                width: parent.width
                                visible: !deviceCard.isPc && deviceCard.online && deviceCard.proximity.length > 0
                                    && deviceCard.awayControl
                                iconPath: StrokeIcons.location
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
                            ListRow {
                                id: hotspotRow
                                width: parent.width
                                visible: !deviceCard.isPc
                                property string network: AppController.hotspotNetwork(deviceCard.deviceId)
                                iconPath: StrokeIcons.wifi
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
                                            const sheet = hotspotSheet.load()
                                            sheet.deviceId = deviceCard.deviceId
                                            sheet.row = hotspotRow
                                            sheet.networks = JSON.parse(AppController.wifiNetworks() || "[]")
                                            sheet.open()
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
                            iconPath: StrokeIcons.plus
                            title: qsTr("Pair a new device")
                            description: qsTr("A phone, a tablet or another PC.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Pair")
                                Accessible.name: qsTr("Pair a new device")
                                onClicked: page.pairRequested()
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.laptop
                            title: qsTr("This PC's name")
                            newKey: "own-name"
                            description: qsTr("How this PC shows on your phones and other PCs. Leave it empty to use the computer's name, %1.").arg(Preferences.hostName())
                            Rectangle {
                                width: 200
                                height: 32
                                radius: Theme.radiusSm
                                color: Theme.glass
                                    ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(1, 1, 1, 0.50))
                                    : Theme.surfaceContainerHighest
                                border.width: ownNameInput.activeFocus ? 2 : 1
                                border.color: ownNameInput.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                                TextInput {
                                    id: ownNameInput
                                    anchors.fill: parent
                                    anchors.leftMargin: 8
                                    anchors.rightMargin: 8
                                    verticalAlignment: TextInput.AlignVCenter
                                    color: Theme.surfaceContent
                                    selectionColor: Theme.primaryContainer
                                    selectedTextColor: Theme.primaryContainerContent
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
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
                    }
                }
            }
            }

            // ================================================================
            // YOUR DEVICES: Permissions
            // ================================================================
            SettingsSection {
                settingsSection: "permissions"
                iconPath: page.category("permissions").icon
                title: page.sectionTitle("permissions")
                subtitle: page.category("permissions").subtitle
                groupLabel: page.groupLabelFor("permissions")
                onePage: page.onePage
                shown: page.sectionShown("permissions")
                isNew: page.newSections.indexOf("permissions") >= 0
                chipKind: page.statusOf("permissions").kind
                chipText: page.statusOf("permissions").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("permissions")

                PermissionsSection {
                    width: parent.width
                    logic: settingsLogic
                }
            }

            // ================================================================
            // YOUR DEVICES: Install on a phone (over USB), loaded only while
            // shown, so its checks for phones run only then.
            // ================================================================
            SettingsSection {
                settingsSection: "install_phone"
                iconPath: page.category("install_phone").icon
                title: page.sectionTitle("install_phone")
                subtitle: page.category("install_phone").subtitle
                groupLabel: page.groupLabelFor("install_phone")
                onePage: page.onePage
                shown: page.sectionShown("install_phone")
                isNew: page.newSections.indexOf("install_phone") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("install_phone")

                Loader {
                    active: page.active && page.sectionShown("install_phone")
                    visible: active
                    width: parent.width
                    sourceComponent: Component {
                        PhoneInstallPane { width: parent ? parent.width : 0 }
                    }
                }
            }

            // ================================================================
            // FEATURES: Calls
            // ================================================================
            SettingsSection {
                settingsSection: "calls"
                iconPath: page.category("calls").icon
                title: page.sectionTitle("calls")
                subtitle: page.category("calls").subtitle
                groupLabel: page.groupLabelFor("calls")
                onePage: page.onePage
                shown: page.sectionShown("calls")
                isNew: page.newSections.indexOf("calls") >= 0
                chipKind: page.statusOf("calls").kind
                chipText: page.statusOf("calls").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("calls")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.calls
                    uses: ["phone", "contacts"]
                    onOpenPermissions: page.showSection("permissions")
                }

                // What this PC's media does during a call (#1090).
                Card {
                    width: parent.width
                    CallMediaRows { width: parent.width }
                }

                // Calls through this PC (call.audio): what a phone call uses here.
                Card {
                    readonly property bool platformExcluded: Qt.platform.os !== "windows" && !page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTr("Calls through this PC"); role: "label"; muted: true }
                        ListRow {
                            id: callMicRow
                            width: parent.width
                            iconPath: StrokeIcons.mic
                            title: qsTr("Microphone for calls")
                            readonly property var mics: { try { return JSON.parse(PhoneCall.callMics) } catch (e) { return [] } }
                            readonly property string micName: {
                                const mic = mics.find(m => m.id === PhoneCall.callMic)
                                return mic ? mic.name : (Qt.platform.os === "windows" ? qsTr("Windows default") : qsTr("System default"))
                            }
                            description: qsTr("Talking through this PC on a call records %1.").arg(micName)
                            // Listed (on a worker) each time Calls shows, not
                            // whenever Settings is built.
                            readonly property bool listWanted: page.active && page.sectionShown("calls")
                            onListWantedChanged: if (listWanted) PhoneCall.refreshCallMics()
                            Component.onCompleted: if (listWanted) PhoneCall.refreshCallMics()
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
                            iconPath: StrokeIcons.call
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
                    readonly property bool platformExcluded: !page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    Column {
                        width: parent.width
                        spacing: 6
                        Txt { text: qsTr("Contacts"); role: "label"; muted: true }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.person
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
            }

            // ================================================================
            // FEATURES: Messages
            // ================================================================
            SettingsSection {
                settingsSection: "messages"
                iconPath: page.category("messages").icon
                title: page.sectionTitle("messages")
                subtitle: page.category("messages").subtitle
                groupLabel: page.groupLabelFor("messages")
                onePage: page.onePage
                shown: page.sectionShown("messages")
                isNew: page.newSections.indexOf("messages") >= 0
                chipKind: page.statusOf("messages").kind
                chipText: page.statusOf("messages").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("messages")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.messages
                    uses: ["sms", "contacts"]
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        // Mark read on the phone
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.messages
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
                            iconPath: StrokeIcons.messages
                            title: qsTr("Show chat apps in Messages")
                            description: qsTr("Include conversations from messaging apps like Telegram and WhatsApp alongside SMS. Notifications still appear when off.")
                            Toggle {
                                label: qsTr("Show chat apps in Messages")
                                checked: Preferences.showChatAppsInMessages
                                onToggled: (on) => Preferences.showChatAppsInMessages = on
                            }
                        }
                    }
                }

                // Texts and calls backup (#755): what each phone's backup holds, and saving it as a file.
                Card {
                    width: parent.width
                    visible: page.textsBackupPhoneIds.length > 0
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.history
                            title: qsTr("Texts and calls backup")
                            description: Qt.platform.os === "linux"
                                ? qsTr("New texts, picture messages and calls are copied once a day while the phone is connected, and kept on this PC where only your account's file permissions protect them. Nothing is changed or deleted on the phone. Save as file writes a copy you can keep anywhere.")
                                : qsTr("New texts, picture messages and calls are copied once a day while the phone is connected, and kept encrypted on this PC. Nothing is changed or deleted on the phone. Save as file writes a copy you can keep anywhere; that file isn't encrypted.")
                        }
                        Repeater {
                            // By id: the status changes as the backup reads, and rebuilding
                            // the rows would drop a click on a button.
                            model: page.textsBackupPhoneIds ? page.textsBackupPhoneIds.split(",") : []
                            delegate: Column {
                                id: textsDelegate
                                required property string modelData
                                readonly property var phone: page.textsBackupPhones.find((p) => p.id === modelData) || ({})
                                readonly property string lastText: phone.lastBackup > 0
                                    ? qsTr("Last backup %1").arg(new Date(phone.lastBackup).toLocaleString(Qt.locale(), Locale.ShortFormat))
                                    : ""
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: StrokeIcons.phone
                                    title: textsDelegate.phone.name
                                    description: [textsDelegate.phone.status, textsDelegate.lastText, textsDelegate.phone.note]
                                        .filter((t) => t && t.length > 0).join("\n")
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.refresh
                                            text: qsTr("Back up now")
                                            visible: Boolean(textsDelegate.phone.allowed)
                                            enabled: Boolean(textsDelegate.phone.online) && !textsDelegate.phone.busy
                                            onClicked: TextsBackup.backUpNow(textsDelegate.phone.id)
                                        }
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "tonal"
                                            size: "sm"
                                            text: qsTr("Save as file")
                                            visible: Boolean(textsDelegate.phone.exists)
                                            enabled: !textsDelegate.phone.busy
                                            onClicked: {
                                                const picker = textsBackupSaver.load()
                                                picker.deviceId = textsDelegate.phone.id
                                                picker.selectedFile = TextsBackup.suggestedFile(textsDelegate.phone.id,
                                                    new Date().toLocaleDateString(Qt.locale(), "yyyy-MM-dd"))
                                                picker.open()
                                            }
                                        }
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            text: qsTr("Delete")
                                            visible: Boolean(textsDelegate.phone.exists)
                                            enabled: !textsDelegate.phone.busy
                                            onClicked: {
                                                const id = textsDelegate.phone.id
                                                // Paired, its switch goes off too, or the next backup would copy it all again.
                                                const paired = Boolean(textsDelegate.phone.paired)
                                                clearOneSheet.load().ask(
                                                    qsTr("Delete the backup of %1?").arg(textsDelegate.phone.name),
                                                    paired
                                                        ? qsTr("The copy of its texts, picture messages and calls on this PC is deleted for good, and Back up texts and calls is turned off for it. The phone keeps its own, and files you saved stay.")
                                                        : qsTr("The copy of its texts, picture messages and calls on this PC is deleted for good. The phone keeps its own, and files you saved stay."),
                                                    () => {
                                                        if (paired)
                                                            AppController.setDeviceToggle(id, "backup", false)
                                                        TextsBackup.deleteBackup(id)
                                                    }, qsTr("Delete"))
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                RelatedLink {
                    text: qsTr("Copy one-time codes is in")
                    linkText: page.sectionTitle("clipboard")
                    onActivated: page.showSection("clipboard")
                }
            }
            }

            // ================================================================
            // FEATURES: Notifications
            // ================================================================
            SettingsSection {
                settingsSection: "notifications"
                iconPath: page.category("notifications").icon
                title: page.sectionTitle("notifications")
                subtitle: page.category("notifications").subtitle
                groupLabel: page.groupLabelFor("notifications")
                onePage: page.onePage
                shown: page.sectionShown("notifications")
                isNew: page.newSections.indexOf("notifications") >= 0
                chipKind: page.statusOf("notifications").kind
                chipText: page.statusOf("notifications").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("notifications")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.notifications
                    uses: ["notification_access"]
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("From your phones"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.bell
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
                            iconPath: StrokeIcons.lock
                            title: qsTr("Don't receive while this PC is locked")
                            description: qsTr("The phone sends nothing until you unlock. Then Home shows what's still on the phone.")
                            Toggle {
                                label: qsTr("Don't receive while this PC is locked")
                                checked: Preferences.holdWhenLocked
                                onToggled: (on) => Preferences.holdWhenLocked = on
                            }
                        }
                        Divider { width: parent.width }
                        // #1102: Windows' own notification sound, or none.
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.speaker
                            title: qsTr("Notification sound")
                            description: qsTr("Play a sound when a notification pops up. Calls still ring.")
                            Toggle {
                                label: qsTr("Notification sound")
                                checked: Preferences.notificationSound
                                onToggled: (on) => Preferences.notificationSound = on
                            }
                        }
                        Divider { width: parent.width }
                        // #1090: what media here does while a phone notification sounds.
                        ListRow {
                            id: notificationMediaRow
                            // settings:notifications:notification-media
                            objectName: "notification-media"
                            width: parent.width
                            iconPath: StrokeIcons.pause
                            newKey: "notification-media"
                            title: qsTr("Media during notification sounds")
                            description: page.onMac ? qsTr("NectarLink can lower the volume on macOS but cannot pause playback.")
                                : qsTr("When a notification makes a sound on your phone, media here pauses or gets quieter for a moment. Needs Android 10 or later.")
                            property string searchKeywords: qsTr("Pause media for notifications")
                            Segmented {
                                maxWidth: Math.max(180, notificationMediaRow.width - 32)
                                options: [
                                    { value: "pause", label: qsTr("Pause") },
                                    { value: "lower", label: qsTr("Lower the volume") },
                                    { value: "nothing", label: qsTr("Nothing") }
                                ].filter(option => !page.onMac || option.value !== "pause")
                                value: page.onMac && Preferences.notificationMedia === "pause" ? "nothing" : Preferences.notificationMedia
                                onPicked: (val) => Preferences.notificationMedia = val
                            }
                        }
                        // Each phone owns this switch (#862); the PC shows it.
                        Repeater {
                            model: page.sectionShown("notifications") ? DeviceList : null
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
                                    iconPath: StrokeIcons.location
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
                            iconPath: StrokeIcons.pause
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
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.moon
                            title: qsTr("Follow phone Do not disturb")
                            description: qsTr("Mute pop-ups while phone is on DND.")
                            Toggle {
                                label: qsTr("Follow phone Do not disturb")
                                checked: Preferences.syncDnd
                                onToggled: (on) => Preferences.syncDnd = on
                            }
                        }
                        // What the rail's Notifications badge counts (#1104).
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.bell
                            title: qsTr("Badge counts")
                            newKey: "badge-counts"
                            description: qsTr("The number on Notifications in the sidebar. Opening Notifications, or a notification, counts as looking.")
                            Segmented {
                                options: [
                                    { value: "new", label: qsTr("New since you looked") },
                                    { value: "all", label: qsTr("Everything on the phone") }
                                ]
                                value: Preferences.notificationBadgeAll ? "all" : "new"
                                onPicked: (val) => Preferences.notificationBadgeAll = val === "all"
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os === "windows" }
                        ListRow {
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded
                            iconPath: StrokeIcons.moon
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
                                NotificationAppRow {
                                    id: appEntry
                                    width: parent.width
                                    app: appRow.modelData.app
                                    name: appRow.modelData.name
                                    icon: appRow.modelData.icon
                                    rule: appRow.modelData.rule
                                    onRuleChosen: (rule) => NotificationList.setAppRule(appRow.modelData.app, rule)
                                    onMenuRequested: (x, y, byKeyboard) => page.openAppMenu(appEntry, x, y, appRow.modelData.app, byKeyboard)
                                }
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("To your phones"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.bell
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
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Phone battery"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.battery
                            title: qsTr("Battery alerts")
                            // Not tied to a phone's Notifications switch (#1064).
                            description: qsTr("Notify when phone battery is low or full, even when a phone's notifications are off.")
                            Toggle {
                                label: qsTr("Battery alerts")
                                checked: Preferences.batteryAlerts
                                onToggled: (on) => Preferences.batteryAlerts = on
                            }
                        }
                        // Sub-rows: the levels to alert at. A phone with its own charging
                        // limits on sends them, and those win (#1219).
                        Column {
                            id: batteryThresholdBlock
                            visible: Preferences.batteryAlerts
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            ListRow {
                                width: parent.width
                                iconPath: StrokeIcons.battery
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
                                iconPath: StrokeIcons.bolt
                                title: qsTr("Full charge target")
                                description: qsTr("Alert once when a charging phone reaches this level. A phone with its own limits uses those.")
                                ChargeTargetPicker {
                                    target: Preferences.batteryFullThreshold
                                    onPicked: (val) => Preferences.batteryFullThreshold = Number(val)
                                }
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Phone connection"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            // settings:notifications:disconnect-alerts
                            objectName: "disconnect-alerts"
                            width: parent.width
                            iconPath: StrokeIcons.phone
                            newKey: "disconnect-alerts"
                            title: qsTr("Disconnect alerts")
                            description: qsTr("Notify when a connected phone disconnects and doesn't come right back.")
                            Toggle {
                                objectName: "disconnectAlertsToggle"
                                label: qsTr("Disconnect alerts")
                                checked: Preferences.disconnectAlerts
                                onToggled: (on) => Preferences.disconnectAlerts = on
                            }
                        }
                    }
                }

                RelatedLink {
                    text: qsTr("Notification history is in")
                    linkText: page.sectionTitle("storage")
                    onActivated: page.showSection("storage")
                }
            }
            }

            // ================================================================
            // FEATURES: Photos
            // ================================================================
            SettingsSection {
                settingsSection: "photos"
                iconPath: page.category("photos").icon
                title: page.sectionTitle("photos")
                subtitle: page.category("photos").subtitle
                groupLabel: page.groupLabelFor("photos")
                onePage: page.onePage
                shown: page.sectionShown("photos")
                isNew: page.newSections.indexOf("photos") >= 0
                chipKind: page.statusOf("photos").kind
                chipText: page.statusOf("photos").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("photos")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.photos
                    uses: ["photos"]
                    onOpenPermissions: page.showSection("permissions")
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
                                    iconPath: StrokeIcons.phone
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
                                    iconPath: StrokeIcons.folder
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
                                                    const picker = photoBackupFolderPicker.load()
                                                    picker.deviceId = backupDelegate.phone.id
                                                    picker.open()
                                            }
                                        }
                                    }
                                }
                                ListRow {
                                    width: parent.width
                                    visible: Boolean(backupDelegate.phone.enabled)
                                    iconPath: StrokeIcons.video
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

                RelatedLink {
                    text: qsTr("Sync on Wi-Fi only is in")
                    linkText: page.sectionTitle("files")
                    onActivated: page.showSection("files")
                }
            }
            }

            // ================================================================
            // FEATURES: Files
            // ================================================================
            SettingsSection {
                settingsSection: "files"
                iconPath: page.category("files").icon
                title: page.sectionTitle("files")
                subtitle: page.category("files").subtitle
                groupLabel: page.groupLabelFor("files")
                onePage: page.onePage
                shown: page.sectionShown("files")
                isNew: page.newSections.indexOf("files") >= 0
                chipKind: page.statusOf("files").kind
                chipText: page.statusOf("files").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("files")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    rows: page.featureRows.files
                    uses: ["storage"]
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Sending and receiving"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.send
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
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            newKey: "screen-edge-drop"
                            iconPath: Icons.file
                            title: qsTr("Screen-edge file drop")
                            description: Qt.platform.os === "windows"
                                ? qsTr("Slide out a drop pill when you drag files to the screen edge.")
                                : qsTr("Windows only.")
                            opacity: Qt.platform.os === "windows" ? 1.0 : 0.5
                            Toggle {
                                label: qsTr("Screen-edge file drop")
                                enabled: Qt.platform.os === "windows"
                                checked: Preferences.screenEdgeDrop
                                onToggled: (on) => Preferences.screenEdgeDrop = on
                            }
                        }
                        Divider {
                            width: parent.width
                            visible: Qt.platform.os === "windows" && Preferences.screenEdgeDrop
                        }
                        ListRow {
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded && Preferences.screenEdgeDrop
                            title: qsTr("Drop edge")
                            description: qsTr("Which screen edge catches dragged files.")
                            Segmented {
                                options: [
                                    { value: "left", label: qsTr("Left edge") },
                                    { value: "right", label: qsTr("Right edge") }
                                ]
                                value: Preferences.screenEdgeDropSide
                                onPicked: (val) => Preferences.screenEdgeDropSide = val
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            objectName: "receivedFolderRow"
                            width: parent.width
                            newKey: "received-folder"
                            stackBelow: true
                            iconPath: StrokeIcons.download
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
                            iconPath: StrokeIcons.openExternal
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
                            width: parent.width
                            iconPath: StrokeIcons.copy
                            title: qsTr("Copy received files")
                            description: qsTr("Ready to Ctrl+V incoming files anywhere.")
                            Toggle {
                                label: qsTr("Copy received files")
                                checked: Preferences.clipboardAutoCopyReceivedFiles
                                onToggled: (on) => Preferences.clipboardAutoCopyReceivedFiles = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.globe
                            title: qsTr("LocalSend on local network")
                            description: qsTr("Share with nearby LocalSend devices without pairing.")
                            Toggle {
                                label: qsTr("LocalSend on local network")
                                checked: AppController.localsendEnabled
                                onToggled: (on) => AppController.toggleLocalsend(on)
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Phone storage on this PC"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: StrokeIcons.mic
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
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.folder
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
                                        onClicked: folderSyncSheet.load().openFor(phoneId)
                                }
                            }
                        }
                        Repeater {
                            model: page.folderSyncRuleCount
                            delegate: Column {
                                id: syncRuleDelegate
                                required property int index
                                readonly property var rule: page.folderSyncRules[index] || ({})
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    objectName: "syncRuleRow:" + syncRuleDelegate.rule.id
                                    width: parent.width
                                    iconPath: StrokeIcons.folder
                                    title: syncRuleDelegate.rule.phoneFolder + (syncRuleDelegate.rule.mode === "two_way" ? " ⇄ " : syncRuleDelegate.rule.mode === "one_way_pc_to_phone" ? " ← " : " → ") + syncRuleDelegate.rule.pcFolder
                                    readonly property string baseDescription: syncRuleDelegate.rule.mode === "two_way" && syncRuleDelegate.rule.removeDeleted ? qsTr("Two-way sync · conflict copies kept · deletions go across")
                                        : syncRuleDelegate.rule.mode === "two_way" ? qsTr("Two-way sync · conflict copies kept")
                                        : syncRuleDelegate.rule.mode === "one_way_pc_to_phone" ? qsTr("One-way · PC to phone")
                                        : syncRuleDelegate.rule.removeDeleted ? qsTr("One-way · phone to PC · removes files deleted on the phone")
                                        : qsTr("One-way · phone to PC")
                                    readonly property int ignoreCount: (syncRuleDelegate.rule.ignorePatterns || []).filter(p => String(p).trim().length > 0 && !String(p).trim().startsWith("#")).length
                                    readonly property bool includesDotfiles: Boolean(syncRuleDelegate.rule.includeDotfiles)
                                    description: baseDescription
                                        + (ignoreCount > 0 ? " · " + qsTr("%1 ignore pattern(s)").arg(ignoreCount) : "")
                                        + (includesDotfiles ? " · " + qsTr("dotfiles included") : "")
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.edit
                                            text: qsTr("Edit")
                                                onClicked: folderSyncSheet.load().openToEdit(syncRuleDelegate.rule)
                                        }
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.trash
                                            text: qsTr("Remove")
                                            onClicked: Preferences.removeFolderSyncRule(syncRuleDelegate.rule.id)
                                        }
                                        Toggle {
                                            objectName: "syncRuleToggle:" + syncRuleDelegate.rule.id
                                            anchors.verticalCenter: parent.verticalCenter
                                            label: syncRuleDelegate.rule.phoneFolder
                                            checked: Boolean(syncRuleDelegate.rule.enabled)
                                            onToggled: (on) => Preferences.setFolderSyncRuleEnabled(syncRuleDelegate.rule.id, on)
                                        }
                                    }
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.history
                            title: qsTr("Check synced folders every")
                            description: qsTr("How often this PC checks synced folders while connected. Shorter intervals slow down to every 10 minutes while nothing changes, to save phone battery.")
                            Segmented {
                                objectName: "folderSyncIntervalSegmented"
                                options: [
                                    { value: "15", label: qsTr("15 s") },
                                    { value: "30", label: qsTr("30 s") },
                                    { value: "60", label: qsTr("1 min") },
                                    { value: "300", label: qsTr("5 min") },
                                    { value: "900", label: qsTr("15 min") }
                                ]
                                value: String(Preferences.folderSyncIntervalSecs)
                                onPicked: (secs) => Preferences.folderSyncIntervalSecs = Number(secs)
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    ListRow {
                        width: parent.width
                        iconPath: StrokeIcons.wifi
                        title: qsTr("Sync on Wi-Fi only")
                        description: qsTr("Folder sync and photo backup wait while the phone is away, so they don't use its mobile data.")
                        Toggle {
                            label: qsTr("Sync on Wi-Fi only")
                            checked: Preferences.syncWifiOnly
                            onToggled: (on) => Preferences.syncWifiOnly = on
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("This PC's folders on your phones"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.folder
                            title: qsTr("Your PC in your pocket")
                            description: qsTr("Share Downloads, Documents, Desktop & Pictures.")
                            Toggle {
                                label: qsTr("Your PC in your pocket")
                                checked: Preferences.sharePcStorage
                                onToggled: (on) => Preferences.sharePcStorage = on
                            }
                        }
                    }
                }
            }
            }

            // ================================================================
            // FEATURES: Clipboard
            // ================================================================
            SettingsSection {
                settingsSection: "clipboard"
                iconPath: page.category("clipboard").icon
                title: page.sectionTitle("clipboard")
                subtitle: page.category("clipboard").subtitle
                groupLabel: page.groupLabelFor("clipboard")
                onePage: page.onePage
                shown: page.sectionShown("clipboard")
                isNew: page.newSections.indexOf("clipboard") >= 0
                chipKind: page.statusOf("clipboard").kind
                chipText: page.statusOf("clipboard").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("clipboard")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    rows: page.featureRows.clipboard
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.clipboard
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
                            stackBelow: true
                            iconPath: StrokeIcons.history
                            title: qsTr("Keep trying to send to offline devices for")
                            description: qsTr("How long copied items wait for an offline device before they are dropped.")
                            Segmented {
                                objectName: "offlineClipboardRetry"
                                options: [
                                    { value: "never", label: qsTr("Never") },
                                    { value: "1h", label: qsTr("1 hour") },
                                    { value: "1d", label: qsTr("1 day") },
                                    { value: "1w", label: qsTr("1 week") },
                                    { value: "until_sent", label: qsTr("Until sent") }
                                ]
                                value: Preferences.offlineClipboardRetry
                                onPicked: (choice) => Preferences.offlineClipboardRetry = choice
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.clipboard
                            title: qsTr("Clipboard follows control")
                            description: qsTr("Send your clipboard to the phone when you start controlling it, or when the mouse moves into its window.")
                            Toggle {
                                label: qsTr("Clipboard follows control")
                                checked: Preferences.flowFollowClipboard
                                onToggled: (on) => Preferences.flowFollowClipboard = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.openExternal
                            title: qsTr("Suggest clipboard actions")
                            description: qsTr("Open links, maps, numbers & emails from phone clips.")
                            Toggle {
                                label: qsTr("Suggest clipboard actions")
                                checked: Preferences.suggestClipboardActions
                                onToggled: (on) => Preferences.suggestClipboardActions = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.lock
                            title: qsTr("Copy one-time codes")
                            description: qsTr("Auto-copy verification codes from texts.")
                            Toggle {
                                label: qsTr("Copy one-time codes")
                                checked: Preferences.autoCopyOtp
                                onToggled: (on) => Preferences.autoCopyOtp = on
                            }
                        }
                        Divider { width: parent.width }
                        // A code copied automatically comes off the clipboard again (#744).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.lock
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
                        Divider {
                            width: parent.width
                            visible: Qt.platform.os !== "osx"
                        }
                        ListRow {
                            width: parent.width
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            iconPath: StrokeIcons.lock
                            title: qsTr("Sync copied passwords")
                            description: Qt.platform.os === "linux"
                                ? qsTr("Lets you send what password managers mark private. On Linux, you need to send it yourself each time.")
                                : qsTr("Also sends what password managers mark private. It leaves the phone's clipboard after a minute where Android allows it, and is never kept in history.")
                            Toggle {
                                label: qsTr("Sync copied passwords")
                                checked: Preferences.syncPasswords
                                onToggled: (on) => Preferences.syncPasswords = on
                            }
                        }
                        Divider {
                            width: parent.width
                            visible: Qt.platform.os === "linux"
                        }
                        ListRow {
                            objectName: "smallerCopiedPhotoPngRow"
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "linux"
                            visible: !platformExcluded
                            iconPath: StrokeIcons.photo
                            title: qsTr("Make copied photos smaller for apps that only take PNG")
                            description: qsTr("Shrinks the PNG copy of large photos to at most 2048 px on the longest side. Apps that take JPEG still get the original photo.")
                            Toggle {
                                objectName: "smallerCopiedPhotoPngToggle"
                                label: qsTr("Make copied photos smaller for apps that only take PNG")
                                checked: Preferences.smallerCopiedPhotoPng
                                onToggled: (on) => Preferences.smallerCopiedPhotoPng = on
                            }
                        }
                        ClipboardExcludedAppsRow {
                            width: parent.width
                            onOpenEditor: clipboardExcludedAppsSheet.load().show()
                        }
                    }
                }

                // Clipboard history's limits and incognito (#1240).
                Card {
                    id: clipboardHistoryControls
                    width: parent.width
                    // Nothing is saved with history off, so its limits wait for it.
                    readonly property bool historyOn: Preferences.clipboardHistory
                        && Boolean(AppController.clipboardHistoryPolicy)
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Clipboard history"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                            iconPath: StrokeIcons.eyeOff
                            title: qsTr("Incognito mode")
                            description: qsTr("Pause saving new clips to history on this PC. Clips still sync.")
                            Toggle {
                                objectName: "clipboardIncognito"
                                label: qsTr("Incognito mode")
                                enabled: clipboardHistoryControls.historyOn
                                checked: Boolean(page.clipboardPolicy.incognito)
                                onToggled: (on) => AppController.applyClipboardHistoryPolicy(on,
                                    page.clipboardPolicy.items, page.clipboardPolicy.seconds)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                            iconPath: StrokeIcons.history
                            title: qsTr("Move a copied item to the top")
                            description: qsTr("Copying something already in history moves it to the top of recent clips. Pinned clips stay where they are.")
                            Toggle {
                                objectName: "clipboardMoveToTop"
                                label: qsTr("Move a copied item to the top")
                                enabled: clipboardHistoryControls.historyOn
                                checked: Preferences.clipboardMoveToTop
                                onToggled: (on) => Preferences.clipboardMoveToTop = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                            iconPath: StrokeIcons.clipboard
                            title: qsTr("Maximum saved clips")
                            description: qsTr("The oldest clips go first. Pinned clips don't count.")
                            Segmented {
                                objectName: "clipboardMaxItems"
                                enabled: clipboardHistoryControls.historyOn
                                options: [25, 50, 100, 250, 500].map(count => ({ value: String(count), label: String(count) }))
                                value: String(page.clipboardPolicy.items)
                                onPicked: (count) => page.pickClipboardLimits(Number(count), page.clipboardPolicy.seconds)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            opacity: clipboardHistoryControls.historyOn ? 1.0 : 0.5
                            iconPath: StrokeIcons.clipboard
                            title: qsTr("Keep clipboard history for")
                            description: qsTr("How long unpinned clips stay.")
                            Segmented {
                                objectName: "clipboardRetention"
                                enabled: clipboardHistoryControls.historyOn
                                options: [
                                    { value: "3600", label: qsTr("1 hour") },
                                    { value: "86400", label: qsTr("1 day") },
                                    { value: "604800", label: qsTr("1 week") },
                                    { value: "2592000", label: qsTr("30 days") },
                                    { value: "0", label: qsTr("Forever") }
                                ]
                                value: String(page.clipboardPolicy.seconds)
                                onPicked: (seconds) => page.pickClipboardLimits(page.clipboardPolicy.items, Number(seconds))
                            }
                        }
                    }
                }

                // How the Shelf opens, closes and labels clips (#1239, #1344, #1280).
                Card {
                    id: shelfControls
                    width: parent.width
                    readonly property var controls: JSON.parse(Preferences.shelfControls || "{}")
                    readonly property int autoCloseDelay: [0, 5, 15, 30, 60, 300, 900].indexOf(Number(controls.autoCloseSeconds)) >= 0
                        ? Number(controls.autoCloseSeconds) : 0

                    function setOption(key, value) {
                        const next = Object.assign({}, controls)
                        next[key] = value
                        Preferences.saveShelfControls(JSON.stringify(next))
                    }

                    Column {
                        width: parent.width
                        Txt { text: qsTr("Shelf"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.clipboard
                            title: qsTr("Paste clip on double-click")
                            description: qsTr("Double-clicking a clip in the Shelf copies and pastes it into the active window, then restores the previous clipboard. Turn off to only copy.")
                            Toggle {
                                objectName: "shelfPasteOnDoubleClick"
                                label: qsTr("Paste clip on double-click")
                                checked: shelfControls.controls.pasteOnDoubleClick !== false
                                onToggled: (on) => shelfControls.setOption("pasteOnDoubleClick", on)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.clipboard
                            title: qsTr("Close Shelf after copying")
                            description: qsTr("A pinned Shelf stays open.")
                            Toggle {
                                label: qsTr("Close Shelf after copying")
                                checked: Boolean(shelfControls.controls.closeOnCopy)
                                onToggled: (on) => shelfControls.setOption("closeOnCopy", on)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: StrokeIcons.history
                            title: qsTr("Close Shelf after leaving it")
                            description: qsTr("How long an unpinned Shelf waits before closing when you click away. Coming back cancels the countdown.")
                            Segmented {
                                objectName: "shelfAutoCloseDelay"
                                options: [
                                    { value: "0", label: qsTr("Immediately") },
                                    { value: "5", label: qsTr("5 seconds") },
                                    { value: "15", label: qsTr("15 seconds") },
                                    { value: "30", label: qsTr("30 seconds") },
                                    { value: "60", label: qsTr("1 minute") },
                                    { value: "300", label: qsTr("5 minutes") },
                                    { value: "900", label: qsTr("15 minutes") }
                                ]
                                value: String(shelfControls.autoCloseDelay)
                                onPicked: (seconds) => shelfControls.setOption("autoCloseSeconds", Number(seconds))
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.settingsPhone
                            title: qsTr("Show which device each clip came from")
                            description: qsTr("Lists the device name under each clip in the Shelf.")
                            Toggle {
                                objectName: "shelfShowClipDevice"
                                label: qsTr("Show which device each clip came from")
                                checked: shelfControls.controls.showClipDevice !== false
                                onToggled: (on) => shelfControls.setOption("showClipDevice", on)
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os === "windows" }
                        ListRow {
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded
                            iconPath: StrokeIcons.desktop
                            title: qsTr("Open Shelf at screen edge")
                            description: qsTr("Opens when the pointer reaches the edge of the main screen. It waits while a full-screen app or game is in front.")
                            Toggle {
                                label: qsTr("Open Shelf at screen edge")
                                checked: Boolean(shelfControls.controls.edgeEnabled)
                                onToggled: (on) => shelfControls.setOption("edgeEnabled", on)
                            }
                        }
                        Column {
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded && Boolean(shelfControls.controls.edgeEnabled)
                            ListRow {
                                width: parent.width
                                title: qsTr("Screen edge")
                                Segmented {
                                    options: [
                                        { value: "left", label: qsTr("Left") },
                                        { value: "right", label: qsTr("Right") }
                                    ]
                                    value: shelfControls.controls.edgeLeft ? "left" : "right"
                                    onPicked: (side) => shelfControls.setOption("edgeLeft", side === "left")
                                }
                            }
                            ListRow {
                                width: parent.width
                                title: qsTr("Trigger position")
                                Segmented {
                                    options: [
                                        { value: "0", label: qsTr("Top") },
                                        { value: "50", label: qsTr("Center") },
                                        { value: "100", label: qsTr("Bottom") }
                                    ]
                                    value: String(shelfControls.controls.edgeOffset)
                                    onPicked: (offset) => shelfControls.setOption("edgeOffset", Number(offset))
                                }
                            }
                            ListRow {
                                width: parent.width
                                title: qsTr("Trigger height")
                                Segmented {
                                    options: [15, 25, 50].map(n => ({ value: String(n), label: qsTr("%1%").arg(n) }))
                                    value: String(shelfControls.controls.edgeHeight)
                                    onPicked: (height) => shelfControls.setOption("edgeHeight", Number(height))
                                }
                            }
                            ListRow {
                                width: parent.width
                                title: qsTr("Trigger thickness")
                                Segmented {
                                    options: [2, 4, 8].map(n => ({ value: String(n), label: qsTr("%1 px").arg(n) }))
                                    value: String(shelfControls.controls.edgeThickness)
                                    onPicked: (thickness) => shelfControls.setOption("edgeThickness", Number(thickness))
                                }
                            }
                            ListRow {
                                width: parent.width
                                title: qsTr("Edge indicator")
                                Segmented {
                                    options: [
                                        { value: "off", label: qsTr("Off") },
                                        { value: "neutral", label: qsTr("Neutral") },
                                        { value: "accent", label: qsTr("Accent") }
                                    ]
                                    value: shelfControls.controls.edgeIndicator || "off"
                                    onPicked: (indicator) => shelfControls.setOption("edgeIndicator", indicator)
                                }
                            }
                        }
                    }
                }

                // One footer with both, like every other section (#1182).
                RelatedLink {
                    text: qsTr("Clipboard history is in")
                    linkText: page.sectionTitle("storage")
                    onActivated: page.showSection("storage")
                    moreText: qsTr("Copy received files is in")
                    moreLinkText: page.sectionTitle("files")
                    onMoreActivated: page.showSection("files")
                }
            }
            }

            // ================================================================
            // FEATURES: Screen
            // ================================================================
            SettingsSection {
                settingsSection: "screen"
                iconPath: page.category("screen").icon
                title: page.sectionTitle("screen")
                subtitle: page.category("screen").subtitle
                groupLabel: page.groupLabelFor("screen")
                onePage: page.onePage
                shown: page.sectionShown("screen")
                isNew: page.newSections.indexOf("screen") >= 0
                chipKind: page.statusOf("screen").kind
                chipText: page.statusOf("screen").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("screen")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.screen
                    extra: screenExtra
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Phone screen on this PC"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.screenOff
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
                            iconPath: StrokeIcons.bolt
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
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.keyboard
                            title: qsTr("Enter sends messages")
                            description: qsTr("When you type on the phone from this PC, Enter presses the app's Send and Shift+Enter or Ctrl+Enter makes a new line. Needs Assist on the phone.")
                            Toggle {
                                label: qsTr("Enter sends messages")
                                checked: Preferences.enterSends
                                onToggled: (on) => Preferences.enterSends = on
                            }
                        }

                        Divider { width: parent.width }

                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.mirror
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
                            iconPath: StrokeIcons.eyeOff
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
                            iconPath: StrokeIcons.more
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
                            iconPath: StrokeIcons.window
                            title: qsTr("Toolbar beside the picture")
                            newKey: "toolbar-beside"
                            description: qsTr("Gives the toolbar a strip of the window beside the phone's picture, so it never covers the app. The window grows to make room for it.")
                            Toggle {
                                label: qsTr("Toolbar beside the picture")
                                checked: Preferences.mirrorToolbarOutside
                                onToggled: (on) => Preferences.mirrorToolbarOutside = on
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    // Exclude the whole card from search on Mac. A row also inherits
                    // visibility from the folded section, so it cannot drive its card.
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    Column {
                        width: parent.width
                        Txt { text: qsTr("This PC's screen on your phones"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            id: pcScreenResolutionRow
                            width: parent.width
                            iconPath: Icons.desktop
                            title: qsTr("Resolution")
                            description: qsTr("Use the phone's settings or set the quality here for the next stream.")
                            Segmented {
                                maxWidth: pcScreenResolutionRow.width
                                options: [
                                    { value: "0", label: qsTr("Follow phone") },
                                    { value: "480", label: "480p" },
                                    { value: "720", label: "720p" },
                                    { value: "1080", label: "1080p" },
                                    { value: "1440", label: "1440p" }
                                ]
                                value: String(Preferences.pcScreenResolution)
                                onPicked: (value) => Preferences.pcScreenResolution = Number(value)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            id: pcScreenFpsRow
                            width: parent.width
                            iconPath: Icons.bolt
                            title: qsTr("Frame rate")
                            Segmented {
                                maxWidth: pcScreenFpsRow.width
                                options: [
                                    { value: "0", label: qsTr("Follow phone") },
                                    { value: "15", label: "15" },
                                    { value: "30", label: "30" },
                                    { value: "60", label: "60" },
                                    { value: "90", label: "90" }
                                ]
                                value: String(Preferences.pcScreenFps)
                                onPicked: (value) => Preferences.pcScreenFps = Number(value)
                            }
                        }
                    }
                }
            }
            }

            // ================================================================
            // FEATURES: Camera
            // ================================================================
            SettingsSection {
                settingsSection: "camera"
                iconPath: page.category("camera").icon
                title: page.sectionTitle("camera")
                subtitle: page.category("camera").subtitle
                groupLabel: page.groupLabelFor("camera")
                onePage: page.onePage
                shown: page.sectionShown("camera")
                isNew: page.newSections.indexOf("camera") >= 0
                chipKind: page.statusOf("camera").kind
                chipText: page.statusOf("camera").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("camera")

                SettingsBody {
                // The one section-wide blocker: apps see the webcam only through the add-on.
                Rectangle {
                    visible: Qt.platform.os === "windows" && !Webcam.addonRegistered && DeviceList.count > 0
                    width: parent.width
                    height: bandRow.implicitHeight + 24
                    radius: Theme.graphite ? Theme.radiusSm : Theme.radiusLg
                    color: "transparent"
                    border.width: 1
                    border.color: Theme.warning
                    Row {
                        id: bandRow
                        anchors.left: parent.left
                        anchors.leftMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 28
                        spacing: 10
                        StrokeIcon {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 18; height: 18
                            path: StrokeIcons.settingsWarning
                            color: Theme.warning
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 28 - bandButton.width - 20
                            role: "bodySmall"
                            wrapMode: Text.WordWrap
                            text: qsTr("Apps see the webcam once the virtual camera add-on is set up.")
                        }
                        Button {
                            id: bandButton
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            enabled: !Webcam.addonBusy && !Webcam.addonNeedsProgramFiles
                            text: qsTr("Set up")
                            onClicked: Webcam.setupAddon()
                        }
                    }
                }

                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.camera
                    uses: ["camera"]
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.video
                            title: qsTr("Virtual camera add-on")
                            description: Webcam.addonStatus !== ""
                                ? Webcam.addonStatus
                                : Webcam.addonRegistered
                                ? qsTr("Registered for Zoom, Teams & Meet.")
                                : Webcam.addonNeedsProgramFiles
                                ? qsTr("Needs NectarLink in its default folder, Program Files. Reinstall it there to use this; your settings and pairings stay.")
                                : Webcam.addonNeedsSignedApp
                                ? qsTr("Needs NectarLink signed with an Apple Developer ID, which this preview isn't yet. macOS only adds a camera from a signed app.")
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
                                    enabled: !Webcam.addonBusy && (Webcam.addonRegistered
                                        || (!Webcam.addonNeedsProgramFiles && !Webcam.addonNeedsSignedApp))
                                    text: Webcam.addonRegistered ? qsTr("Remove") : qsTr("Set up")
                                    onClicked: Webcam.addonRegistered ? Webcam.removeAddon() : Webcam.setupAddon()
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            objectName: "webcamSourceRow"
                            width: parent.width
                            stackBelow: true
                            iconPath: StrokeIcons.video
                            title: qsTr("Source")
                            description: qsTr("What streams to the virtual camera.")
                            Segmented {
                                objectName: "webcamSourceSegmented"
                                options: [
                                    { value: "camera", label: qsTr("Camera") }
                                ].concat(Webcam.phoneScreenSupported ? [{ value: "screen", label: qsTr("Phone screen") }] : [])
                                 .concat(Webcam.videoFileSupported ? [{ value: "file", label: qsTr("Video file") }] : [])
                                 .concat(Webcam.pcWindowSupported ? [{ value: "pc_window", label: qsTr("PC window") }] : [])
                                value: Webcam.source
                                onPicked: (value) => Webcam.selectSource(value)
                            }
                        }

                        Divider {
                            width: parent.width
                            visible: (Webcam.source === "camera" || Webcam.source === "screen") && DeviceList.count > 1
                        }
                        ListRow {
                            objectName: "webcamPhoneRow"
                            width: parent.width
                            visible: (Webcam.source === "camera" || Webcam.source === "screen") && DeviceList.count > 1
                            iconPath: StrokeIcons.phone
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

                        Divider { width: parent.width; visible: Webcam.source === "camera" }
                        ListRow {
                            objectName: "webcamCameraLensRow"
                            width: parent.width
                            visible: Webcam.source === "camera"
                            iconPath: StrokeIcons.camera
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

                        Divider { width: parent.width; visible: Webcam.source === "file" }
                        ListRow {
                            objectName: "webcamVideoFileRow"
                            width: parent.width
                            visible: Webcam.source === "file"
                            iconPath: StrokeIcons.play
                            title: qsTr("Video file")
                            description: Webcam.videoFileName.length > 0
                                ? Webcam.videoFileName
                                : qsTr("No video chosen")
                            Row {
                                spacing: 8
                                Button {
                                    objectName: "webcamClearVideoBtn"
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Webcam.videoFileName.length > 0
                                    variant: "text"
                                    size: "sm"
                                    text: qsTr("Clear")
                                    onClicked: Webcam.clearVideoFile()
                                }
                                Button {
                                    objectName: "webcamChooseVideoBtn"
                                    anchors.verticalCenter: parent.verticalCenter
                                    variant: "tonal"
                                    size: "sm"
                                    iconPath: Icons.folder
                                    text: Webcam.videoFileName.length > 0 ? qsTr("Change") : qsTr("Choose video")
                                    onClicked: webcamVideoPicker.open()
                                }
                            }
                        }

                        Divider { width: parent.width; visible: Webcam.source === "pc_window" }
                        ListRow {
                            id: webcamPcWindowRow
                            objectName: "webcamPcWindowRow"
                            width: parent.width
                            visible: Webcam.source === "pc_window"
                            stackBelow: true
                            iconPath: StrokeIcons.window
                            title: qsTr("Window")
                            description: Webcam.pcWindowTitle.length > 0
                                ? Webcam.pcWindowTitle
                                : qsTr("Choose an open window to stream.")
                            // Listed each time this row shows, and again every
                            // few seconds while it stays up, so windows opened
                            // after NectarLink started or after the source was
                            // picked show up without Refresh (#1351).
                            readonly property bool listWanted: visible && page.active && page.sectionShown("camera")
                                && page.Window.window !== null && page.Window.window.visible
                            onListWantedChanged: if (listWanted) Webcam.refreshPcWindows()
                            Component.onCompleted: if (listWanted) Webcam.refreshPcWindows()
                            readonly property var windowEntries: {
                                try {
                                    const parsed = JSON.parse(Webcam.pcWindows)
                                    return Array.isArray(parsed) ? parsed : []
                                } catch (e) {
                                    return []
                                }
                            }
                            Column {
                                width: webcamPcWindowRow.fullRoom
                                spacing: 8
                                Timer {
                                    objectName: "webcamWindowListTimer"
                                    interval: 3000
                                    repeat: true
                                    running: webcamPcWindowRow.listWanted
                                    onTriggered: Webcam.refreshPcWindows()
                                }
                                Flow {
                                    width: parent.width
                                    spacing: 8
                                    Button {
                                        objectName: "webcamRefreshWindowsBtn"
                                        variant: "outline"
                                        size: "sm"
                                        iconPath: Icons.refresh
                                        text: qsTr("Refresh")
                                        onClicked: Webcam.refreshPcWindows()
                                    }
                                    Repeater {
                                        objectName: "webcamPcWindowRepeater"
                                        model: webcamPcWindowRow.windowEntries
                                        delegate: Chip {
                                            required property var modelData
                                            // A long title elides instead of running past the row.
                                            width: Math.min(implicitWidth, webcamPcWindowRow.fullRoom)
                                            interactive: true
                                            text: modelData.title
                                            selected: Webcam.pcWindowId === modelData.id
                                            onClicked: Webcam.selectPcWindow(modelData.id, modelData.title)
                                        }
                                    }
                                }
                                Txt {
                                    visible: webcamPcWindowRow.windowEntries.length === 0
                                    width: parent.width
                                    role: "bodySmall"
                                    muted: true
                                    text: qsTr("No open windows found")
                                }
                            }
                        }

                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.mirror
                            title: qsTr("Mirror image")
                            Toggle {
                                label: qsTr("Mirror image")
                                checked: Webcam.mirror
                                onToggled: (on) => Webcam.setMirrorImage(on)
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.camera
                            title: qsTr("Resolution")
                            Segmented {
                                // 4K only when the phone's camera in use can stream it, or for non-camera sources.
                                options: [
                                    { value: "720", label: "720p" },
                                    { value: "1080", label: "1080p" }
                                ].concat(Webcam.uhd || Webcam.source !== "camera" ? [{ value: "2160", label: "4K" }] : [])
                                value: String(Webcam.height)
                                onPicked: (value) => Webcam.setResolution(Number(value))
                            }
                        }

                        Divider { width: parent.width; visible: Webcam.source === "camera" }
                        ListRow {
                            objectName: "webcamTorchRow"
                            width: parent.width
                            visible: Webcam.source === "camera"
                            iconPath: StrokeIcons.flashlight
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
                                        : Webcam.source === "file"
                                        ? (Webcam.videoFileName.length > 0
                                           ? qsTr("Preview · %1").arg(Webcam.videoFileName)
                                           : qsTr("Choose a video file to stream as a webcam"))
                                        : Webcam.source === "pc_window"
                                        ? (Webcam.pcWindowTitle.length > 0
                                           ? qsTr("Preview · %1").arg(Webcam.pcWindowTitle)
                                           : qsTr("Choose a window to stream as a webcam"))
                                        : (Webcam.selectedPhoneName.length > 0
                                           ? qsTr("Preview · %1").arg(Webcam.selectedPhoneName)
                                           : qsTr("Pair a phone to use its camera as a webcam"))
                                }
                                Button {
                                    id: webcamStartBtn
                                    objectName: "webcamStartBtn"
                                    anchors.right: parent.right
                                    anchors.verticalCenter: parent.verticalCenter
                                    enabled: Webcam.phase === "streaming" || Webcam.phase === "asking" || Webcam.canStart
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
                                id: settingsWebcamPreview
                                objectName: "settingsWebcamPreview"
                                width: parent.width
                                height: Math.round(width * 9 / 16)
                                radius: Theme.radiusMd
                                color: "#121318"
                                border.width: 1
                                border.color: Theme.outlineVariant
                                clip: true
                                // Scrolled out of sight, it asks for no pictures. Measured
                                // again as the page scrolls or its layout changes.
                                readonly property bool inView: {
                                    if (!visible || height <= 0 || contentFlickable.contentHeight <= 0)
                                        return false
                                    const top = mapToItem(contentFlickable.contentItem, 0, 0).y - contentFlickable.contentY
                                    return top + height > 0 && top < contentFlickable.height
                                }
                                onInViewChanged: page.syncWebcamPreview()
                                Component.onCompleted: {
                                    page.webcamPreview = settingsWebcamPreview
                                    page.syncWebcamPreview()
                                }
                                Component.onDestruction: {
                                    if (page.webcamPreview === settingsWebcamPreview)
                                        page.webcamPreview = null
                                }
                                VideoView {
                                    anchors.fill: parent
                                    stream: "webcam"
                                }
                            }
                        }
                    }
                }

                RelatedLink {
                    text: qsTr("Take photo and Scan document shortcuts are in")
                    linkText: page.sectionTitle("shortcuts")
                    onActivated: page.showSection("shortcuts")
                }
            }
            }

            // ================================================================
            // FEATURES: Sound and media
            // ================================================================
            SettingsSection {
                settingsSection: "sound"
                iconPath: page.category("sound").icon
                title: page.sectionTitle("sound")
                subtitle: page.category("sound").subtitle
                groupLabel: page.groupLabelFor("sound")
                onePage: page.onePage
                shown: page.sectionShown("sound")
                isNew: page.newSections.indexOf("sound") >= 0
                chipKind: page.statusOf("sound").kind
                chipText: page.statusOf("sound").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("sound")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.sound
                    uses: ["microphone"]
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        // The right-hand time on Home's Now playing card (#658).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.play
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
                            iconPath: StrokeIcons.pause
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
                            iconPath: StrokeIcons.colorSwatch
                            title: qsTr("Plain Now playing")
                            newKey: "media-solid-colour"
                            description: qsTr("Now playing on Home and in the tray flyout uses the app's colors instead of the artwork's.")
                            Toggle {
                                label: qsTr("Plain Now playing")
                                checked: Preferences.mediaSolidColour
                                onToggled: (on) => Preferences.mediaSolidColour = on
                            }
                        }
                        Divider { width: parent.width; visible: !page.onMac }
                        // The order of this PC's player buttons in Now playing (#910).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.listBullets
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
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
                        // Default controls shown in Now playing (#1106).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.music
                            title: qsTr("Now playing layout")
                            description: qsTr("Which controls Now playing opens with on Home and in the tray flyout.")
                            Segmented {
                                options: [
                                    { value: "compact", label: qsTr("Compact") },
                                    { value: "controls", label: qsTr("Controls") },
                                    { value: "full", label: qsTr("Full") }
                                ]
                                value: ["controls", "full"].indexOf(Preferences.mediaLayout) >= 0 ? Preferences.mediaLayout : "compact"
                                onPicked: (v) => Preferences.mediaLayout = v
                            }
                        }
                        Divider { width: parent.width }
                        // Active player position in the all-players list (#1109).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.listBullets
                            title: qsTr("Active player at bottom")
                            description: qsTr("In the all-players list, put the active player below the other players so its buttons sit closer to a bottom taskbar.")
                            Toggle {
                                label: qsTr("Active player at bottom")
                                checked: Preferences.mediaActiveAtBottom
                                onToggled: (on) => Preferences.mediaActiveAtBottom = on
                            }
                        }
                        Divider { width: parent.width }
                        // Optional Open app button in Now playing's header (#1105).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.openExternal
                            title: qsTr("Show Open app button")
                            description: qsTr("Keep the open-app button in Now playing's header. Clicking the cover or title still opens the app.")
                            Toggle {
                                label: qsTr("Show Open app button")
                                checked: Preferences.mediaShowOpenApp
                                onToggled: (on) => Preferences.mediaShowOpenApp = on
                            }
                        }
                        // What's playing as the Discord status (#925), with its own divider.
                        DiscordPresenceRow { width: parent.width }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.speaker
                            title: qsTr("Stream PC audio to phone")
                            description: qsTr("Listen to PC audio through your phone.")
                            Toggle {
                                label: qsTr("Stream PC audio to phone")
                                checked: Preferences.streamPcAudioToPhone
                                onToggled: (on) => Preferences.streamPcAudioToPhone = on
                            }
                        }
                        Divider { width: parent.width; visible: muteWhilePlayedRow.visible }
                        // This PC goes quiet while a phone plays its sound (#1082). On
                        // Linux only Play on phone and Sound on phone mute it; a Mac, nothing yet.
                        ListRow {
                            id: muteWhilePlayedRow
                            width: parent.width
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            iconPath: StrokeIcons.soundOff
                            title: qsTr("Mute this PC while a phone plays its sound")
                            description: Qt.platform.os === "windows"
                                ? qsTr("With Stream PC audio to phone, Play on phone or Sound on phone. The phone still gets the sound, and this PC's speakers come back when it stops.")
                                : qsTr("With Play on phone or Sound on phone. The phone still gets the sound, and this PC's speakers come back when it stops.")
                            Toggle {
                                label: qsTr("Mute this PC while a phone plays its sound")
                                checked: Preferences.muteWhileWatched
                                onToggled: (on) => Preferences.muteWhileWatched = on
                            }
                        }
                        Divider { width: parent.width }
                        // #321: more buffer survives a busy Wi-Fi, less is closer to live.
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.speaker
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

                        Divider { width: parent.width; visible: btAudioSinkRow.visible }
                        // Windows Bluetooth A2DP sink: lets this PC act directly as a
                        // Bluetooth speaker for a paired phone without Elevated or prompts.
                        ListRow {
                            id: btAudioSinkRow
                            objectName: "btAudioSinkRow"
                            readonly property string status: Preferences.bluetoothAudioSink ? AppController.btAudioSinkStatus : "off"
                            readonly property bool canFix: status === "bt_off" || status === "not_paired"
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: !platformExcluded
                            iconPath: StrokeIcons.bluetooth
                            title: qsTr("Bluetooth speaker (A2DP)")
                            description: qsTr("Use this PC directly as a Bluetooth speaker for a paired phone, without phone approval prompts or Developer options.")
                            reason: status === "no_adapter" ? qsTr("This PC has no Bluetooth")
                                : status === "bt_off" ? qsTr("Bluetooth is off on this PC")
                                : status === "not_paired" ? qsTr("No phone is paired with this PC yet. Select Pair over Bluetooth and add your phone.")
                                : status === "waiting" ? qsTr("Waiting for a paired phone to connect")
                                : status === "connected" ? (AppController.btAudioSinkDevice.length > 0
                                    ? qsTr("Connected to %1").arg(AppController.btAudioSinkDevice)
                                    : qsTr("Connected over Bluetooth"))
                                : ""
                            reasonMuted: status === "waiting" || status === "connected"
                            Row {
                                spacing: 8
                                Button {
                                    objectName: "btAudioSinkFix"
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: btAudioSinkRow.canFix
                                    variant: "tonal"
                                    size: "sm"
                                    text: btAudioSinkRow.status === "bt_off" ? qsTr("Turn on Bluetooth") : qsTr("Pair over Bluetooth")
                                    onClicked: {
                                        if (btAudioSinkRow.status === "bt_off")
                                            AppController.turnOnBluetoothAudioSink()
                                        else
                                            AppController.pairOverBluetooth()
                                    }
                                }
                                Toggle {
                                    objectName: "btAudioSinkToggle"
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: qsTr("Bluetooth speaker (A2DP)")
                                    checked: Preferences.bluetoothAudioSink
                                    onToggled: function(v) {
                                        Preferences.bluetoothAudioSink = v
                                        if (v)
                                            AppController.turnOnBluetoothAudioSink()
                                    }
                                }
                                Connections {
                                    target: Qt.application
                                    enabled: Preferences.bluetoothAudioSink && btAudioSinkRow.visible
                                    function onStateChanged() {
                                        if (Qt.application.state === Qt.ApplicationActive)
                                            AppController.recheckBluetoothAudioSink()
                                    }
                                }
                            }
                        }

                        Divider { width: parent.width }

                        // Phone as microphone: its sound plays into an output; a
                        // virtual audio cable's other end is a microphone apps can pick.
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.mic
                            title: qsTr("Phone as microphone")
                            // Live into speakers: still say why apps don't see it (#1215).
                            description: PhoneMic.phase === "live"
                                ? (PhoneMic.cable
                                    ? qsTr("Live from %1, playing into %2.").arg(PhoneMic.deviceName).arg(PhoneMic.outputName)
                                    : qsTr("Live from %1, playing into %2. Other apps can pick it as a microphone once a virtual audio cable such as VB-CABLE is installed.").arg(PhoneMic.deviceName).arg(PhoneMic.outputName))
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
                            iconPath: StrokeIcons.speaker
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
                        // What plays when a phone rings this PC to find it.
                        ListRow {
                            width: parent.width
                            stackBelow: true
                            iconPath: StrokeIcons.ring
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
                    }
                }
            }
            }

            // ================================================================
            // FEATURES: Control
            // ================================================================
            SettingsSection {
                settingsSection: "control"
                iconPath: page.category("control").icon
                title: page.sectionTitle("control")
                subtitle: page.category("control").subtitle
                groupLabel: page.groupLabelFor("control")
                onePage: page.onePage
                shown: page.sectionShown("control")
                isNew: page.newSections.indexOf("control") >= 0
                chipKind: page.statusOf("control").kind
                chipText: page.statusOf("control").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("control")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    rows: page.featureRows.control
                    extra: controlExtra
                    onOpenPermissions: page.showSection("permissions")
                }

                // macOS Accessibility permission, required for incoming mouse and keyboard control.
                Card {
                    id: macAccessibilityCard
                    readonly property bool platformExcluded: !page.onMac
                    visible: !platformExcluded
                    width: parent.width
                    property bool granted: page.onMac ? AppController.accessibilityGranted() : true
                    Timer {
                        interval: 2000
                        repeat: true
                        running: page.onMac && page.active && page.sectionShown("control") && !macAccessibilityCard.granted
                        onTriggered: macAccessibilityCard.granted = AppController.accessibilityGranted()
                    }
                    Connections {
                        target: page
                        function onActiveChanged() {
                            if (page.onMac && page.active)
                                macAccessibilityCard.granted = AppController.accessibilityGranted()
                        }
                    }
                    ListRow {
                        objectName: "macAccessibilityRow"
                        readonly property bool platformExcluded: !page.onMac
                        width: parent.width
                        iconPath: StrokeIcons.settingsShield
                        title: qsTr("Accessibility")
                        description: macAccessibilityCard.granted
                            ? qsTr("Allowed. Other devices can move this Mac's pointer and type here.")
                            : qsTr("Needed so another PC or phone can move this Mac's pointer and type here. Turn on NectarLink in System Settings › Privacy & Security › Accessibility.")
                        Row {
                            spacing: 10
                            Row {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: macAccessibilityCard.granted
                                spacing: 6
                                StatusDot {
                                    anchors.verticalCenter: parent.verticalCenter
                                    online: true
                                }
                                Txt {
                                    anchors.verticalCenter: parent.verticalCenter
                                    role: "bodySmall"
                                    muted: true
                                    text: qsTr("Allowed")
                                }
                            }
                            Button {
                                objectName: "macAccessibilityAllowButton"
                                anchors.verticalCenter: parent.verticalCenter
                                visible: !macAccessibilityCard.granted
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Allow…")
                                onClicked: AppController.openAccessibilitySettings()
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
                            iconPath: StrokeIcons.terminal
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
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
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
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(12)
                                    renderType: Theme.textRenderType
                                    echoMode: TextInput.Password
                                    passwordCharacter: "\u2022"
                                    Accessible.name: qsTr("OBS WebSocket password")
                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: parent.width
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
            }

            // ================================================================
            // FEATURES: Lock, unlock and wake
            // ================================================================
            SettingsSection {
                settingsSection: "lock_wake"
                iconPath: page.category("lock_wake").icon
                title: page.sectionTitle("lock_wake")
                subtitle: page.category("lock_wake").subtitle
                groupLabel: page.groupLabelFor("lock_wake")
                onePage: page.onePage
                shown: page.sectionShown("lock_wake")
                isNew: page.newSections.indexOf("lock_wake") >= 0
                chipKind: page.statusOf("lock_wake").kind
                chipText: page.statusOf("lock_wake").text
                prefetch: page.buildRest
                onToggled: page.toggleSection("lock_wake")

                SettingsBody {
                FeatureDeviceCards {
                    width: parent.width
                    logic: settingsLogic
                    kinds: ["phone", "tablet"]
                    rows: page.featureRows.lock_wake
                    extra: lockExtra
                    onOpenPermissions: page.showSection("permissions")
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.power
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
                    }
                }
            }
            }

            // ================================================================
            // APP: Appearance
            // ================================================================
            SettingsSection {
                settingsSection: "appearance"
                iconPath: page.category("appearance").icon
                lightIcon: true
                title: page.sectionTitle("appearance")
                subtitle: page.category("appearance").subtitle
                groupLabel: page.groupLabelFor("appearance")
                onePage: page.onePage
                shown: page.sectionShown("appearance")
                isNew: page.newSections.indexOf("appearance") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("appearance")

                SettingsBody {
                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: Icons.palette
                            lightIcon: true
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
                            lightIcon: true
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
                            lightIcon: true
                            title: qsTr("App size")
                            description: qsTr("Makes everything bigger, text included. Applies when you restart NectarLink.")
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
                        Divider { width: parent.width }
                        // #733: text only, live, on top of App size.
                        ListRow {
                            width: parent.width
                            iconPath: Icons.resize
                            lightIcon: true
                            title: qsTr("Text size")
                            newKey: "text-size"
                            description: qsTr("Makes text bigger without changing the rest.")
                            Segmented {
                                options: [
                                    { value: 100, label: qsTr("Default") },
                                    { value: 112, label: qsTr("Large") },
                                    { value: 125, label: qsTr("Larger") }
                                ]
                                value: Preferences.textSize
                                onPicked: (value) => Preferences.textSize = Number(value)
                            }
                        }
                        Divider { width: parent.width }
                        // #733, #785: the theme's font, the system's, or one picked
                        // from the list (named in its own font).
                        ListRow {
                            id: fontRow
                            width: parent.width
                            iconPath: Icons.text
                            lightIcon: true
                            title: qsTr("Font")
                            newKey: "font"
                            description: qsTr("The theme's own font, the system's, or another one on this PC.")
                            Segmented {
                                // A picked family that's still installed; one that's
                                // gone reads as the theme's.
                                readonly property bool named: Theme.fontChoice !== "" && Theme.fontChoice !== "system"
                                    && Theme.pickedFont === Theme.fontChoice
                                maxWidth: fontRow.width
                                options: [
                                    { value: "", label: qsTr("Theme") },
                                    { value: "system", label: qsTr("System") },
                                    named ? { value: Theme.fontChoice, label: Theme.fontChoice }
                                          : { value: "more", label: qsTr("More") }
                                ]
                                value: Theme.fontChoice === "system" ? "system" : (named ? Theme.fontChoice : "")
                                onPicked: (v) => {
                                    if (v === "" || v === "system")
                                        Preferences.fontFamily = v
                                    else
                                            fontSheet.load().show()
                                }
                            }
                        }
                        Divider { width: parent.width; visible: textDrawingRow.visible }
                        // #785: how text is drawn. macOS draws it its own way.
                        ListRow {
                            id: textDrawingRow
                            width: parent.width
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            iconPath: Icons.brightness
                            lightIcon: true
                            title: qsTr("Text")
                            newKey: "text-drawing"
                            description: Qt.platform.os === "windows"
                                ? qsTr("Sharp lines letters up with the screen's pixels. Smooth keeps their exact shapes. Automatic uses Sharp in Fluent and for Chinese and Japanese on Windows below 150% scale.")
                                : qsTr("Sharp lines letters up with the screen's pixels. Smooth keeps their exact shapes. Automatic uses Smooth.")
                            Segmented {
                                options: [
                                    { value: "auto", label: qsTr("Automatic") },
                                    { value: "sharp", label: qsTr("Sharp") },
                                    { value: "smooth", label: qsTr("Smooth") }
                                ]
                                value: Preferences.textRendering
                                onPicked: (value) => Preferences.textRendering = value
                            }
                        }
                        // Hive's colors are fixed, and Fluent follows Windows' accent: no seed to pick.
                        Divider { width: parent.width; visible: !Theme.graphite && !Theme.hive && !Theme.fluent }
                        ListRow {
                            id: colorRow
                            width: parent.width
                            visible: !Theme.graphite && !Theme.hive && !Theme.fluent
                            stackBelow: true
                            iconPath: Icons.colorDrop
                            lightIcon: true
                            title: qsTr("Color")
                            Column {
                                id: colorControl
                                // Wraps within the row: several phones, or long phone
                                // names, ran past its edge (#1065).
                                width: colorRow.trailingRoom
                                spacing: 8

                                Flow {
                                    id: swatchesRow
                                    width: parent.width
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
                                        StrokeIcon {
                                            anchors.centerIn: parent
                                            width: 14; height: 14
                                            stroke: 2
                                            path: StrokeIcons.photo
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
                                            StrokeIcon {
                                                anchors.centerIn: parent
                                                width: 14; height: 14
                                                stroke: 2
                                                path: StrokeIcons.check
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
                                                // Drawn small at its own size: a scaled one blurs.
                                                compact: true
                                                checked: Preferences.amoled
                                                label: qsTr("Pure black (AMOLED)")
                                                onToggled: (on) => Preferences.amoled = on
                                            }
                                        }
                                    }
                                }

                                // Dynamic pills row: Playing media artwork + paired phone color pills
                                Flow {
                                    id: phonePillsRow
                                    width: parent.width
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
                                                StrokeIcon {
                                                    anchors.centerIn: parent
                                                    width: 11; height: 11
                                                    stroke: 2
                                                    path: StrokeIcons.music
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
                                                    StrokeIcon {
                                                        anchors.centerIn: parent
                                                        width: 11; height: 11
                                                        stroke: 2
                                                        path: StrokeIcons.phone
                                                        color: "white"
                                                    }
                                                }
                                                Txt {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    // A long name ends in "…" rather than running past the row.
                                                    width: Math.min(implicitWidth, Math.max(60, phonePillsRow.width - 46))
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
                        Divider { width: parent.width; visible: Theme.hive || appearanceBottomPair.visible || fluentBackdropRow.visible }

                        // Fluent: which of Windows 11's backdrops shows behind the app.
                        ListRow {
                            id: fluentBackdropRow
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "windows"
                            visible: Theme.fluent && !platformExcluded
                                && !!Window.window && Window.window.systemBackdropSupported === true
                            iconPath: Icons.desktop
                            lightIcon: true
                            title: qsTr("Backdrop")
                            description: Preferences.fluentBackdrop === "mica_alt"
                                ? qsTr("More of your wallpaper's color, as in tabbed apps.")
                                : (Preferences.fluentBackdrop === "acrylic"
                                    ? qsTr("Blurs what's behind the window.")
                                    : (Preferences.fluentBackdrop === "none"
                                        ? qsTr("Solid colors, no wallpaper tint.")
                                        : qsTr("Tinted with your wallpaper, as in Windows' own apps.")))
                            Segmented {
                                options: [
                                    { value: "mica", label: qsTr("Mica") },
                                    { value: "mica_alt", label: qsTr("Mica Alt") },
                                    { value: "acrylic", label: qsTr("Acrylic") },
                                    { value: "none", label: qsTr("Off") }
                                ]
                                value: Preferences.fluentBackdrop
                                onPicked: (val) => Preferences.fluentBackdrop = val
                            }
                        }

                        // Hive: the comb's motion instead of Mica (Hive keeps its own colors).
                        ListRow {
                            width: parent.width
                            visible: Theme.hive
                            iconPath: Icons.sparkle
                            lightIcon: true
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

                        // Hive: Pure black sits under Animated comb.
                        Divider { width: parent.width; visible: Theme.hive && appearanceBottomPair.showGraphiteAmoled }

                        // Side-by-side when Graphite Dark shows Pure Black + Mica backdrop.
                        // Hive Dark shows Pure black alone (it has no Mica).
                        Item {
                            id: appearanceBottomPair
                            readonly property bool showGraphiteAmoled: (Theme.graphite || Theme.hive) && Theme.dark
                            // Fluent picks its backdrop in the row above, and Glass
                            // always has its own, so the switch would say nothing true.
                            readonly property bool showMica: Qt.platform.os === "windows" && Theme.micaSwitchShown
                                && !!Window.window && Window.window.systemBackdropSupported === true
                            visible: showMica || showGraphiteAmoled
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
                                // Side by side, the first on the right in a right-to-left language.
                                x: appearanceBottomPair.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: appearanceBottomPair.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: appearanceBottomPair.colWidth
                                iconPath: Icons.moon
                                lightIcon: true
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
                                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                                visible: appearanceBottomPair.showMica
                                x: appearanceBottomPair.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: !appearanceBottomPair.showGraphiteAmoled
                                    ? 0
                                    : (appearanceBottomPair.splitCols
                                        ? Math.round((parent.height - height) / 2)
                                        : (graphiteAmoledRow.implicitHeight + 1))
                                width: appearanceBottomPair.colWidth
                                iconPath: Icons.desktop
                                lightIcon: true
                                title: qsTr("Mica backdrop")
                                description: Qt.platform.os === "windows"
                                    ? qsTr("Tint window with desktop wallpaper.")
                                    : qsTr("Only on Windows 11.")
                                readonly property bool blockedByAmoled: Theme.amoled
                                opacity: Qt.platform.os === "windows" && !blockedByAmoled ? 1.0 : 0.5
                                Toggle {
                                    label: qsTr("Mica backdrop")
                                    enabled: Qt.platform.os === "windows" && !micaRow.blockedByAmoled
                                    checked: Preferences.backdrop && !micaRow.blockedByAmoled
                                    onToggled: (on) => Preferences.backdrop = on
                                }
                            }
                        }
                    }
                }

                // The phone on Home: the theme's look, the phone's own
                // wallpaper, or a picture from this PC.
                Card {
                    width: parent.width
                    PhonePictureRow {
                        width: parent.width
                    }
                }

                // #813: one section at a time, or all of them on one page.
                Card {
                    width: parent.width
                    ListRow {
                        id: settingsLayoutRow
                        width: parent.width
                        iconPath: Icons.listBullets
                        lightIcon: true
                        title: qsTr("Settings layout")
                        newKey: "settings-layout"
                        description: page.wideLayout
                            ? qsTr("Sidebar shows one section at a time. One page lists every section, and each opens where it is.")
                            : qsTr("Sidebar shows one section at a time. One page lists every section, and each opens where it is. A narrow window always shows one page.")
                        Segmented {
                            maxWidth: settingsLayoutRow.width
                            options: [
                                { value: "sidebar", label: qsTr("Sidebar") },
                                { value: "one_page", label: qsTr("One page") }
                            ]
                            value: Preferences.settingsLayout === "one_page" ? "one_page" : "sidebar"
                            onPicked: (v) => {
                                Preferences.settingsLayout = v
                                // Keep Appearance open and this row in view.
                                Qt.callLater(() => page.showSection("appearance", settingsLayoutRow))
                            }
                        }
                    }
                }

                // #476: every phone's Home back to the cards and order it came with.
                Card {
                    width: parent.width
                    ListRow {
                        width: parent.width
                        iconPath: Icons.home
                        title: qsTr("Home layout")
                        description: page.homeResetUndo
                            ? qsTr("Every phone's Home is back to the default.")
                            : qsTr("Each phone's Home keeps the cards you arranged. Customize it from Home.")
                        Row {
                            spacing: 8
                            Button {
                                visible: page.homeResetUndo
                                variant: "text"
                                size: "sm"
                                text: qsTr("Undo")
                                Accessible.name: qsTr("Undo resetting Home")
                                onClicked: {
                                    Preferences.undoResetAllHomeLayouts()
                                    page.homeResetUndo = false
                                }
                            }
                            Button {
                                visible: !page.homeResetUndo
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Reset Home on all devices")
                                onClicked: page.homeResetUndo = Preferences.resetAllHomeLayouts()
                            }
                        }
                    }
                }

                // #1062: reorder the sidebar's page buttons or put them back.
                Card {
                    width: parent.width
                    ListRow {
                        objectName: "railPagesRow"
                        width: parent.width
                        iconPath: Icons.listBullets
                        lightIcon: true
                        title: qsTr("Sidebar pages")
                        description: qsTr("Drag page buttons in the sidebar to reorder them, or arrange them here.")
                        Row {
                            spacing: 8
                            Button {
                                objectName: "reorderRailPagesBtn"
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Reorder pages")
                                onClicked: railPagesSheet.open()
                            }
                            Button {
                                objectName: "resetRailPagesBtn"
                                variant: "text"
                                size: "sm"
                                enabled: Preferences.railPagesCustom
                                text: qsTr("Reset order")
                                onClicked: Preferences.resetRailPages()
                            }
                        }
                    }
                }
            }
            }

            // ================================================================
            // APP: General
            // ================================================================
            SettingsSection {
                settingsSection: "general"
                iconPath: page.category("general").icon
                title: page.sectionTitle("general")
                subtitle: page.category("general").subtitle
                groupLabel: page.groupLabelFor("general")
                onePage: page.onePage
                shown: page.sectionShown("general")
                isNew: page.newSections.indexOf("general") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("general")

                SettingsBody {
                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        // Language: the system's, English, or another one the app
                        // speaks, picked from a list (each named in its own language).
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.globe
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
                                // Side by side, the first on the right in a right-to-left language.
                                x: startupPairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: startupPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: startupPairRow.colWidth
                                iconPath: StrokeIcons.play
                                title: Qt.platform.os === "windows" ? qsTr("Start with Windows") : qsTr("Start at login")
                                description: qsTr("Launch in the tray when you sign in.")
                                Toggle {
                                    id: startSwitch
                                    label: Qt.platform.os === "windows" ? qsTr("Start with Windows") : qsTr("Start at login")
                                    checked: Preferences.startWithWindows
                                    onToggled: (on) => Preferences.startWithWindows = on
                                    // The system refused it: the setting is back, the switch says why.
                                    Connections {
                                        target: Preferences
                                        function onSwitchFailed(key, reason) {
                                            if (key === "startWithWindows")
                                                startSwitch.reject(reason)
                                        }
                                    }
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
                                // settings:general:on-close (the first-close question, the Island menu).
                                objectName: "on-close"
                                x: startupPairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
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
                            iconPath: StrokeIcons.palette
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
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width }

                            TrayClickRows {
                                width: parent.width
                                picker: trayActionSheet
                            }

                            Column {
                                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                                visible: !platformExcluded
                                width: parent.width
                                spacing: 0

                                Divider { width: parent.width }

                                ListRow {
                                    id: trayHoverRow
                                    width: parent.width
                                    iconPath: StrokeIcons.window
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
                                    iconPath: StrokeIcons.volumeUp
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

                            Divider { width: parent.width }

                            MediaTrayRows {
                                width: parent.width
                                picker: trayActionSheet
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
                            iconPath: StrokeIcons.island
                            title: qsTr("Nectar Island")
                            description: page.onMac
                                ? qsTr("Live calls, transfers and media in the menu bar, or as a floating pill.")
                                : qsTr("Top-screen pill for calls, transfers & media.")
                            Toggle {
                                label: qsTr("Nectar Island")
                                checked: page.islandOn
                                onToggled: (on) => page.setIslandOn(on)
                            }
                        }

                        // Sub-row: Granular Nectar Island triggers (Calls, Transfers, Media, Notifications)
                        Column {
                            id: islandTriggersBlock
                            visible: page.islandOn
                            width: parent.width
                            spacing: 0

                            Divider { width: parent.width; visible: islandStyleRow.visible }

                            // On a Mac: on the menu bar icon, as macOS shows its Live
                            // Activities, or the floating pill (off unless chosen).
                            ListRow {
                                id: islandStyleRow
                                readonly property bool platformExcluded: !page.onMac
                                visible: !platformExcluded
                                width: parent.width
                                title: qsTr("Island style")
                                description: qsTr("On the menu bar icon, like the Mac's own Live Activities, or as a pill floating below the menu bar.")
                                Segmented {
                                    maxWidth: Math.max(180, islandStyleRow.width - 32)
                                    options: [
                                        { value: "menubar", label: qsTr("In the menu bar") },
                                        { value: "floating", label: qsTr("Floating") }
                                    ]
                                    value: Preferences.nectarIsland ? "floating" : "menubar"
                                    onPicked: (val) => page.setIslandStyle(val)
                                }
                            }

                            Divider { width: parent.width; visible: islandShowRow.visible }

                            // #1310: always, while something's on, or only a moment.
                            // Turning Nectar Island off above is "never".
                            ListRow {
                                id: islandShowRow
                                visible: !page.islandInMenuBar
                                width: parent.width
                                title: qsTr("Island shows")
                                newKey: "island-show"
                                description: qsTr("Always, while something's on, or for a few seconds when something starts. Calls stay shown.")
                                Segmented {
                                    maxWidth: Math.max(180, islandShowRow.width - 32)
                                    options: [
                                        { value: "always", label: qsTr("Always") },
                                        { value: "activity", label: qsTr("While something's on") },
                                        { value: "brief", label: qsTr("Briefly") }
                                    ]
                                    value: Preferences.nectarIslandShow === "always" || Preferences.nectarIslandShow === "brief"
                                        ? Preferences.nectarIslandShow : "activity"
                                    onPicked: (val) => Preferences.nectarIslandShow = val
                                }
                            }

                            Divider { width: parent.width }

                            ListRow {
                                id: islandTriggersRow
                                width: parent.width
                                title: qsTr("Island triggers")
                                description: page.islandInMenuBar
                                    ? qsTr("Choose what shows in the menu bar. Notifications stay banners.")
                                    : qsTr("Choose when the top pill appears.")

                                Row {
                                    id: islandTriggersRowItems
                                    spacing: 8

                                    Repeater {
                                        model: [
                                            { key: "calls", label: qsTr("Calls"), icon: StrokeIcons.call },
                                            { key: "transfers", label: qsTr("Transfers"), icon: StrokeIcons.send },
                                            { key: "media", label: qsTr("Media"), icon: StrokeIcons.music },
                                            { key: "notifications", label: qsTr("Alerts"), icon: StrokeIcons.bell }
                                        ].filter((t) => !page.islandInMenuBar || t.key !== "notifications")
                                        // One target per chip: a click anywhere, Space or
                                        // Enter flips it; the switch in it only shows it.
                                        delegate: Rectangle {
                                            id: trigChip
                                            objectName: "triggerChip:" + modelData.key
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
                                            // What it shows: the switch's state, which moves on the click.
                                            readonly property bool shownOn: trigSwitch.shownOn
                                            height: 30
                                            width: trigChipRow.implicitWidth + 16
                                            radius: 15
                                            color: shownOn
                                                ? (Theme.glass ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.16) : Theme.secondaryContainer)
                                                : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
                                            border.width: Theme.focusVisible(trigChip) ? 2 : 1
                                            border.color: shownOn || Theme.focusVisible(trigChip) ? Theme.primary : Theme.cardBorder
                                            activeFocusOnTab: true

                                            Accessible.role: Accessible.CheckBox
                                            Accessible.name: modelData.label
                                            Accessible.checkable: true
                                            Accessible.checked: shownOn
                                            Accessible.onToggleAction: trigSwitch.flip()
                                            Accessible.onPressAction: trigSwitch.flip()
                                            Keys.onPressed: (event) => {
                                                if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                                    event.accepted = true
                                                    if (!event.isAutoRepeat)
                                                        trigSwitch.flip()
                                                }
                                            }

                                            Behavior on color { ColorAnimation { duration: 150 } }
                                            Behavior on border.color { ColorAnimation { duration: 150 } }

                                            Row {
                                                id: trigChipRow
                                                anchors.centerIn: parent
                                                spacing: 5

                                                StrokeIcon {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    width: 13; height: 13
                                                    stroke: 1.9
                                                    path: trigChip.modelData.icon
                                                    color: trigChip.shownOn ? Theme.primary : Theme.surfaceContentVariant
                                                }

                                                Txt {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    role: "caption"
                                                    weight: 600
                                                    text: trigChip.modelData.label
                                                    color: trigChip.shownOn ? Theme.surfaceContent : Theme.surfaceContentVariant
                                                }

                                                Toggle {
                                                    id: trigSwitch
                                                    objectName: "triggerSwitch:" + trigChip.modelData.key
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    // Drawn small at its own size: a scaled one blurs.
                                                    compact: true
                                                    interactive: false
                                                    checked: trigChip.active
                                                    label: trigChip.modelData.label
                                                    onToggled: (on) => trigChip.toggleTrigger(on)
                                                }
                                            }

                                            HoverHandler { cursorShape: Theme.controlCursor }
                                            TapHandler { onTapped: trigSwitch.flip() }
                                        }
                                    }
                                }
                            }

                            // Wayland puts windows where it likes: the pill is dragged there instead.
                            Divider { width: parent.width; visible: islandEdgeRow.visible }

                            // #472: top of the screen, or at the bottom just above the taskbar.
                            ListRow {
                                id: islandEdgeRow
                                // Only the floating pill has a place on the screen.
                                visible: (!Qt.platform.pluginName.startsWith("wayland") || AppController.layerShellSupported) && !page.islandInMenuBar
                                width: parent.width
                                title: qsTr("Island edge")
                                newKey: "island-edge"
                                description: Qt.platform.os === "windows"
                                    ? qsTr("Top of the screen, or the bottom just above the taskbar.")
                                    : Qt.platform.os === "osx"
                                        ? qsTr("Top of the screen, or the bottom just above the Dock.")
                                        : qsTr("Top of the screen, or the bottom just above the panel.")
                                Segmented {
                                    options: [
                                        { value: "top", label: qsTr("Top") },
                                        { value: "bottom", label: qsTr("Bottom") }
                                    ]
                                    value: Preferences.nectarIslandEdge === "bottom" ? "bottom" : "top"
                                    onPicked: (val) => Preferences.nectarIslandEdge = val
                                }
                            }

                            Divider { width: parent.width; visible: islandPositionRow.visible }

                            // #472: so it doesn't sit over another app's own bar.
                            ListRow {
                                id: islandPositionRow
                                visible: (!Qt.platform.pluginName.startsWith("wayland") || AppController.layerShellSupported) && !page.islandInMenuBar
                                width: parent.width
                                title: qsTr("Island position")
                                description: qsTr("Where the pill sits along that edge.")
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

                            Divider { width: parent.width; visible: islandStepAsideRow.visible }

                            // #949: like the Dynamic Island, never in the way. Only
                            // Windows can tell the Island what's under it.
                            ListRow {
                                id: islandStepAsideRow
                                visible: AppController.islandAware()
                                width: parent.width
                                title: qsTr("Keep out of the way")
                                description: qsTr("With a window under it, the pill gets small and clicks go through to the window. Rest the pointer on it to bring it back. Hidden behind full-screen apps, except for calls.")
                                Toggle {
                                    label: qsTr("Keep out of the way")
                                    checked: Preferences.nectarIslandStepAside
                                    onToggled: (on) => Preferences.nectarIslandStepAside = on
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

                            Divider { width: parent.width }

                            // #785: on top of App size, for the Island alone.
                            ListRow {
                                width: parent.width
                                title: qsTr("Island size")
                                newKey: "island-size"
                                description: qsTr("How big the Island is, on top of App size.")
                                Segmented {
                                    options: [
                                        { value: 85, label: qsTr("Small") },
                                        { value: 100, label: qsTr("Normal") },
                                        { value: 125, label: qsTr("Large") }
                                    ]
                                    value: Preferences.nectarIslandSize
                                    onPicked: (val) => Preferences.nectarIslandSize = Number(val)
                                }
                            }

                            Divider { width: parent.width; visible: islandSmallRow.visible }

                            // #1310: the small pill all the time, not only over a window.
                            ListRow {
                                id: islandSmallRow
                                visible: !page.islandInMenuBar
                                width: parent.width
                                title: qsTr("Small pill")
                                newKey: "island-small"
                                description: qsTr("Keep the Island small, without words or buttons. Point at it to open it. Something new shows it whole for a few seconds.")
                                Toggle {
                                    label: qsTr("Small pill")
                                    checked: Preferences.nectarIslandSmall
                                    onToggled: (on) => Preferences.nectarIslandSmall = on
                                }
                            }

                            Divider { width: parent.width; visible: islandPcMediaRow.visible }

                            // #472: Spotify, a browser, any player Windows' media controls know.
                            // Not on a Mac, which doesn't tell other apps what plays yet.
                            ListRow {
                                id: islandPcMediaRow
                                width: parent.width
                                readonly property bool platformExcluded: page.onMac
                                visible: Preferences.nectarIslandMedia && !platformExcluded
                                title: qsTr("This PC's players too")
                                description: qsTr("Also show music and videos playing on this PC. With more than one, a button switches between them.")
                                Toggle {
                                    label: qsTr("This PC's players too")
                                    checked: Preferences.nectarIslandPcMedia
                                    onToggled: (on) => Preferences.nectarIslandPcMedia = on
                                }
                            }
                        }
                    }
                }

                // Quit NectarLink lives at the foot of General rather than
                // pinned under the sidebar categories, so scrolling or
                // clicking near the bottom of the rail cannot quit by mistake.
                Card {
                    id: quitCard
                    width: parent.width
                    padding: 8
                    QuitRow {
                            objectName: "quitFooter"
                        width: parent.width
                    }
                }
            }
            }

            // ================================================================
            // APP: Shortcuts and rules
            // ================================================================
            SettingsSection {
                settingsSection: "shortcuts"
                iconPath: page.category("shortcuts").icon
                title: page.sectionTitle("shortcuts")
                subtitle: page.category("shortcuts").subtitle
                groupLabel: page.groupLabelFor("shortcuts")
                onePage: page.onePage
                shown: page.sectionShown("shortcuts")
                isNew: page.newSections.indexOf("shortcuts") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("shortcuts")

                SettingsBody {
                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        ListRow {
                            readonly property bool platformExcluded: !page.onMac
                            visible: !platformExcluded
                            width: parent.width
                            title: qsTr("Global shortcuts are unavailable on macOS.")
                        }

                        // Row 1: Command palette | File shelf
                        Item {
                            id: shortcutsPairRow1
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            width: parent.width
                            readonly property bool splitCols: width >= 540
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(paletteShortcutRow.implicitHeight, shelfShortcutRow.implicitHeight)
                                : (paletteShortcutRow.implicitHeight + 1 + shelfShortcutRow.implicitHeight)

                            ListRow {
                                id: paletteShortcutRow
                                // Side by side, the first on the right in a right-to-left language.
                                x: shortcutsPairRow1.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: shortcutsPairRow1.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: shortcutsPairRow1.colWidth
                                iconPath: StrokeIcons.search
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
                                            font.variableAxes: Theme.fieldAxes
                                            font.pixelSize: Theme.textPx(12)
                                            renderType: Theme.textRenderType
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
                                x: shortcutsPairRow1.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: shortcutsPairRow1.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (paletteShortcutRow.implicitHeight + 1)
                                width: shortcutsPairRow1.colWidth
                                iconPath: StrokeIcons.folder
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
                                            font.variableAxes: Theme.fieldAxes
                                            font.pixelSize: Theme.textPx(12)
                                            renderType: Theme.textRenderType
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

                        Divider { width: parent.width; visible: !page.onMac }

                        // Row 2: Take photo | Scan document
                        Item {
                            id: shortcutsPairRow2
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            width: parent.width
                            readonly property bool splitCols: width >= 540
                            readonly property real colWidth: splitCols ? Math.floor((width - 37) / 2) : width
                            implicitHeight: splitCols
                                ? Math.max(photoShortcutRow.implicitHeight, scanShortcutRow.implicitHeight)
                                : (photoShortcutRow.implicitHeight + 1 + scanShortcutRow.implicitHeight)

                            ListRow {
                                id: photoShortcutRow
                                // Side by side, the first on the right in a right-to-left language.
                                x: shortcutsPairRow2.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: shortcutsPairRow2.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: shortcutsPairRow2.colWidth
                                iconPath: StrokeIcons.camera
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
                                            font.variableAxes: Theme.fieldAxes
                                            font.pixelSize: Theme.textPx(12)
                                            renderType: Theme.textRenderType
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
                                x: shortcutsPairRow2.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: shortcutsPairRow2.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (photoShortcutRow.implicitHeight + 1)
                                width: shortcutsPairRow2.colWidth
                                iconPath: Icons.scan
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
                                            font.variableAxes: Theme.fieldAxes
                                            font.pixelSize: Theme.textPx(12)
                                            renderType: Theme.textRenderType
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
                            iconPath: StrokeIcons.lock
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
                                        font.variableAxes: Theme.fieldAxes
                                        font.pixelSize: Theme.textPx(12)
                                        renderType: Theme.textRenderType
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
                                    visible: !page.onMac
                                    text: qsTr("Pause media on ring")
                                    onClicked: Preferences.addAutomationRule("call_ringing", "pause_pc_media", "")
                                }
                            }
                        }
                        Repeater {
                            model: page.automationRuleCount
                            delegate: Column {
                                id: autoRuleDelegate
                                readonly property bool platformExcluded: page.onMac && rule.actionKind === "pause_pc_media"
                                visible: !platformExcluded
                                required property int index
                                readonly property var rule: page.automationRules[index] || ({})
                                width: parent.width
                                Divider { width: parent.width }
                                ListRow {
                                    width: parent.width
                                    iconPath: Icons.bolt
                                    title: page.formatTrigger(autoRuleDelegate.rule.trigger) + " → " + page.formatAction(autoRuleDelegate.rule.actionKind)
                                    description: autoRuleDelegate.rule.actionArg && autoRuleDelegate.rule.actionArg.length > 0
                                        ? autoRuleDelegate.rule.actionArg
                                        : ""
                                    Row {
                                        spacing: 8
                                        Button {
                                            anchors.verticalCenter: parent.verticalCenter
                                            variant: "text"
                                            size: "sm"
                                            iconPath: Icons.trash
                                            text: qsTr("Remove")
                                            onClicked: Preferences.removeAutomationRule(autoRuleDelegate.rule.id)
                                        }
                                        Toggle {
                                            objectName: "automationRuleToggle:" + autoRuleDelegate.rule.id
                                            anchors.verticalCenter: parent.verticalCenter
                                            label: autoRuleDelegate.rule.trigger
                                            checked: Boolean(autoRuleDelegate.rule.enabled)
                                            onToggled: (on) => Preferences.setAutomationRuleEnabled(autoRuleDelegate.rule.id, on)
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
            // APP: AI agents
            // ================================================================
            SettingsSection {
                settingsSection: "agents"
                iconPath: page.category("agents").icon
                title: page.sectionTitle("agents")
                subtitle: page.category("agents").subtitle
                groupLabel: page.groupLabelFor("agents")
                onePage: page.onePage
                shown: page.sectionShown("agents")
                isNew: page.newSections.indexOf("agents") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("agents")

                AgentsSection {
                    width: parent.width
                }
            }

            // ================================================================
            // APP: Storage and privacy
            // ================================================================
            SettingsSection {
                settingsSection: "storage"
                iconPath: page.category("storage").icon
                title: page.sectionTitle("storage")
                subtitle: page.category("storage").subtitle
                groupLabel: page.groupLabelFor("storage")
                onePage: page.onePage
                shown: page.sectionShown("storage")
                isNew: page.newSections.indexOf("storage") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("storage")

                Card {
                    width: parent.width
                    Column {
                        width: parent.width

                        ListRow {
                            width: parent.width
                            visible: Preferences.hideFromScreenCaptureSupported
                            iconPath: StrokeIcons.eyeOff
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
                            iconPath: StrokeIcons.shield
                            title: qsTr("Send a daily count")
                            newKey: "daily-count"
                            description: qsTr("Once a day: the app's version, the platform and model, how often each feature worked or failed, and a random ID made only for counting installs. Nothing personal.")
                            Toggle {
                                label: qsTr("Send a daily count")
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
                                // Side by side, the first on the right in a right-to-left language.
                                x: historyPairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: historyPairRow.splitCols ? Math.round((parent.height - height) / 2) : 0
                                width: historyPairRow.colWidth
                                iconPath: StrokeIcons.clipboard
                                title: qsTr("Clipboard history")
                                description: {
                                    const count = Number(page.retentionSummary.clipboardItems || 0)
                                    const size = page.formatRetentionBytes(page.retentionSummary.clipboardBytes)
                                    const seconds = Number(page.clipboardPolicy.seconds)
                                    if (seconds === 0)
                                        return qsTr("%1 clips · %2 · kept until deleted").arg(count).arg(size)
                                    const kept = seconds === 3600 ? qsTr("kept 1 hour")
                                        : seconds === 86400 ? qsTr("kept 1 day")
                                        : seconds === 2592000 ? qsTr("kept 30 days")
                                        : seconds > 0 && seconds !== 604800 ? qsTr("kept %1 days").arg(Math.max(1, Math.round(seconds / 86400)))
                                        : qsTr("kept 7 days")
                                    return qsTr("%1 clips · %2 · %3").arg(count).arg(size).arg(kept)
                                }
                                Row {
                                    spacing: 8
                                    Button {
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: Number(page.retentionSummary.clipboardItems || 0) > 0
                                        variant: "text"
                                        size: "sm"
                                        text: qsTr("Clear")
                                        onClicked: clearOneSheet.load().ask(
                                            qsTr("Clear clipboard history?"),
                                            qsTr("Deletes the clips kept on this PC. Pinned clips and what's on the clipboard now stay."),
                                            () => {
                                                AppController.clearUnpinnedClipboardHistory()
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
                                x: historyPairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: historyPairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (clipHistRow.implicitHeight + 1)
                                width: historyPairRow.colWidth
                                iconPath: StrokeIcons.bell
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
                                        onClicked: clearOneSheet.load().ask(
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
                            iconPath: StrokeIcons.history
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
                            iconPath: StrokeIcons.history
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
                                    onClicked: clearOneSheet.load().ask(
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
                        // Chat notes' own age limit (#1195).
                        ListRow {
                            width: parent.width
                            objectName: "chatRetention"
                            iconPath: StrokeIcons.messages
                            title: qsTr("Delete chat notes after")
                            description: qsTr("Notes in chats on this PC. The Timeline's limit still applies, and your other devices keep their copies.")
                            Segmented {
                                options: [
                                    { value: "0", label: qsTr("Off") },
                                    { value: "1", label: qsTr("1 day") },
                                    { value: "7", label: qsTr("1 week") },
                                    { value: "30", label: qsTr("30 days") }
                                ]
                                value: String(Preferences.chatRetentionDays)
                                onPicked: (days) => page.pickChatRetention(days)
                            }
                        }
                        Divider { width: parent.width }
                        // 3. Cached messages & conversations
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.messages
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
                                // Side by side, the first on the right in a right-to-left language.
                                x: cachePairRow.splitCols && LayoutMirroring.enabled ? (parent.width - width) : 0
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
                                x: cachePairRow.splitCols && !LayoutMirroring.enabled ? (parent.width - width) : 0
                                y: cachePairRow.splitCols
                                    ? Math.round((parent.height - height) / 2)
                                    : (photoCacheRow.implicitHeight + 1)
                                width: cachePairRow.colWidth
                                iconPath: StrokeIcons.send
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
                                    onClicked: clearOneSheet.load().ask(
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
                            iconPath: StrokeIcons.trash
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
            // APP: Connection
            // ================================================================
            SettingsSection {
                settingsSection: "connection"
                iconPath: page.category("connection").icon
                title: page.sectionTitle("connection")
                subtitle: page.category("connection").subtitle
                groupLabel: page.groupLabelFor("connection")
                onePage: page.onePage
                shown: page.sectionShown("connection")
                isNew: page.newSections.indexOf("connection") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("connection")

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.wifi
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
                            iconPath: StrokeIcons.signal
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
                            iconPath: StrokeIcons.usb
                            title: qsTr("Use USB debugging")
                            newKey: "usb-debugging"
                            description: Preferences.usbDebugging !== Preferences.usbDebuggingAtStart()
                                ? qsTr("Applies when NectarLink restarts.")
                                : Preferences.usbDebugging
                                    ? qsTr("Connect, pair, install the app and start Elevated over a USB cable. Your phone asks once to allow USB debugging. Elevated also starts without a cable over Wireless debugging on the phone.")
                                    : qsTr("Off: NectarLink never asks a phone on a cable for USB debugging. Wi-Fi works as usual, and Elevated can still start over Wireless debugging on the phone.")
                            Toggle {
                                label: qsTr("Use USB debugging")
                                checked: Preferences.usbDebugging
                                onToggled: function(v) { Preferences.usbDebugging = v }
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os !== "osx" }
                        // #313: a phone paired over Bluetooth stays reachable without Wi-Fi or data.
                        // One switch: turning it on turns Bluetooth on too, and the line under it
                        // says where the link stands, with the button that fixes what's missing.
                        ListRow {
                            id: bluetoothLinkRow
                            objectName: "bluetoothLinkRow"
                            readonly property string status: Preferences.bluetoothLink ? AppController.bluetoothLinkStatus : "off"
                            readonly property bool canFix: status === "bt_off" || status === "not_paired"
                            width: parent.width
                            readonly property bool platformExcluded: page.onMac
                            visible: !platformExcluded
                            iconPath: StrokeIcons.bluetooth
                            title: qsTr("Bluetooth when there's no network")
                            newKey: "bluetooth-link"
                            description: qsTr("A phone paired with this PC in Bluetooth settings stays connected without Wi-Fi or data, for notifications, texts, calls and the clipboard. Turn it on in the phone's Settings too.")
                            reason: status === "no_adapter" ? qsTr("This PC has no Bluetooth")
                                : status === "bt_off" ? qsTr("Bluetooth is off on this PC")
                                : status === "not_paired" ? qsTr("No phone is paired with this PC yet. Select Pair over Bluetooth and add your phone. On the phone, keep Bluetooth settings open so the PC can find it.")
                                : status === "ready" ? qsTr("Ready for when there's no network")
                                : status === "waiting" ? qsTr("Waiting for the phone")
                                : status === "connected" ? qsTr("Connected over Bluetooth")
                                : ""
                            reasonMuted: status === "ready" || status === "waiting" || status === "connected"
                            Row {
                                spacing: 8
                                Button {
                                    objectName: "bluetoothLinkFix"
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: bluetoothLinkRow.canFix
                                    variant: "tonal"
                                    size: "sm"
                                    text: bluetoothLinkRow.status === "bt_off" ? qsTr("Turn on Bluetooth") : qsTr("Pair over Bluetooth")
                                    onClicked: {
                                        if (bluetoothLinkRow.status === "bt_off")
                                            AppController.turnOnBluetoothLink()
                                        else
                                            AppController.pairOverBluetooth()
                                    }
                                }
                                Toggle {
                                    objectName: "bluetoothLinkToggle"
                                    anchors.verticalCenter: parent.verticalCenter
                                    label: qsTr("Bluetooth when there's no network")
                                    checked: Preferences.bluetoothLink
                                    onToggled: function(v) {
                                        Preferences.bluetoothLink = v
                                        if (v)
                                            AppController.turnOnBluetoothLink()
                                    }
                                }
                                // Back from Bluetooth settings: the phone may be paired now.
                                Connections {
                                    target: Qt.application
                                    enabled: Preferences.bluetoothLink && bluetoothLinkRow.visible
                                    function onStateChanged() {
                                        if (Qt.application.state === Qt.ApplicationActive)
                                            AppController.recheckBluetoothLink()
                                    }
                                }
                            }
                        }
                        Divider { width: parent.width; visible: Qt.platform.os === "linux" }
                        ListRow {
                            width: parent.width
                            readonly property bool platformExcluded: Qt.platform.os !== "linux"
                            visible: !platformExcluded
                            iconPath: StrokeIcons.wifi
                            title: qsTr("Network interface")
                            description: qsTr("Local connections switch after a restart. Relays switch right away if the app started with an interface selected.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: Preferences.networkInterface || qsTr("System default")
                                onClicked: {
                                    const sheet = networkInterfaceSheet.load()
                                    sheet.options = JSON.parse(AppController.networkInterfaces())
                                    sheet.failed = false
                                    sheet.open()
                                }
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.globe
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
                            iconPath: StrokeIcons.terminal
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
                                        objectName: "localApiPortEdit"
                                        anchors.fill: parent
                                        anchors.leftMargin: 8
                                        anchors.rightMargin: 8
                                        verticalAlignment: TextInput.AlignVCenter
                                        horizontalAlignment: TextInput.AlignHCenter
                                        color: Theme.surfaceContent
                                        selectionColor: Theme.primaryContainer
                                        selectedTextColor: Theme.primaryContainerContent
                                        font.family: Theme.fontMono
                                        font.pixelSize: Theme.textPx(12)
                                        renderType: Theme.textRenderType
                                        Accessible.name: qsTr("Local automation API port")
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
                            iconPath: StrokeIcons.bell
                            title: qsTr("Notifications and messages")
                            newKey: "api-notifications"
                            description: qsTr("Tools using the API can also read your phones' notifications, conversations, call history and photos. Apps you hide stay hidden.")
                            Toggle {
                                label: qsTr("Notifications and messages")
                                checked: Preferences.localApiPrivate
                                onToggled: (on) => Preferences.localApiPrivate = on
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.terminal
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
                            iconPath: StrokeIcons.code
                            title: qsTr("View the log")
                            description: qsTr("The end of this app's log, as it goes. Pick a word to show only the lines with it, such as usb.")
                            Button {
                                variant: "outline"
                                size: "sm"
                                text: qsTr("View")
                                onClicked: logSheet.load().show()
                            }
                        }
                    }
                }
            }

            // ================================================================
            // APP: Updates (#558)
            // ================================================================
            SettingsSection {
                settingsSection: "updates"
                iconPath: page.category("updates").icon
                title: page.sectionTitle("updates")
                subtitle: page.category("updates").subtitle
                groupLabel: page.groupLabelFor("updates")
                onePage: page.onePage
                shown: page.sectionShown("updates")
                isNew: page.newSections.indexOf("updates") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("updates")

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.download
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
                            iconPath: StrokeIcons.whatsNew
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
                                         ? qsTr("Looks for a new build every hour, and tells your phone.")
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
                            iconPath: StrokeIcons.moon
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
                            iconPath: StrokeIcons.download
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
            // APP: Help and about, with Report a problem first
            // ================================================================
            SettingsSection {
                settingsSection: "help"
                iconPath: page.category("help").icon
                title: page.sectionTitle("help")
                subtitle: page.category("help").subtitle
                groupLabel: page.groupLabelFor("help")
                onePage: page.onePage
                shown: page.sectionShown("help")
                isNew: page.newSections.indexOf("help") >= 0
                prefetch: page.buildRest
                onToggled: page.toggleSection("help")

                SettingsBody {
                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.warning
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
                            iconPath: StrokeIcons.messages
                            title: qsTr("Your reports")
                            description: qsTr("The reports you sent, the answers to them, and a place to reply without a GitHub account.")
                            Button {
                                variant: "tonal"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: Report.openConversations("")
                            }
                        }
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.compass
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
                        Divider { width: parent.width }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.desktop
                            title: qsTr("NectarLink %1").arg(AppController.version)
                            description: qsTr("This PC: %1").arg(AppController.deviceName)
                            Button {
                                variant: "outline"
                                size: "sm"
                                iconPath: Icons.folder
                                text: qsTr("Open logs")
                                onClicked: Qt.openUrlExternally(AppController.logsUrl())
                            }
                        }
                    }
                }

                Card {
                    width: parent.width
                    Column {
                        width: parent.width
                        Txt { text: qsTr("Community"); role: "label"; muted: true; bottomPadding: 4 }
                        ListRow {
                            width: parent.width
                            iconPath: StrokeIcons.brandDiscord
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
                            iconPath: StrokeIcons.brandX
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
                            iconPath: StrokeIcons.brandGitHub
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
                            iconPath: StrokeIcons.heart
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

    // ---- What a device card adds in some features ----

    // Screen: the phone's screen off while mirroring.
    Component {
        id: screenExtra
        Column {
            id: deviceCard
            readonly property string deviceId: parent ? parent.deviceId : ""
            readonly property bool isPc: parent ? parent.role === "pc" : false
            width: parent ? parent.width : 0
            Divider { width: parent.width }
            ListRow {
                width: parent.width
                visible: !deviceCard.isPc
                iconPath: StrokeIcons.screenOff
                title: qsTr("Keep phone screen off")
                description: qsTr("Mirroring and app windows start with this phone's screen off. Needs Elevated.")
                Toggle {
                    label: qsTr("Keep phone screen off")
                    checked: JSON.parse(Mirror.keepScreenOffPhones || "[]").indexOf(deviceCard.deviceId) >= 0
                    onToggled: (on) => Mirror.setKeepScreenOff(deviceCard.deviceId, on)
                }
            }
        }
    }

    // Control: the device beside this PC's screen (#107, D432).
    Component {
        id: controlExtra
        Column {
            id: deviceCard
            readonly property string deviceId: parent ? parent.deviceId : ""
            readonly property bool isPc: parent ? parent.role === "pc" : false
            readonly property string deviceName: parent ? parent.deviceName : ""
            readonly property bool isBeside: Preferences.phoneBeside === deviceCard.deviceId
            readonly property bool peerCanTakePointer: {
                void settingsLogic.revision
                return !deviceCard.isPc || deviceCard.isBeside || AppController.peerTakesPointer(deviceCard.deviceId)
            }
            readonly property var besideAll: {
                try { return JSON.parse(Preferences.besideOptions || "{}") } catch (e) { return {} }
            }
            readonly property var besideOpts: besideAll[deviceCard.deviceId] || {}
            readonly property string besideZonePosition: {
                const pos = String(besideOpts.zonePosition || "whole")
                return (pos === "top" || pos === "middle" || pos === "bottom") ? pos : "whole"
            }
            readonly property int besideZoneHeight: {
                const h = Number(besideOpts.zoneHeight)
                return (h === 15 || h === 25 || h === 50 || h === 75) ? h : 50
            }
            readonly property int besideDwellMs: {
                const raw = besideOpts.dwellMs
                if (raw === undefined || raw === null)
                    return 200
                const n = Math.round(Number(raw) / 100) * 100
                return isFinite(n) ? Math.max(0, Math.min(2000, n)) : 200
            }
            readonly property bool besideDragToScroll: Boolean(besideOpts.dragToScroll)
            function saveBeside(patch) {
                const next = Object.assign({
                    zonePosition: deviceCard.besideZonePosition,
                    zoneHeight: deviceCard.besideZoneHeight,
                    dwellMs: deviceCard.besideDwellMs,
                    dragToScroll: deviceCard.besideDragToScroll
                }, deviceCard.besideOpts, patch)
                Preferences.saveBesideOption(deviceCard.deviceId, JSON.stringify(next))
            }
            width: parent ? parent.width : 0
            // A HarmonyOS phone controlled through Huawei's HDC tool (#541):
            // shown only for phones that can't take this PC's input themselves.
            HdcControl {
                width: parent.width
                deviceId: deviceCard.deviceId
                deviceName: deviceCard.deviceName
            }
            Divider { width: parent.width; visible: Qt.platform.os === "windows" && deviceCard.peerCanTakePointer }
            // The phone beside the PC: the mouse goes over the edge of the screen to it (#107).
            // Another PC too: its mouse and keyboard, over that edge (D432).
            ListRow {
                objectName: "besideThisPcRow"
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.peerCanTakePointer
                iconPath: StrokeIcons.desktop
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
                    value: deviceCard.isBeside ? Preferences.phoneBesideSide : ""
                    onPicked: (side) => {
                        if (side === "") {
                            if (deviceCard.isBeside)
                                Preferences.phoneBeside = ""
                            return
                        }
                        Preferences.phoneBesideSide = side
                        Preferences.phoneBeside = deviceCard.deviceId
                        Preferences.previewBesideZone()
                    }
                }
            }
            // Configurable crossing zone along the edge facing the device (#1462).
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.isBeside
                title: qsTr("Crossing zone")
                description: qsTr("Which part of the screen edge sends the mouse over.")
                Segmented {
                    objectName: "besideZonePosition"
                    options: [
                        { value: "whole", label: qsTr("Whole") },
                        { value: "top", label: qsTr("Top") },
                        { value: "middle", label: qsTr("Middle") },
                        { value: "bottom", label: qsTr("Bottom") }
                    ]
                    value: deviceCard.besideZonePosition
                    onPicked: (pos) => {
                        deviceCard.saveBeside({ zonePosition: pos })
                        Preferences.previewBesideZone()
                    }
                }
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.isBeside && deviceCard.besideZonePosition !== "whole"
                title: qsTr("Zone height")
                Segmented {
                    objectName: "besideZoneHeight"
                    options: [15, 25, 50, 75].map(n => ({ value: String(n), label: qsTr("%1%").arg(n) }))
                    value: String(deviceCard.besideZoneHeight)
                    onPicked: (height) => {
                        deviceCard.saveBeside({ zoneHeight: Number(height) })
                        Preferences.previewBesideZone()
                    }
                }
            }
            // How long to push against the edge before the mouse crosses over (#1411).
            Divider {
                width: parent.width
                visible: Qt.platform.os === "windows" && deviceCard.isBeside
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.history
                title: qsTr("Edge delay")
                description: deviceCard.besideDwellMs === 0
                    ? qsTr("Instant (requires a deliberate move into the edge)")
                    : qsTr("Push against the edge for %1 s before moving over.").arg((deviceCard.besideDwellMs / 1000).toFixed(1))
                ValueSlider {
                    objectName: "besideDwellSlider"
                    width: 200
                    from: 0
                    to: 2000
                    step: 100
                    value: deviceCard.besideDwellMs
                    label: qsTr("Edge delay")
                    valueText: deviceCard.besideDwellMs === 0
                        ? qsTr("Instant")
                        : qsTr("%1 s").arg((deviceCard.besideDwellMs / 1000).toFixed(1))
                    onMoved: (v) => deviceCard.saveBeside({ dwellMs: v })
                }
            }
            // Left-button drag scrolls like a finger swipe on the phone's screen (#1070).
            Divider {
                width: parent.width
                visible: Qt.platform.os === "windows" && deviceCard.isBeside && !deviceCard.isPc
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.isBeside && !deviceCard.isPc
                iconPath: StrokeIcons.settingsPointer
                title: qsTr("Drag with left button to scroll")
                description: qsTr("Hold the left button and drag on the phone to scroll like a finger swipe instead of dragging with the mouse.")
                Toggle {
                    objectName: "besideDragToScrollToggle"
                    label: qsTr("Drag with left button to scroll")
                    checked: deviceCard.besideDragToScroll
                    onToggled: (on) => deviceCard.saveBeside({ dragToScroll: on })
                }
            }
            // The PC's cursor out of sight while the mouse is over there (#1329).
            Divider {
                width: parent.width
                visible: Qt.platform.os === "windows" && deviceCard.isBeside
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: Qt.platform.os !== "windows"
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.eyeOff
                title: deviceCard.isPc
                    ? qsTr("Hide this PC's pointer while it's on that PC")
                    : qsTr("Hide the PC pointer while it's on the phone")
                description: qsTr("It comes back at the edge you return from, at the same height.")
                Toggle {
                    label: deviceCard.isPc
                        ? qsTr("Hide this PC's pointer while it's on that PC")
                        : qsTr("Hide the PC pointer while it's on the phone")
                    checked: Preferences.hideCursorOnPhone
                    onToggled: (on) => Preferences.hideCursorOnPhone = on
                }
            }
        }
    }

    // Lock, unlock and wake: unlocking this PC with the phone, and its setup (#36).
    Component {
        id: lockExtra
        UnlockExtra {
            logic: settingsLogic
            unlockDescription: page.unlockDescription
        }
    }

    // After the update that brought One page (#813): asked once, calmly.
    Timer {
        id: offerDelay
        interval: 700
        onTriggered: {
            if (page.active && Preferences.settingsLayoutOffer && !(layoutOffer.item && layoutOffer.item.opened))
                layoutOffer.open()
        }
    }
    OnDemand {
        id: layoutOffer
        Sheet {
            id: sheet
        cardWidth: 420
        onDismissed: Preferences.answerSettingsLayoutOffer(false)
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                text: qsTr("Try Settings on one page?")
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Every section on one page, each opening where it is. You can switch back any time in Appearance.")
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Not now")
                    onClicked: {
                        Preferences.answerSettingsLayoutOffer(false)
                            sheet.close()
                    }
                }
                Button {
                    text: qsTr("Try")
                    onClicked: {
                        Preferences.answerSettingsLayoutOffer(true)
                            sheet.close()
                            Qt.callLater(() => page.showSection("appearance", page.findRow("appearance", "settings-layout")))
                        }
                    }
                }
            }
        }
    }

    // Synced folders: which phone folder, where on this PC, and which way.
    OnDemand {
        id: folderSyncSheet
        objectName: "folderSyncSheet"
        Sheet {
            id: sheet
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
        property string ignorePatternsText: ""
        property bool includeDotfiles: false
        readonly property string ignoreError: ignorePatternsText.trim().length > 0
            ? Preferences.validateIgnorePatterns(ignorePatternsText)
            : ""
        readonly property var ignorePresets: [
            { id: "build", label: qsTr("Build output"), patterns: ["build/", "dist/", "out/", "target/", "node_modules/", "__pycache__/"] },
            { id: "temp", label: qsTr("Temp and caches"), patterns: ["*.tmp", "*.temp", "*.bak", "*.swp", "*.cache", "*.log"] },
            { id: "os", label: qsTr("OS junk"), patterns: ["Thumbs.db", "desktop.ini", ".DS_Store", "._*"] },
            { id: "vcs", label: qsTr("Version control"), patterns: [".git/", ".svn/", ".hg/"] }
        ]
        function ignoreLines() {
            return ignorePatternsText.split(/\r?\n/).map(l => l.trim()).filter(l => l.length > 0)
        }
        function hasPreset(patterns) {
            const existing = ignoreLines()
            return patterns.every(p => existing.indexOf(p) >= 0)
        }
        function togglePreset(patterns) {
            const lines = ignorePatternsText.split(/\r?\n/).map(l => l.replace(/\r$/, ""))
            if (hasPreset(patterns)) {
                const kept = lines.filter(l => patterns.indexOf(l.trim()) < 0 && l.trim().length > 0)
                setIgnorePatternsText(kept.join("\n"))
            } else {
                const existing = ignoreLines()
                const base = lines.filter(l => l.trim().length > 0)
                for (const p of patterns) {
                    if (existing.indexOf(p) < 0) base.push(p)
                }
                setIgnorePatternsText(base.join("\n"))
            }
        }
        function setIgnorePatternsText(text) {
            ignorePatternsText = text
            if (ignorePatternsInput.text !== text)
                ignorePatternsInput.text = text
        }
        readonly property var common: ["DCIM/Camera", "Pictures/Screenshots", "Download", "Documents", "Music", "Movies", "Recordings"]
        // The chips: the common folders, then any other picked (browsed to,
        // or the rule's own when editing), so each picked folder shows.
        readonly property var chips: common.concat(picked.filter(f => common.indexOf(f) < 0))
        // The phone's folders are browsed in the sheet (#1358).
        property bool browsing: false
        readonly property bool canBrowse: AppController.capsRevision >= 0 && phoneId.length > 0
            && AppController.featureState(phoneId, "files.browse_phone").state === "available"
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
            && ignoreError.length === 0
        cardWidth: 480

        function openFor(id) {
            stopBrowsing()
            phoneId = id
            editId = ""
            mode = "one_way_phone_to_pc"
            removeDeleted = false
            setIgnorePatternsText("")
            includeDotfiles = false
            pcBase = ""
            keepNames = true
            picked = ["DCIM/Camera"]
            typed = ""
            phoneFolderInput.text = ""
            open()
        }
        function openToEdit(rule) {
            stopBrowsing()
            phoneId = rule.phoneId
            editId = rule.id
            mode = rule.mode
            removeDeleted = Boolean(rule.removeDeleted)
            setIgnorePatternsText((rule.ignorePatterns || []).join("\n"))
            includeDotfiles = Boolean(rule.includeDotfiles)
            picked = [rule.phoneFolder]
            typed = ""
            phoneFolderInput.text = ""
            // Kept as it is: the chosen folder, exactly.
            pcBase = rule.pcFolder
            keepNames = false
            open()
        }
        function startBrowsing() {
            browsing = true
            phoneFolderBrowser.start()
        }
        function stopBrowsing() {
            if (!browsing) return
            browsing = false
            phoneFolderBrowser.stop()
        }
        onOpenedChanged: if (!opened) stopBrowsing()
        // A folder picked in the phone's folders: added to the ones picked,
        // or in place of the rule's folder when editing.
        function choosePhoneFolder(path) {
            const folder = tidy(path)
            if (!folderOk(folder)) return
            if (editId.length > 0) {
                picked = [folder]
                typed = ""
                phoneFolderInput.text = ""
                stopBrowsing()
            } else if (picked.indexOf(folder) < 0) {
                picked = picked.concat([folder])
            }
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
                    text: sheet.editId.length > 0 ? qsTr("Edit synced folder") : qsTr("Sync folders")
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
                        model: sheet.chips
                    delegate: Chip {
                        required property string modelData
                        text: modelData
                        interactive: true
                            selected: sheet.picked.indexOf(modelData) >= 0
                            onClicked: sheet.togglePhoneFolder(modelData)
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
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    selectByMouse: true
                    clip: true
                    Accessible.role: Accessible.EditableText
                    Accessible.name: qsTr("Another folder on the phone")
                    onTextEdited: {
                            sheet.typed = text
                        // Editing has one folder: what's typed replaces the chip.
                            if (sheet.editId.length > 0 && text.trim().length > 0)
                                sheet.picked = []
                    }
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(phoneFolderInput)
                        role: "body"
                        muted: true
                        text: qsTr("Another folder, like WhatsApp/Media")
                    }
                }
            }
            Button {
                objectName: "folderSyncBrowse"
                visible: sheet.canBrowse
                variant: "text"
                size: "sm"
                iconPath: Icons.folder
                text: sheet.browsing ? qsTr("Hide the phone's folders") : qsTr("Browse the phone's folders")
                onClicked: sheet.browsing ? sheet.stopBrowsing() : sheet.startBrowsing()
            }
            PhoneFolderBrowser {
                id: phoneFolderBrowser
                objectName: "folderSyncPhoneBrowser"
                width: parent.width
                height: implicitHeight
                visible: sheet.browsing && sheet.canBrowse
                deviceId: sheet.phoneId
                picked: sheet.phoneFolders
                onChosen: (path) => sheet.choosePhoneFolder(path)
            }

            Txt { text: qsTr("Folder on this PC"); role: "label" }
            Row {
                width: parent.width
                spacing: 8
                Txt {
                    width: parent.width - choosePcFolder.width - 8
                    anchors.verticalCenter: parent.verticalCenter
                        text: sheet.pcBase.length > 0 ? sheet.pcBase : qsTr("A folder of its own for each, in Pictures, Music, Videos or Documents")
                    elide: Text.ElideMiddle
                        wrapMode: sheet.pcBase.length > 0 ? Text.NoWrap : Text.WordWrap
                    role: "body"
                        muted: sheet.pcBase.length === 0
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
                    visible: sheet.pcBase.length > 0
                title: qsTr("Keep each folder's name")
                description: qsTr("Each phone folder goes into a folder of its own name in the one you chose, instead of straight into it.")
                Toggle {
                    label: qsTr("Keep each folder's name")
                        checked: sheet.keepNames
                        onToggled: (on) => sheet.keepNames = on
                }
            }
            // Where each goes, when there's more than one or a name is added.
            Column {
                width: parent.width
                spacing: 2
                    visible: sheet.phoneFolders.length > 1
                        || (sheet.pcBase.length > 0 && sheet.keepNames)
                Repeater {
                        model: sheet.phoneFolders
                    delegate: Txt {
                        required property string modelData
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideMiddle
                            text: modelData + "  →  " + sheet.pcFolderFor(modelData)
                    }
                }
            }

            Segmented {
                options: [
                    { value: "one_way_phone_to_pc", label: qsTr("Phone to PC") },
                    { value: "one_way_pc_to_phone", label: qsTr("PC to phone") },
                    { value: "two_way", label: qsTr("Both ways") }
                ]
                    value: sheet.mode
                    onPicked: (v) => sheet.mode = v
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                    text: sheet.mode === "one_way_pc_to_phone"
                    ? qsTr("New and changed files on the PC are copied to the phone. Nothing on the phone comes to the PC, and nothing is deleted.")
                        : sheet.mode === "two_way"
                    ? qsTr("Changes on either side are copied to the other. When a file changed on both, both versions are kept.")
                    : qsTr("New and changed files on the phone are copied to the PC. Nothing on the PC goes to the phone.")
            }

            ListRow {
                width: parent.width
                    visible: sheet.mode !== "one_way_pc_to_phone"
                    title: sheet.mode === "two_way" ? qsTr("Also remove deleted files") : qsTr("Also remove from the PC")
                    description: sheet.mode === "two_way"
                    ? qsTr("A synced file you delete on one side leaves the other. On the PC it goes to the Recycle Bin. On the phone, photos and videos go to its trash where Android has one, and other files are gone for good.")
                    : qsTr("A synced file you delete on the phone goes to the PC's Recycle Bin.")
                Toggle {
                        label: sheet.mode === "two_way" ? qsTr("Also remove deleted files") : qsTr("Also remove from the PC")
                        checked: sheet.removeDeleted
                        onToggled: (on) => sheet.removeDeleted = on
                }
            }

            Txt { text: qsTr("Ignore patterns"); role: "label" }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "caption"
                muted: true
                text: qsTr("One gitignore-style pattern per line, relative to this folder (e.g. build/, *.tmp, !keep.me). Ignored files stop syncing and are never deleted.")
            }
            Flow {
                width: parent.width
                spacing: 6
                Repeater {
                    model: sheet.ignorePresets
                    delegate: Chip {
                        required property var modelData
                        objectName: "folderSyncPreset:" + modelData.id
                        text: modelData.label
                        interactive: true
                        selected: sheet.hasPreset(modelData.patterns)
                        onClicked: sheet.togglePreset(modelData.patterns)
                    }
                }
            }
            Rectangle {
                width: parent.width
                height: 96
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: ignorePatternsInput.activeFocus || sheet.ignoreError.length > 0 ? 2 : 1
                border.color: sheet.ignoreError.length > 0 ? Theme.error
                    : ignorePatternsInput.activeFocus ? Theme.primary : Theme.outlineVariant
                Flickable {
                    id: ignoreFlick
                    anchors.fill: parent
                    anchors.margins: 8
                    contentWidth: width
                    contentHeight: Math.max(height, ignorePatternsInput.implicitHeight)
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollRail { flick: ignoreFlick; parent: ignoreFlick }
                    TextEdit {
                        id: ignorePatternsInput
                        objectName: "folderSyncIgnoreInput"
                        width: ignoreFlick.width
                        height: Math.max(ignoreFlick.height, implicitHeight)
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        font.family: Theme.fontMono
                        font.pixelSize: Theme.textPx(13)
                        renderType: Theme.textRenderType
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.Wrap
                        selectByMouse: true
                        activeFocusOnTab: true
                        Accessible.role: Accessible.EditableText
                        Accessible.name: qsTr("Ignore patterns")
                        onTextChanged: if (sheet.ignorePatternsText !== text) sheet.ignorePatternsText = text
                        Txt {
                            anchors.top: parent.top
                            anchors.left: parent.left
                            anchors.right: parent.right
                            visible: Theme.hintShown(ignorePatternsInput)
                            role: "body"
                            muted: true
                            text: "build/\n*.tmp\n!.env"
                        }
                    }
                }
            }
            Txt {
                objectName: "folderSyncIgnoreError"
                width: parent.width
                visible: sheet.ignoreError.length > 0
                wrapMode: Text.WordWrap
                role: "caption"
                color: Theme.error
                text: sheet.ignoreError
            }

            ListRow {
                width: parent.width
                title: qsTr("Include dotfiles")
                description: qsTr("Sync files and folders whose names start with a dot, such as .env or .config. When off, you can still include specific dotfiles with ! patterns above (e.g. !.env).")
                Toggle {
                    objectName: "folderSyncIncludeDotfiles"
                    label: qsTr("Include dotfiles")
                    checked: sheet.includeDotfiles
                    onToggled: (on) => sheet.includeDotfiles = on
                }
            }

            Row {
                anchors.right: parent.right
                spacing: 10
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                        objectName: "folderSyncSave"
                        text: sheet.editId.length > 0 ? qsTr("Save")
                            : sheet.phoneFolders.length > 1 ? qsTr("Add %1 folders").arg(sheet.phoneFolders.length)
                        : qsTr("Add")
                        enabled: sheet.ready
                    onClicked: {
                        if (sheet.editId.length > 0) {
                            const folder = sheet.phoneFolders[0]
                            Preferences.updateFolderSyncRule(sheet.editId, folder, sheet.pcFolderFor(folder),
                                                             sheet.mode, sheet.removeDeleted,
                                                             sheet.ignorePatternsText, sheet.includeDotfiles)
                        } else {
                            for (const folder of sheet.phoneFolders)
                                Preferences.addFolderSyncRule(sheet.phoneId, folder, sheet.pcFolderFor(folder),
                                                              sheet.mode, sheet.removeDeleted,
                                                              sheet.ignorePatternsText, sheet.includeDotfiles)
                        }
                        sheet.close()
                    }
                }
            }
        }
    }
    }

    OnDemand {
        id: networkInterfaceSheet
        Sheet {
            id: sheet
        property var options: []
        property bool failed: false
        cardWidth: 420

        Column {
            width: parent.width
            spacing: 10
            Txt { role: "headline"; text: qsTr("Network interface") }
            Repeater {
                    model: [{ name: "", direct: false }].concat(sheet.options)
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    text: modelData.direct ? qsTr("%1 · Direct (without a VPN)").arg(modelData.name)
                                           : (modelData.name || qsTr("System default"))
                    variant: modelData.name === Preferences.networkInterface ? "tonal" : "text"
                    onClicked: {
                        if (modelData.name === Preferences.networkInterface) {
                                sheet.close()
                            return
                        }
                        const result = AppController.selectRelayInterface(modelData.name)
                        if (result === "failed") {
                                sheet.failed = true
                            return
                        }
                        Preferences.networkInterface = modelData.name
                            sheet.close()
                        if (result === "applied")
                            relaySheet.open()
                    }
                }
            }
            Txt {
                width: parent.width
                wrapMode: Text.Wrap
                    visible: sheet.failed
                text: qsTr("Could not use this network interface.")
            }
                Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
            }
        }
    }

    Loader {
        id: relaySheet
        anchors.fill: parent
        z: 100
        active: false
        function open() {
            active = true
            if (item) item.open()
        }
        sourceComponent: Component { RelaySheet {} }
    }

    TrayActionSheet { id: trayActionSheet }

    OnDemand {
        id: clipboardExcludedAppsSheet
        ClipboardExcludedAppsSheet {}
    }

    OnDemand {
        id: hotspotSheet
        Sheet {
            id: sheet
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
                        ? (sheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Your system keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from your system Wi-Fi list first."))
                        : (sheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Windows keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from Windows' Wi-Fi list first."))
            }
            // A PC can have saved dozens of networks: the list scrolls.
            ListView {
                id: hotspotNetworkList
                width: parent.width
                height: Math.min(contentHeight, 320)
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                spacing: 4
                model: sheet.networks
                // On the list: the Column would place a sibling as a row of its own.
                ScrollRail { flick: hotspotNetworkList; parent: hotspotNetworkList }
                delegate: Button {
                    required property var modelData
                    width: ListView.view.width
                        readonly property bool chosen: sheet.row !== null && sheet.row.network === modelData
                    variant: chosen ? "tonal" : "text"
                    iconPath: chosen ? Icons.check : Icons.wifi
                    text: modelData
                    onClicked: {
                            AppController.setHotspotNetwork(sheet.deviceId, modelData)
                            if (sheet.row !== null)
                                sheet.row.network = modelData
                            sheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                Button {
                    variant: "text"
                    text: qsTr("Don't join")
                        visible: sheet.row !== null && sheet.row.network.length > 0
                    onClicked: {
                            AppController.setHotspotNetwork(sheet.deviceId, "")
                            if (sheet.row !== null)
                                sheet.row.network = ""
                            sheet.close()
                    }
                }
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: languageSheet
        Sheet {
            id: sheet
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
                            sheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    // #733: every installed font with the letters for the app's language,
    // each name drawn in its own font. Listed when it opens, not at start.
    OnDemand {
        id: fontSheet
        Sheet {
            id: sheet
        cardWidth: 440
        property var families: []
        property string query: ""
        readonly property var shown: {
            const q = query.trim().toLocaleLowerCase()
            return q.length === 0 ? families : families.filter((f) => f.toLocaleLowerCase().indexOf(q) >= 0)
        }
        readonly property string languageName: {
            const language = page.languages.find((l) => l.code === Preferences.uiLanguage)
            return language ? language.name : Preferences.uiLanguage
        }

        function show() {
            try {
                families = JSON.parse(Preferences.fontFamilies())
            } catch (e) {
                families = []
            }
            fontSearch.text = ""
            open()
            const current = shown.indexOf(Preferences.fontFamily)
            fontList.currentIndex = current
            fontList.forceLayout()
            if (current >= 0)
                fontList.positionViewAtIndex(current, ListView.Center)
            fontSearch.forceActiveFocus(Qt.OtherFocusReason)
        }
        function pick(family) {
            if (family === undefined || family.length === 0)
                return
            Preferences.fontFamily = family
            close()
        }

        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Font"); role: "headline"; wrapMode: Text.WordWrap }

            Rectangle {
                width: parent.width
                height: 40
                radius: Theme.graphite ? Theme.radiusSm : height / 2
                color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                border.width: fontSearch.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
                border.color: fontSearch.activeFocus ? Theme.primary : Theme.outlineVariant
                StrokeIcon {
                    id: fontSearchIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    width: 18; height: 18
                    path: StrokeIcons.search
                    color: Theme.surfaceContentVariant
                }
                TextInput {
                    id: fontSearch
                    anchors.left: fontSearchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(14)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    clip: true
                    Accessible.name: qsTr("Search fonts")
                    onTextChanged: {
                            sheet.query = text
                            fontList.currentIndex = sheet.shown.length > 0 ? 0 : -1
                        fontList.positionViewAtBeginning()
                    }
                    Keys.onDownPressed: fontList.incrementCurrentIndex()
                    Keys.onUpPressed: fontList.decrementCurrentIndex()
                        Keys.onReturnPressed: sheet.pick(sheet.shown[Math.max(0, fontList.currentIndex)])
                        Keys.onEnterPressed: sheet.pick(sheet.shown[Math.max(0, fontList.currentIndex)])
                    Txt {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        visible: Theme.hintShown(fontSearch)
                        role: "body"
                        muted: true
                        text: qsTr("Search fonts")
                    }
                }
            }

            // Only the rows in view exist, so only their fonts are loaded.
            Item {
                width: parent.width
                height: fontList.height
                    visible: sheet.shown.length > 0
                ListView {
                    id: fontList
                    width: parent.width
                    height: Math.min(360, Math.max(48, contentHeight))
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                        model: sheet.shown
                    currentIndex: -1
                    keyNavigationEnabled: false
                    Accessible.role: Accessible.List
                    Accessible.name: qsTr("Font")
                    delegate: Rectangle {
                        id: fontItem
                        required property string modelData
                        required property int index
                        readonly property bool picked: modelData === Preferences.fontFamily
                        readonly property bool current: ListView.isCurrentItem
                        width: ListView.view.width
                        height: 44
                        radius: Theme.radiusMd
                        color: current || fontHover.hovered ? Theme.surfaceContainerHigh : "transparent"
                        Accessible.role: Accessible.ListItem
                        Accessible.name: modelData
                        Accessible.selected: picked
                            Accessible.onPressAction: sheet.pick(modelData)
                        StrokeIcon {
                            id: fontCheck
                            anchors.left: parent.left
                            anchors.leftMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: 18; height: 18
                            visible: fontItem.picked
                            path: StrokeIcons.check
                            color: Theme.primary
                        }
                        Txt {
                            anchors.left: fontCheck.right
                            anchors.leftMargin: 10
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            role: "body"
                            font.family: fontItem.modelData
                            // Each family upright, as it will be drawn once picked.
                            font.variableAxes: Theme.uprightAxes(weight)
                            text: fontItem.modelData
                        }
                        HoverHandler { id: fontHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: sheet.pick(fontItem.modelData) }
                    }
                }
                ScrollRail { flick: fontList; inset: 2 }
            }
            Txt {
                width: parent.width
                    visible: sheet.families.length > 0 && sheet.shown.length === 0
                role: "body"
                muted: true
                wrapMode: Text.WordWrap
                text: qsTr("No fonts match.")
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                wrapMode: Text.WordWrap
                    text: qsTr("Only fonts with the letters for %1 are listed.").arg(sheet.languageName)
            }
            Row {
                anchors.right: parent.right
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: logSheet
        Sheet {
            id: sheet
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
            // Window is read off the sheet: attached to a Timer, it has no window.
                running: sheet.opened && sheet.visible && sheet.live
                    && sheet.Window.window !== null
                    && sheet.Window.window.visible
                    && sheet.Window.window.visibility !== Window.Hidden
                    && sheet.Window.window.visibility !== Window.Minimized
                onRunningChanged: if (running) sheet.refresh()
                onTriggered: sheet.refresh()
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
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(14)
                        renderType: Theme.textRenderType
                        color: Theme.surfaceContent
                        selectionColor: Theme.primaryContainer
                        selectedTextColor: Theme.primaryContainerContent
                        clip: true
                        Accessible.name: qsTr("Show only lines with")
                            onTextChanged: sheet.refresh()
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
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
                        checked: sheet.live
                        onToggled: (on) => sheet.live = on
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
                // Stays at the end while new lines come in, unless scrolled up,
                // by dragging, the wheel or the scrollbar.
                property bool atEnd: true
                onContentYChanged: atEnd = contentY + height >= contentHeight - 8
                onContentHeightChanged: if (atEnd) contentY = Math.max(0, contentHeight - height)
                // On the view: the Column would place a sibling as a row of its own.
                ScrollRail { flick: logFlick; parent: logFlick }
                TextEdit {
                    id: logText
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.NoWrap
                        text: sheet.text.length > 0 ? sheet.text : qsTr("Nothing logged that matches.")
                    font.family: Theme.fontMono
                    font.pixelSize: Theme.textPx(12)
                    renderType: Theme.textRenderType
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
                        onClicked: AppController.copyText(sheet.text)
                    }
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: callMicSheet
        Sheet {
            id: sheet
            // This PC's microphones, as the Calls section's row lists them.
            readonly property var mics: { try { return JSON.parse(PhoneCall.callMics) } catch (e) { return [] } }
        cardWidth: 440
        Column {
            width: parent.width
            spacing: 12
            Txt { width: parent.width; text: qsTr("Talk on calls through"); role: "headline"; wrapMode: Text.WordWrap }
            Repeater {
                    model: sheet.mics
                delegate: Button {
                    required property var modelData
                    width: parent.width
                    variant: modelData.id === PhoneCall.callMic ? "tonal" : "text"
                    iconPath: modelData.id === PhoneCall.callMic ? Icons.check : Icons.mic
                    text: modelData.name
                    onClicked: {
                        PhoneCall.chooseCallMic(modelData.id)
                            sheet.close()
                    }
                }
            }
            Txt {
                    visible: sheet.mics.length === 0
                width: parent.width
                muted: true
                text: qsTr("No microphone found on this PC.")
                wrapMode: Text.WordWrap
            }
            Row {
                anchors.right: parent.right
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: callAudioTestSheet
        Sheet {
            id: sheet
        cardWidth: 520
        Column {
            width: parent.width
            spacing: 12
            Loader {
                width: parent.width
                    active: sheet.opened || sheet.visible
                sourceComponent: Component {
                    CallAudioTestCard { width: parent ? parent.width : 0 }
                }
            }
            Row {
                anchors.right: parent.right
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: micOutputSheet
        Sheet {
            id: sheet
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
                            sheet.close()
                    }
                }
            }
            Row {
                anchors.right: parent.right
                    Button { variant: "text"; text: qsTr("Close"); onClicked: sheet.close() }
                }
            }
        }
    }

    OnDemand {
        id: unpairSheet
        Sheet {
            id: sheet
        property string deviceId
        property string deviceName
        cardWidth: 400
        Column {
            width: parent.width
            spacing: 16
                Txt { width: parent.width; text: qsTr("Unpair %1?").arg(sheet.deviceName); role: "headline"; wrapMode: Text.WordWrap }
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
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                    text: qsTr("Unpair")
                    onClicked: {
                            AppController.unpair(sheet.deviceId)
                            sheet.close()
                        }
                    }
                }
            }
        }
    }

    // Asks before clearing one kind of history: it can't be brought back.
    OnDemand {
        id: clearOneSheet
        Sheet {
            id: sheet
        cardWidth: 420
        property string title: ""
        property string detail: ""
        property var action: null
        property string confirmText: ""
        // `confirmText` names the button ("Clear" when left out).
        function ask(title, detail, action, confirmText) {
                sheet.title = title
                sheet.detail = detail
                sheet.action = action
                sheet.confirmText = confirmText || ""
            open()
        }
        Column {
            width: parent.width
            spacing: 16
            Txt {
                width: parent.width
                    text: sheet.title
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                    text: sheet.detail
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                    iconPath: Icons.trash
                    text: sheet.confirmText.length > 0 ? sheet.confirmText : qsTr("Clear")
                    onClicked: {
                            if (sheet.action)
                                sheet.action()
                            sheet.close()
                        }
                    }
                }
            }
        }
    }

    OnDemand {
        id: clearEverythingSheet
        Sheet {
            id: sheet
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
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                    iconPath: Icons.trash
                    text: qsTr("Clear everything")
                    onClicked: {
                        AppController.clearEverything()
                            sheet.close()
                        }
                    }
                }
            }
        }
    }

    // Sidebar page order (#1062).
    OnDemand {
        id: railPagesSheet
        objectName: "railPagesSheet"
        RailPagesSheet {}
    }

    // A phone app's menu in Notifications: take it off the list (#1063).
    property string menuApp: ""
    function openAppMenu(source, x, y, app, byKeyboard) {
        page.menuApp = app
        appMenu.openAt(source, x, y, [
            { key: "remove", label: qsTr("Remove from list"), icon: Icons.trash, danger: true }
        ], byKeyboard)
    }
    ContextMenu {
        id: appMenu
        objectName: "appMenu"
        onChosen: (key) => {
            if (key === "remove" && page.menuApp.length > 0)
                NotificationList.removeApp(page.menuApp)
            page.menuApp = ""
        }
    }
}
