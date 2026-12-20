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
            Diagnostics.refreshDataRetention()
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
            return JSON.parse(Diagnostics.dataRetentionSummary || "{}")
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
            Diagnostics.refreshDataRetention()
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
            return JSON.parse(ClipboardOverlays.clipboardHistoryPolicy || "{}")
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
        const doomed = ClipboardOverlays.clipboardHistoryPolicyRemoves(items, seconds)
        const apply = () => {
            ClipboardOverlays.applyClipboardHistoryPolicy(Boolean(page.clipboardPolicy.incognito), items, seconds)
            Diagnostics.refreshDataRetention()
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
            SettingsDevicesSection {
                id: devicesSection
                page: page
                settingsLogic: settingsLogic
                unpairSheet: unpairSheet
                hotspotSheet: hotspotSheet
            }

            // ================================================================
            // YOUR DEVICES: Permissions
            // ================================================================
            SettingsPermissionsSection {
                page: page
                settingsLogic: settingsLogic
            }

            // ================================================================
            // YOUR DEVICES: Install on a phone (over USB), loaded only while
            // shown, so its checks for phones run only then.
            // ================================================================
            SettingsInstallPhoneSection {
                page: page
            }

            // ================================================================
            // FEATURES: Calls
            // ================================================================
            SettingsCallsSection {
                page: page
                settingsLogic: settingsLogic
                callMicSheet: callMicSheet
                callAudioTestSheet: callAudioTestSheet
            }

            // ================================================================
            // FEATURES: Messages
            // ================================================================
            SettingsMessagesSection {
                page: page
                settingsLogic: settingsLogic
                textsBackupSaver: textsBackupSaver
                clearOneSheet: clearOneSheet
            }

            // ================================================================
            // FEATURES: Notifications
            // ================================================================
            SettingsNotificationsSection {
                page: page
                settingsLogic: settingsLogic
            }

            // ================================================================
            // FEATURES: Photos
            // ================================================================
            SettingsPhotosSection {
                page: page
                settingsLogic: settingsLogic
                photoBackupFolderPicker: photoBackupFolderPicker
            }

            // ================================================================
            // FEATURES: Files
            // ================================================================
            SettingsFilesSection {
                page: page
                settingsLogic: settingsLogic
                receivedFolderPicker: receivedFolderPicker
                recordingsFolderPicker: recordingsFolderPicker
                folderSyncSheet: folderSyncSheet
            }

            // ================================================================
            // FEATURES: Clipboard
            // ================================================================
            SettingsClipboardSection {
                page: page
                settingsLogic: settingsLogic
                clipboardExcludedAppsSheet: clipboardExcludedAppsSheet
            }

            // ================================================================
            // FEATURES: Screen
            // ================================================================
            SettingsScreenSection {
                page: page
                settingsLogic: settingsLogic
                screenExtra: screenExtra
            }

            // ================================================================
            // FEATURES: Camera
            // ================================================================
            SettingsCameraSection {
                page: page
                settingsLogic: settingsLogic
                webcamVideoPicker: webcamVideoPicker
                contentFlickable: contentFlickable
            }

            // ================================================================
            // FEATURES: Sound and media
            // ================================================================
            SettingsSoundSection {
                page: page
                settingsLogic: settingsLogic
                micOutputSheet: micOutputSheet
                ringPreview: ringPreview
                ringSoundPicker: ringSoundPicker
            }

            // ================================================================
            // FEATURES: Control
            // ================================================================
            SettingsControlSection {
                page: page
                settingsLogic: settingsLogic
                controlExtra: controlExtra
            }

            // ================================================================
            // FEATURES: Lock, unlock and wake
            // ================================================================
            SettingsLockWakeSection {
                page: page
                settingsLogic: settingsLogic
                lockExtra: lockExtra
            }

            // ================================================================
            // APP: Appearance
            // ================================================================
            SettingsAppearanceSection {
                page: page
                fontSheet: fontSheet
                railPagesSheet: railPagesSheet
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
                            description: Appearance.reduceMotion
                                ? (Qt.platform.os === "windows"
                                    ? qsTr("Still while animations are off in Windows.")
                                    : qsTr("Still while animations are off in system settings."))
                                : (Appearance.powerSaver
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
            SettingsGeneralSection {
                page: page
                languageSheet: languageSheet
                trayActionSheet: trayActionSheet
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
            SettingsShortcutsSection {
                page: page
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
            SettingsAgentsSection {
                page: page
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
            SettingsStorageSection {
                page: page
                clearOneSheet: clearOneSheet
                clearEverythingSheet: clearEverythingSheet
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
                                                ClipboardOverlays.clearUnpinnedClipboardHistory()
                                                Diagnostics.refreshDataRetention()
                                            })
                                    }
                                    Toggle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        label: qsTr("Clipboard history")
                                        checked: Preferences.clipboardHistory
                                        onToggled: (on) => {
                                            Preferences.clipboardHistory = on
                                            Diagnostics.refreshDataRetention()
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
                                            () => Diagnostics.clearNotificationHistory())
                                    }
                                    Toggle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        label: qsTr("Notification history")
                                        checked: NotificationList.historyEnabled
                                        onToggled: (on) => {
                                            NotificationList.setHistoryEnabled(on)
                                            Diagnostics.refreshDataRetention()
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
                                    Diagnostics.refreshDataRetention()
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
                                            Diagnostics.refreshDataRetention()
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
                                        Diagnostics.refreshDataRetention()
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
                                onClicked: Diagnostics.clearMessageCache()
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
                                    onClicked: Diagnostics.clearPhotoThumbnails()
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
                                        () => Diagnostics.clearReceivedFileHistory())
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
            SettingsConnectionSection {
                page: page
                networkInterfaceSheet: networkInterfaceSheet
                relaySheet: relaySheet
                logSheet: logSheet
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
                                onClicked: Diagnostics.runDoctor()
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
                            readonly property string status: Preferences.bluetoothLink ? Diagnostics.bluetoothLinkStatus : "off"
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
                                            Diagnostics.turnOnBluetoothLink()
                                        else
                                            Diagnostics.pairOverBluetooth()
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
                                            Diagnostics.turnOnBluetoothLink()
                                    }
                                }
                                // Back from Bluetooth settings: the phone may be paired now.
                                Connections {
                                    target: Qt.application
                                    enabled: Preferences.bluetoothLink && bluetoothLinkRow.visible
                                    function onStateChanged() {
                                        if (Qt.application.state === Qt.ApplicationActive)
                                            Diagnostics.recheckBluetoothLink()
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
                                    sheet.options = JSON.parse(Diagnostics.networkInterfaces())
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
            SettingsUpdatesSection {
                page: page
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
                            description: Updater.updateStatus.length > 0
                                         ? Updater.updateStatus
                                         : !Updater.canUpdate
                                         ? qsTr("This copy doesn't update itself: it runs from its folder, or it's the Mac app, which doesn't yet.")
                                         : Updater.updateCheckedAt > 0
                                         ? qsTr("Last checked %1").arg(new Date(Updater.updateCheckedAt * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat))
                                         : qsTr("Not checked yet.")
                            Row {
                                spacing: 8
                                // The download's progress, or a spinner while its size isn't known.
                                Rectangle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Updater.updateBusy && Updater.updateProgress >= 0
                                    width: 120
                                    height: 4
                                    radius: 2
                                    color: Theme.surfaceContainerHighest
                                    Accessible.role: Accessible.ProgressBar
                                    Accessible.name: qsTr("Update download")
                                    Rectangle {
                                        height: parent.height
                                        radius: parent.radius
                                        width: parent.width * Math.max(0, Math.min(1, Updater.updateProgress))
                                        color: Theme.primary
                                        Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180 } }
                                    }
                                }
                                Spinner {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: Updater.updateBusy && Updater.updateProgress < 0
                                }
                                Button {
                                    visible: Updater.canUpdate
                                    anchors.verticalCenter: parent.verticalCenter
                                    size: "sm"
                                    variant: Updater.updateVersion.length > 0 ? "fill" : "tonal"
                                    iconPath: Icons.refresh
                                    enabled: !Updater.updateBusy
                                    text: Updater.updateVersion.length > 0
                                          ? qsTr("Update to %1").arg(Updater.updateVersion)
                                          : qsTr("Check for updates")
                                    onClicked: Updater.updateVersion.length > 0
                                               ? Updater.installUpdate() : Updater.checkForUpdates()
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
                                onClicked: Updater.openWhatsNew()
                            }
                        }
                        Divider { width: parent.width; visible: Updater.canUpdate }
                        ListRow {
                            width: parent.width
                            visible: Updater.canUpdate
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
                            visible: Updater.canUpdate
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
                            visible: Updater.canInstallUnattended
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
            SettingsHelpSection {
                page: page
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
                                onClicked: Qt.openUrlExternally(Diagnostics.logsUrl())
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
                        const result = Diagnostics.selectRelayInterface(modelData.name)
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
        function refresh() { text = Diagnostics.readLog(logFilter.text) }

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
                    onClicked: Qt.openUrlExternally(Diagnostics.logsUrl())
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
                        Diagnostics.clearEverything()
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
