// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // The switch to this page is over (PageHost).
    property bool settled: active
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
    // bar, which is on unless the pill is chosen, the menu bar icon is hidden,
    // or the Island is turned off.
    readonly property bool onMac: Qt.platform.os === "osx"
    readonly property bool canUseMenuBarIsland: onMac && !Preferences.hideTrayIcon
    readonly property bool islandOn: Preferences.nectarIsland || (canUseMenuBarIsland && Preferences.menuBarStatus)
    readonly property bool islandInMenuBar: canUseMenuBarIsland && !Preferences.nectarIsland && Preferences.menuBarStatus
    function setIslandOn(on) {
        if (!canUseMenuBarIsland) {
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
        if (!canUseMenuBarIsland) {
            Preferences.nectarIsland = true
            return
        }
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
        { id: "appearance", group: "app", title: qsTr("Appearance"), icon: StrokeIcons.palette, subtitle: qsTr("Theme, mode, size and layout") },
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
            // Call sound or an app's voice chat: either one is enough.
            { toggle: "call_audio", feature: ["calls.audio", "calls.audio_app"], anyFeature: true, icon: StrokeIcons.desktop, kinds: ["phone", "tablet"],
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
                  ? qsTr("Keep a copy of its texts, picture messages and call history on this PC, protected by your account's file permissions.")
                  : qsTr("Keep an encrypted copy of its texts, picture messages and call history on this PC.") },
            // #1591: the same rules, with a switch of its own.
            { toggle: "contacts_backup", feature: "contacts.backup", icon: StrokeIcons.person, kinds: ["phone", "tablet"],
              title: qsTr("Back up contacts"),
              description: qsTr("Keep its contacts as a vCard file in this PC's Documents folder, not encrypted.") }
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
            { toggle: "pc_folders", iphoneFeature: "remote.pc_files", icon: StrokeIcons.folder, kinds: ["phone", "tablet", "pc"],
              title: qsTr("See this PC's folders"), description: qsTr("Browse and download what “Your PC in your pocket” shares. It can't change anything there.") },
            { toggle: "remote_files", feature: "remote.pc_files", icon: StrokeIcons.globe, kinds: ["phone", "tablet"],
              title: qsTr("Remote PC file access"), description: qsTr("Lets this phone browse and download shared PC files over mobile data.") }
        ],
        clipboard: [
            { toggle: "clipboard", feature: ["clipboard.pc_to_phone", "clipboard.auto_phone_to_pc"], pcFeature: "pc.clipboard",
              icon: StrokeIcons.clipboard, kinds: ["phone", "tablet", "pc"],
              title: qsTr("Clipboard"), description: qsTr("Copied text and images, both ways.") }
        ],
        screen: [
            { toggle: "mirroring", feature: "mirroring.view", icon: StrokeIcons.mirror, kinds: ["phone", "tablet"],
              title: qsTr("Screen mirroring"), description: qsTr("Its screen and apps in windows on this PC.") },
            { toggle: "pc_mirror", iphoneFeature: "mirror.windows", platforms: ["windows", "linux"], icon: StrokeIcons.laptop, kinds: ["phone", "tablet"],
              title: qsTr("Share PC screen to phone"), description: qsTr("Lets this phone watch without asking.") },
            // Another PC has a switch of its own: what a phone was allowed never counts for it.
            { toggle: "pc_screen", platforms: ["windows", "linux"], icon: StrokeIcons.desktop, kinds: ["pc"],
              title: qsTr("Share this PC's screen"), description: qsTr("It may see it without asking. Control has its own switch.") }
        ],
        camera: [
            { toggle: "webcam", feature: "camera.webcam", icon: StrokeIcons.video, kinds: ["phone", "tablet"],
              title: qsTr("Webcam"), description: qsTr("Use it as this PC's camera, as NectarLink Webcam.") },
            { toggle: "pc_camera", iphoneFeature: "mirror.camera", platforms: ["linux"], icon: StrokeIcons.video, kinds: ["phone", "tablet"],
              title: qsTr("Share PC webcam to phone"), description: qsTr("Lets this phone watch without asking.") },
            // As with the screen: only to take it back.
            { toggle: "pc_camera", platforms: ["linux"], icon: StrokeIcons.video, kinds: ["pc"], whileOn: true,
              title: qsTr("See this PC's webcam") }
        ],
        sound: [
            { toggle: "media", feature: "media.phone_control", iphoneFeature: "media.pc_control", icon: StrokeIcons.music, kinds: ["phone", "tablet"],
              title: qsTr("Media controls"), description: qsTr("Play, pause and skip what's playing.") },
            { toggle: "mic", feature: "media.phone_mic", icon: StrokeIcons.mic, kinds: ["phone", "tablet"],
              title: qsTr("Phone as microphone"), description: qsTr("Use the phone's microphone on this PC.") }
        ],
        control: [
            { toggle: "remote_input", icon: page.onMac ? StrokeIcons.settingsPointer : Icons.deck, kinds: ["phone", "tablet", "pc"],
              title: page.onMac ? qsTr("Remote mouse and keyboard") : qsTr("Remote mouse, keyboard and Deck"),
              description: qsTr("Use this device to control this PC.") },
            { toggle: "commands", platforms: ["windows", "linux"], feature: "input.deck", icon: StrokeIcons.terminal, kinds: ["phone", "tablet"],
              title: qsTr("Run Deck shell commands"), description: qsTr("Only turn this on for a phone you trust.") },
            { toggle: "toggles", iphoneFeature: "toggles.volume", icon: StrokeIcons.settingsPhone, kinds: ["phone", "tablet"],
              title: qsTr("Phone controls"), description: qsTr("Wi-Fi, Do Not Disturb, flashlight and volume, on Home.") }
        ],
        lock_wake: [
            { toggle: "pc_actions", feature: "device.pc_actions", icon: StrokeIcons.power, kinds: ["phone", "tablet"],
              title: qsTr("Lock, sleep and wake PC"), description: qsTr("From the phone or its quick settings.") },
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
            ? { kind: "need", text: n === 1 ? qsTr("1 to allow") : qsTr("%n to allow", "", n) }
            : { kind: "", text: "" }
        return out
    }
    function statusOf(id) {
        return statuses[id] || ({ kind: "", text: "" })
    }

    // ---- Search (#522): every row's title and description, in every section, folded or not ----
    property string searchQuery: ""
    readonly property bool searching: searchQuery.trim().length > 0
    property var searchResults: []
    // The first ones, or all once asked for.
    readonly property int firstResults: 12
    property bool allResults: false
    readonly property var shownResults: allResults ? searchResults : searchResults.slice(0, firstResults)
    // Every row, read once for a search rather than for each letter; null without one.
    property var searchRows: null
    onSearchQueryChanged: {
        allResults = false
        if (searchQuery.trim().length === 0) {
            searchRows = null
            searchResults = []
            // Lets go of its copy of the rows.
            AppController.findSettings("[]", "")
            return
        }
        if (searchRows === null)
            searchRows = readSearchRows()
        searchResults = searchIn(searchRows, searchQuery)
    }
    onVisibleChanged: if (visible && searchRows === null) searchAgain()
    // A device came or went, and its rows with it.
    Connections {
        target: settingsLogic
        function onDeviceIdsChanged() {
            page.searchRows = null
            if (page.searchQuery.trim().length > 0)
                Qt.callLater(page.searchAgain)
        }
    }
    function searchAgain() {
        // Off screen no row is visible: they're read once the page is back.
        if (searchQuery.trim().length === 0 || !visible)
            return
        searchRows = readSearchRows()
        searchResults = searchIn(searchRows, searchQuery)
    }

    // Rows are anything with a title and a description (ListRow, SwitchBar...).
    // `row` is the row `item` is in: what it offers to pick is the row's too.
    function collectRows(item, section, into, row) {
        // A folded section is invisible too, so only skip platform exclusions here: links go to
        // hidden rows as well (shownRow). The search leaves those out (readSearchRows).
        if (!item || item.platformExcluded === true) return
        if (typeof item.title === "string" && typeof item.description === "string" && item.title.length > 0) {
            row = { section: section, title: item.title, description: item.description, item: item,
                    keywords: typeof item.searchKeywords === "string" ? item.searchKeywords : "", choices: [] }
            into.push(row)
        } else if (row && item.options && typeof item.options.length === "number") {
            for (let i = 0; i < item.options.length; i++)
                if (item.options[i] && item.options[i].label)
                    row.choices.push(String(item.options[i].label))
        }
        const kids = item.children
        for (let i = 0; i < kids.length; i++)
            collectRows(kids[i], section, into, row)
    }

    function sectionItem(id) {
        const kids = column.children
        for (let i = 0; i < kids.length; i++)
            if (kids[i].settingsSection === id) return kids[i]
        return null
    }

    // Opening Settings builds only the section on screen; the others build
    // in the background once it has drawn and the switch to it is over
    // (SettingsSection.prefetch): in its fade they'd take the frames. Built
    // ahead in idle time (PageHost.preload), it waits until it's first shown:
    // every section built at startup cost tens of MB for a page that may
    // never open.
    property bool buildRest: false
    Connections {
        target: page.Window.window
        enabled: !page.buildRest && page.active && page.settled
        function onFrameSwapped() { page.buildRest = true }
    }
    // A window that never draws (hidden) still gets there.
    Timer {
        running: !page.buildRest && page.active && page.settled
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

    // The rows and sections `query` finds, best first.
    function findSettings(query) {
        return query.trim().length > 0 ? searchIn(readSearchRows(), query) : []
    }

    // Every row a search looks at: { rows, json }, the same rows for the Rust side. Only those
    // there now, on this system and with these devices and settings: what its section would
    // show, open.
    function readSearchRows() {
        loadAllSections()
        const rows = []
        const kids = column.children
        for (let i = 0; i < kids.length; i++) {
            const section = kids[i].settingsSection
            if (typeof section !== "string" || section.length === 0)
                continue
            const all = []
            kids[i].reading = true
            collectRows(kids[i], section, all)
            rows.push(...all.filter((r) => r.item.visible))
            kids[i].reading = false
        }
        // Sections by name too, so "camera" finds Camera.
        for (let i = 0; i < categories.length; i++)
            rows.push({ section: categories[i].id, title: categories[i].title, description: categories[i].subtitle, item: null })
        // Quit NectarLink, at the foot of General.
        rows.push({ section: "general", title: qsTr("Quit NectarLink"),
                    description: qsTr("Also stops it in the background"), item: quitRow(),
                    keywords: "quit exit close stop shut down " + qsTr("quit exit close stop shut down") })
        const json = JSON.stringify(rows.map((r) => ({
            section: r.section, title: r.title, description: r.description, words: r.keywords || "",
            choices: (r.choices || []).join(", "), isSection: r.item === null
        })))
        return { rows: rows, json: json }
    }

    // Ranked in Rust (settings_index), as the Command palette ranks them. A
    // row each device has shows once.
    function searchIn(all, query) {
        const seen = {}
        return JSON.parse(AppController.findSettings(all.json, query)).map((i) => all.rows[i]).filter((r) => {
            const key = [r.section, r.item === null, r.title, r.description].join("|")
            if (seen[key]) return false
            seen[key] = true
            return true
        })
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

    // Settings goes from memory a while after it's left (PageHost): it opens
    // again where it was.
    function savedState() {
        return { section: currentSection, open: folds.open, y: contentFlickable.contentY }
    }
    function restoreState(state) {
        if (!category(state.section))
            return
        folds.open = state.open
        currentSection = state.section
        restoreY = state.y
    }
    // Where to scroll once its section is tall enough again, or -1.
    property real restoreY: -1
    Connections {
        target: contentFlickable
        enabled: page.restoreY > 0
        function onContentHeightChanged() { page.scrollBack() }
        function onMovementStarted() { page.restoreY = -1 }
    }
    function scrollBack() {
        const y = restoreY
        if (y <= 0 || contentFlickable.contentHeight - contentFlickable.height < y)
            return
        restoreY = -1
        if (!pendingRow)
            contentFlickable.contentY = y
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

    // A row in a section by its New key, object name or title, or by the
    // name links have for it.
    function findRow(section, key) {
        const titles = {
            island: qsTr("Nectar Island"), speaker: qsTr("Stream PC audio to phone"),
            webcam: qsTr("Virtual camera add-on"), folder_sync: qsTr("Synced folders"),
            recordings: qsTr("Voice recordings"), wol: qsTr("Wake from your phone"),
            report: qsTr("Report a problem"), palette: qsTr("Command palette"), shelf: qsTr("Shelf"),
            passwords: qsTr("Sync copied passwords"), battery: qsTr("Battery alerts"),
            "photo-backup": qsTr("Photo backup"), calls: qsTr("Microphone for calls"),
            "sync-clipboard": qsTr("Sync clipboard")
        }
        const rows = []
        collectRows(loadSection(section), section, rows)
        const hit = rows.find((r) => r.item.newKey === key || r.item.objectName === key || r.title === key
                              || r.title === titles[key])
        return hit ? hit.item : null
    }

    // `row`, or the same setting where it shows now: each device's card has some, and
    // both tray icons' clicks. Null when it shows nowhere.
    function shownRow(row) {
        if (row.visible)
            return row
        const rows = []
        collectRows(sectionItem(currentSection), currentSection, rows)
        const same = rows.find((r) => r.item.visible && r.item.objectName === row.objectName
                               && (r.item.newKey || "") === (row.newKey || "")
                               && (r.title === row.title || row.objectName.length > 0))
        return same ? same.item : null
    }

    property var pendingRow: null
    Timer {
        id: scrollToRow
        // After a section's own scroll-to-top and fade-in, or its unfolding.
        interval: 180
        onTriggered: {
            let row = page.pendingRow ? page.shownRow(page.pendingRow) : null
            // Not there as things are set now (Backdrop outside Fluent): its section is open,
            // on one page somewhere further down.
            if (!row && page.pendingRow && page.onePage)
                row = page.sectionItem(page.currentSection).header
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
    // The phone whose signal is shown while "At the desk" is on screen, or "".
    property string measuredDevice: ""
    // Bloom's colors by name, for screen readers.
    function seedName(seed) {
        switch (seed) {
        case "honey": return qsTr("Honey")
        case "sage": return qsTr("Sage")
        case "lavender": return qsTr("Lavender")
        case "ocean": return qsTr("Ocean")
        case "black": return qsTr("Black")
        default: return seed
        }
    }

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
        case "charging_started": return qsTr("When phone starts charging")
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
        case "adb_command": return qsTr("Run adb command")
        case "notify":
        case "show_toast": return qsTr("Show notification")
        default: return (a || "").replace(/_/g, " ")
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
        // The way you went in the list beside it.
        const at = categories.findIndex((c) => c.id === currentSection)
        turn.come(0, (at < turn.last ? -1 : 1) * Theme.pageTravel)
        turn.last = at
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
            : doomed > 1 ? qsTr("Delete %n chat notes?", "", doomed)
            : qsTr("Delete older chat notes?")
        const detail = n === 1
            ? qsTr("Chat notes on this PC older than a day are deleted now. Files stay, and your other devices keep their copies.")
            : n === 7
            ? qsTr("Chat notes on this PC older than a week are deleted now. Files stay, and your other devices keep their copies.")
            : qsTr("Chat notes on this PC older than %n days are deleted now. Files stay, and your other devices keep their copies.", "", n)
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
            : doomed > 1 ? qsTr("Delete %n clips?", "", doomed)
            : qsTr("Delete older clips?")
        clearOneSheet.load().ask(title,
            qsTr("Saved clips on this PC that the new limit leaves out are deleted now. Pinned clips stay."),
            apply, qsTr("Delete"))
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
    // Contacts backup (#1591): the phones that allow it or have a file on this PC.
    readonly property var contactsBackupPhones: {
        try { return JSON.parse(ContactsBackup.phones || "[]") } catch (e) { return [] }
    }
    readonly property string contactsBackupPhoneIds: contactsBackupPhones.filter((p) => p.allowed || p.exists).map((p) => p.id).join(",")
    // Folder sync and automation rules. Their rows are made from the rules'
    // IDs, and look their rule up: turning one on or off doesn't make the
    // rows (and the switch in each) again, and when one goes the others stay.
    readonly property var folderSyncRules: {
        try { return JSON.parse(Preferences.folderSyncRulesJson || "[]") } catch (e) { return [] }
    }
    readonly property var folderSyncNotes: {
        try { return JSON.parse(FolderSync.notes || "{}") } catch (e) { return ({}) }
    }
    readonly property var automationRules: {
        try { return JSON.parse(Preferences.automationRulesJson || "[]") } catch (e) { return [] }
    }
    readonly property string unlockDescription: qsTr("Uses the phone's fingerprint sensor. An administrator approves it once.")

    OnDemand {
        id: textsBackupSaver
        FilePicker {
            what: "export_texts"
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
        FolderPicker {
            what: "backup_photos"
        property string deviceId
        title: qsTr("Back up photos to")
        onAccepted: PhotoBackup.chooseFolder(deviceId, selectedFolder.toString())
    }
    }

    OnDemand {
        id: folderSyncPcPicker
        FolderPicker {
            what: "sync_folder"
        title: qsTr("Sync into")
            onAccepted: folderSyncSheet.load().pcBase = Preferences.localFolder(selectedFolder.toString())
        }
    }

    // Both open in the folder used now, a real folder on a drive, and pass
    // on where the picker ended up if it names no folder of its own (#1102).
    OnDemand {
        id: recordingsFolderPicker
        FolderPicker {
            id: picker
            what: "recordings_folder"
        title: qsTr("Save recordings in")
        currentFolder: Preferences.folderUrl(Preferences.recordingsFolder)
            onAccepted: Preferences.chooseRecordingsFolder(selectedFolder.toString())
        }
    }

    OnDemand {
        id: ringSoundPicker
        FilePicker {
            what: "ring_sound"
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
        FolderPicker {
            id: picker
            what: "received_folder"
        title: qsTr("Save received files in")
        currentFolder: Preferences.folderUrl(Preferences.receivedFolder)
            onAccepted: Preferences.chooseReceivedFolder(selectedFolder.toString())
        }
    }

    OnDemand {
        id: phonesFolderPicker
        FolderPicker {
            what: "phones_folder"
            title: qsTr("Show the phones' folders in")
            currentFolder: Preferences.folderUrl(Preferences.phonesFolder)
            onAccepted: Preferences.choosePhonesFolder(selectedFolder.toString())
        }
    }

    OnDemand {
        id: sendFolderPicker
        FolderPicker {
            what: "agent_send_folder"
            title: qsTr("Let agents send files from")
            onAccepted: Agents.addSendFolder(Preferences.localFolder(selectedFolder.toString()))
        }
    }

    OnDemand {
        id: webcamVideoPicker
        FilePicker {
            what: "webcam_video"
            title: qsTr("Choose a video file")
            fileMode: FileDialog.OpenFile
            nameFilters: [
                qsTr("Videos (*.mp4 *.m4v *.mov *.mkv *.webm *.avi *.wmv)"),
                qsTr("All files (*)")
            ]
            onAccepted: Webcam.chooseVideoFile(selectedFile.toString())
        }
    }

    // Settings to a file and back (#1607). Importing says first what the
    // file changes and what it leaves out, and asks.
    function exportSettings() { settingsExporter.load().open() }
    function importSettings() { settingsImporter.load().open() }
    // The file being looked at; its folder can take a while to answer.
    property string importAsked: ""
    function askToImport(url) {
        importAsked = url
        Preferences.checkSettingsFile(url)
    }
    Connections {
        target: Preferences
        function onSettingsFileChecked(url, found) {
            if (url === "" || url !== page.importAsked)
                return
            page.importAsked = ""
            // Another page by now: nothing pops up over it.
            if (!page.visible)
                return
            let report = { ok: false, error: "", applied: 0, changed: 0, skipped: [], shortened: [] }
            try { report = JSON.parse(found) } catch (e) {}
            settingsImportSheet.load().ask(url, report)
        }
    }

    // What an import leaves to the user, by the names the rows have.
    function importByHand(keys) {
        const names = {
            clipboardExcludedApps: qsTranslate("ClipboardExcludedAppsRow", "Apps kept out of clipboard history"),
            clipboardHistoryExcludedApps: qsTranslate("ClipboardExcludedAppsRow", "Apps kept out of clipboard history"),
            dailyCount: qsTr("Send a daily count"),
            openSharedFiles: qsTr("Open files shared from the phone"),
            sharePcStorage: qsTr("Your PC in your pocket"),
            syncPasswords: qsTr("Sync copied passwords"),
            usbDebugging: qsTr("Use USB debugging")
        }
        const all = (keys || []).map((key) => names[key] || key)
        return all.filter((name, at) => all.indexOf(name) === at)
    }

    // What an import deletes by keeping something for less time than now,
    // as Settings says it for chat notes.
    function importDeletes(shortened) {
        const lines = []
        for (const { key, days } of shortened || []) {
            const line = key === "chatRetentionDays"
                ? (days === 1
                    ? qsTr("Chat notes on this PC older than a day are deleted now. Files stay, and your other devices keep their copies.")
                    : days === 7
                    ? qsTr("Chat notes on this PC older than a week are deleted now. Files stay, and your other devices keep their copies.")
                    : qsTr("Chat notes on this PC older than %n days are deleted now. Files stay, and your other devices keep their copies.", "", days))
                : key === "timelineRetentionDays"
                ? (days === 30 ? qsTr("Timeline entries on this PC older than 30 days are deleted now.")
                    : days === 90 ? qsTr("Timeline entries on this PC older than 90 days are deleted now.")
                    : days === 365 ? qsTr("Timeline entries on this PC older than a year are deleted now.")
                    : "")
                : key === "notificationHistoryDays"
                ? (days === 1 ? qsTr("Notification history older than a day is deleted now.")
                    : days === 3 ? qsTr("Notification history older than 3 days is deleted now.")
                    : days === 7 ? qsTr("Notification history older than a week is deleted now.")
                    : days === 30 ? qsTr("Notification history older than 30 days is deleted now.")
                    : "")
                : ""
            if (line !== "")
                lines.push(line)
        }
        return lines
    }

    OnDemand {
        id: settingsExporter
        FilePicker {
            what: "export_settings"
            title: qsTr("Export settings")
            fileMode: FileDialog.SaveFile
            nameFilters: [qsTr("Settings files (*.json)")]
            defaultSuffix: "json"
            onAccepted: Preferences.exportSettings(selectedFile.toString())
        }
    }

    OnDemand {
        id: settingsImporter
        FilePicker {
            what: "import_settings"
            title: qsTr("Import settings")
            fileMode: FileDialog.OpenFile
            nameFilters: [qsTr("Settings files (*.json)"), qsTr("All files (*)")]
            onAccepted: page.askToImport(selectedFile.toString())
        }
    }

    OnDemand {
        id: settingsImportSheet
        Sheet {
            id: sheet
            objectName: "settingsImportSheet"
            cardWidth: 420
            property string url: ""
            property var report: ({})
            readonly property bool canImport: report.ok === true
                && (report.changed > 0 || (report.later || []).length > 0)
            function ask(url, report) {
                sheet.url = url
                sheet.report = report
                open()
            }
            Column {
                width: parent.width
                spacing: 16
                Txt {
                    width: parent.width
                    role: "headline"
                    wrapMode: Text.WordWrap
                    text: sheet.report.ok === true ? qsTr("Import settings?") : qsTr("Can't import these settings")
                }
                Txt {
                    objectName: "settingsImportDetail"
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "body"
                    muted: true
                    text: sheet.report.ok !== true ? String(sheet.report.error || "")
                        : sheet.report.changed > 0 ? qsTr("Settings it changes: %1. The rest stay as they are.").arg(sheet.report.changed)
                        : (sheet.report.byHand || []).length > 0 ? qsTr("Nothing else in this file changes a setting.")
                        : qsTr("Your settings already match this file.")
                }
                Txt {
                    objectName: "settingsImportDeletes"
                    readonly property var lines: sheet.report.ok === true && sheet.report.changed > 0
                        ? page.importDeletes(sheet.report.shortened) : []
                    width: parent.width
                    visible: lines.length > 0
                    wrapMode: Text.WordWrap
                    role: "body"
                    text: lines.join("\n")
                }
                Txt {
                    objectName: "settingsImportByHand"
                    readonly property var names: sheet.report.ok === true ? page.importByHand(sheet.report.byHand) : []
                    width: parent.width
                    visible: names.length > 0
                    wrapMode: Text.WordWrap
                    role: "body"
                    text: qsTr("Left out, change yourself if you want: %1").arg(names.join(", "))
                }
                Txt {
                    objectName: "settingsImportSkipped"
                    width: parent.width
                    visible: sheet.report.ok === true && (sheet.report.skipped || []).length > 0
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    text: qsTr("Left out: %1").arg((sheet.report.skipped || []).join(", "))
                }
                Txt {
                    objectName: "settingsImportLater"
                    width: parent.width
                    visible: sheet.report.ok === true && (sheet.report.later || []).length > 0
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    text: qsTr("Kept for a newer version: %1").arg((sheet.report.later || []).join(", "))
                }
                Row {
                    anchors.right: parent.right
                    spacing: 10
                    Button {
                        variant: "text"
                        text: sheet.canImport ? qsTr("Cancel") : qsTr("Close")
                        onClicked: sheet.close()
                    }
                    Button {
                        objectName: "settingsImportConfirm"
                        visible: sheet.canImport
                        text: qsTr("Import")
                        onClicked: {
                            Preferences.importSettings(sheet.url)
                            sheet.close()
                        }
                    }
                }
            }
        }
    }

    // ---- The sidebar: the sections in their groups (wide windows, Sidebar layout) ----
    SettingsNav {
        id: categoryRail
        objectName: "settingsSidebar"
        visible: !page.onePage
        // On the right in a right-to-left language, as the pages follow.
        anchors.left: parent.left
        anchors.leftMargin: Theme.contentPadding
        y: Theme.pageTop
        width: 232
        height: parent.height - Theme.pageTop - Theme.contentPadding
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
        y: Theme.pageTop
        width: 1
        height: parent.height - Theme.pageTop - Theme.contentPadding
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
        contentHeight: column.height + Theme.pageTop + Theme.contentPadding
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // A row went while it was scrolled to the end, which took the view back
        // with it: what's above goes along from where it was seen.
        property real wasAt: 0
        property real wasLong: 0
        onContentYChanged: {
            const by = contentY - wasAt
            wasAt = contentY
            if (by < 0 && contentHeight < wasLong && contentY > 0 && contentY >= contentHeight - height - 1 && !page.searching)
                turn.shift(0, by)
        }
        onContentHeightChanged: wasLong = contentHeight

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

        // Another section takes this one's place.
        Glide {
            id: turn
            property int last: 0
            item: column
        }
        Column {
            id: column
            width: Math.min(840, contentFlickable.width - Theme.contentPadding * 2)
            // At the same edge as every page's column (PageColumn).
            x: LayoutMirroring.enabled ? contentFlickable.width - width - Theme.contentPadding : Theme.contentPadding
            y: Theme.pageTop
            spacing: page.onePage ? 0 : Theme.gutter
            // On one page: the sections below one that opens make room. Not at
            // each letter of a search.
            Glides { moves: page.onePage && !page.searching }

            // The page's heading on one page; the section's in the sidebar layout.
            Column {
                width: parent.width
                bottomPadding: page.onePage ? 14 : 0
                spacing: 2
                Txt {
                    width: parent.width
                    text: page.onePage ? qsTr("Settings") : page.activeCategoryObj.title
                    role: "headline"
                    height: linesHeight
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
                        : (Theme.glass ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(1, 1, 1, 0.50)) : Theme.pageFill(Theme.surfaceContainerHighest))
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
                    Field {
                        id: searchInput
                        objectName: "settingsSearchInput"
                        anchors.left: searchIconSettings.right
                        anchors.leftMargin: 10
                        anchors.right: parent.right
                        anchors.rightMargin: 14
                        anchors.verticalCenter: parent.verticalCenter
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
                        hint: qsTr("Search settings")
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
                id: resultsCard
                width: parent.width
                visible: page.searching
                enabled: !searchDelay.running
                // They come once, with the first letter; then they're as many as there are.
                grows: false
                Glide { id: results; item: resultsCard }
                onVisibleChanged: if (visible && page.active) results.come(0, Theme.rowTravel)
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
                        model: page.shownResults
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
                    Button {
                        objectName: "moreSettingsFound"
                        visible: page.searchResults.length > page.shownResults.length
                        variant: "text"
                        size: "sm"
                        text: qsTranslate("HomePage", "+%n more", "", page.searchResults.length - page.shownResults.length)
                        onClicked: page.allResults = true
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
                callSpeakerSheet: callSpeakerSheet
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
                ownPopupAppsSheet: ownPopupAppsSheet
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
                phonesFolderPicker: phonesFolderPicker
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
                micSetupSheet: micSetupSheet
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
            }

            // ================================================================
            // APP: General
            // ================================================================
            SettingsGeneralSection {
                page: page
                languageSheet: languageSheet
                trayActionSheet: trayActionSheet
            }

            // ================================================================
            // APP: Shortcuts and rules
            // ================================================================
            SettingsShortcutsSection {
                page: page
                settingsLogic: settingsLogic
            }

            // ================================================================
            // APP: AI agents
            // ================================================================
            SettingsAgentsSection {
                page: page
                sendFolderPicker: sendFolderPicker
            }

            // ================================================================
            // APP: Storage and privacy
            // ================================================================
            SettingsStorageSection {
                page: page
                clearOneSheet: clearOneSheet
                clearEverythingSheet: clearEverythingSheet
            }

            // ================================================================
            // APP: Connection
            // ================================================================
            SettingsConnectionSection {
                page: page
                settingsLogic: settingsLogic
                networkInterfaceSheet: networkInterfaceSheet
                relaySheet: relaySheet
                logSheet: logSheet
            }

            // ================================================================
            // APP: Updates (#558)
            // ================================================================
            SettingsUpdatesSection {
                page: page
            }

            // ================================================================
            // APP: Help and about, with Report a problem first
            // ================================================================
            SettingsHelpSection {
                page: page
        }
    }
    }

    // ---- What a device card adds in some features ----

    // Screen: the phone's screen off while mirroring.
    Component {
        id: screenExtra
        Column {
            id: deviceCard
            readonly property string deviceId: parent ? parent.deviceId : ""
            readonly property bool isPc: parent ? parent.role === "pc" : false
            // An iPhone shows no screen here to keep off.
            readonly property bool offered: !isPc && AppController.capsRevision >= 0
                && !Iphone.out(AppController.featureState(deviceId, "mirroring.control"))
            width: parent ? parent.width : 0
            Divider { width: parent.width; visible: deviceCard.isPc || deviceCard.offered }
            ListRow {
                width: parent.width
                visible: deviceCard.offered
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
            // Where it is around the monitors (MonitorsSheet), if it is.
            readonly property var place: {
                try {
                    return JSON.parse(Preferences.besidePlaces || "[]").find((p) => p.device === deviceCard.deviceId) || null
                } catch (e) { return null }
            }
            readonly property bool isBeside: place !== null
            // It sits above or below a monitor (#1450): the zone runs from left to right.
            readonly property bool isLevel: isBeside && (place.side === "top" || place.side === "bottom")
            readonly property bool tooOldForTop: {
                void settingsLogic.revision
                return deviceCard.isLevel && AppController.peerTooOldForTop(deviceCard.deviceId)
            }
            readonly property bool peerCanTakePointer: {
                void settingsLogic.revision
                // Nothing moves an iPhone's pointer.
                if (Iphone.out(AppController.featureState(deviceCard.deviceId, "mirroring.control")))
                    return false
                return !deviceCard.isPc || deviceCard.isBeside || AppController.peerTakesPointer(deviceCard.deviceId)
            }
            readonly property var besideAll: {
                try { return JSON.parse(Preferences.besideOptions || "{}") } catch (e) { return {} }
            }
            readonly property var besideOpts: besideAll[deviceCard.deviceId] || {}
            readonly property string besideZonePosition: {
                const pos = String(besideOpts.zonePosition || "whole")
                return (pos === "top" || pos === "middle" || pos === "bottom" || pos === "own") ? pos : "whole"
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
            readonly property bool isMac: deviceCard.isPc && (settingsLogic.device(deviceCard.deviceId) || {}).os === "macos"
            readonly property string macKeys: {
                const keys = besideOpts.macKeys
                return keys === "mac" || keys === "own" ? keys : "windows"
            }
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
            Glides {}
            // A HarmonyOS phone controlled through Huawei's HDC tool (#541):
            // shown only for phones that can't take this PC's input themselves.
            HdcControl {
                width: parent.width
                deviceId: deviceCard.deviceId
                deviceName: deviceCard.deviceName
            }
            Divider { width: parent.width; visible: settingsLogic.sendsMouse && deviceCard.peerCanTakePointer }
            // The phone beside the PC: the mouse goes over the edge of the screen to it (#107).
            // Another PC too: its mouse and keyboard, over that edge (D432).
            ListRow {
                objectName: "besideThisPcRow"
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                // A Mac's own names for the keys. Not Format.withKeys: Ctrl isn't Command here.
                property bool macKeys: page.onMac
                visible: !platformExcluded && deviceCard.peerCanTakePointer
                iconPath: StrokeIcons.desktop
                title: qsTr("Beside this PC")
                newKey: "beside-this-pc"
                description: deviceCard.tooOldForTop
                    ? (deviceCard.isPc
                        ? qsTr("Update NectarLink on that PC to use this edge.")
                        : qsTr("Update NectarLink on this phone to use this edge."))
                    : deviceCard.isPc
                    ? (macKeys
                        ? qsTr("Move the mouse over that edge to use that PC. Move it back, or press Control+Option+Esc, to return. That PC asks the first time.")
                        : qsTr("Move the mouse over that edge to use that PC. Move it back, or press Ctrl+Alt+Esc, to return. That PC asks the first time."))
                    : macKeys
                    ? qsTr("Move the mouse over that edge to use the phone. Move it back, or press Control+Option+Esc, to return. Needs Elevated.")
                    : qsTr("Move the mouse over that edge to use the phone. Move it back, or press Ctrl+Alt+Esc, to return. Needs Elevated.")
                Row {
                    spacing: 10
                    Txt {
                        objectName: "besideWhere"
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: true
                        text: !deviceCard.isBeside || deviceCard.place.off ? qsTr("Off")
                            : deviceCard.place.side === "left" ? qsTr("Left")
                            : deviceCard.place.side === "right" ? qsTr("Right")
                            : deviceCard.place.side === "top" ? qsTr("Top") : qsTr("Bottom")
                    }
                    Button {
                        objectName: "besideArrange"
                        anchors.verticalCenter: parent.verticalCenter
                        size: "sm"
                        variant: "tonal"
                        text: qsTr("Arrange…")
                        onClicked: {
                            const sheet = monitorsSheet.load()
                            sheet.show(deviceCard.deviceId)
                        }
                    }
                }
            }
            ListRow {
                objectName: "besideZoneLengthRow"
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                visible: !platformExcluded && deviceCard.isBeside
                    && deviceCard.besideZonePosition !== "whole" && deviceCard.besideZonePosition !== "own"
                title: deviceCard.isLevel ? qsTr("Zone width") : qsTr("Zone height")
                Segmented {
                    objectName: "besideZoneHeight"
                    options: [15, 25, 50, 75].map(n => ({ value: String(n), label: qsTr("%1%").arg(n) }))
                    value: String(deviceCard.besideZoneHeight)
                    onPicked: (height) => {
                        deviceCard.saveBeside({ zoneHeight: Number(height) })
                        Preferences.previewBesideZone(deviceCard.deviceId)
                    }
                }
            }
            // How long to push against the edge before the mouse crosses over (#1411).
            Divider {
                width: parent.width
                visible: settingsLogic.sendsMouse && deviceCard.isBeside
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.history
                title: qsTr("Edge delay")
                readonly property string howLong: qsTr("How long to push against the edge.")
                description: deviceCard.isLevel && deviceCard.besideDwellMs > 0 && deviceCard.besideDwellMs < 300
                    ? howLong + "\n" + qsTr("Longer over a maximized window or the taskbar, so you can reach what's there.")
                    : howLong
                Row {
                    spacing: 10
                    Txt {
                        id: dwellText
                        objectName: "besideDwellText"
                        anchors.verticalCenter: parent.verticalCenter
                        // As wide as its widest text, so the slider stays put while it's dragged.
                        width: Math.ceil(Math.max(dwellMetrics.advanceWidth(qsTr("Instant")),
                                                  dwellMetrics.advanceWidth(qsTr("%1 s").arg("2.0")))) + 2
                        horizontalAlignment: Text.AlignRight
                        role: "bodySmall"
                        muted: true
                        text: dwellSlider.valueText
                        FontMetrics { id: dwellMetrics; font: dwellText.font }
                    }
                    ValueSlider {
                        id: dwellSlider
                        objectName: "besideDwellSlider"
                        anchors.verticalCenter: parent.verticalCenter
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
            }
            // Which key is which on a Mac (Discussion #432). From another Mac
            // they are what they are.
            Divider {
                width: parent.width
                visible: settingsLogic.sendsMouse && !page.onMac && deviceCard.isBeside && deviceCard.isMac
            }
            ListRow {
                objectName: "besideMacKeysRow"
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse || page.onMac || !deviceCard.isMac
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.keyboard
                title: qsTr("Keys on that Mac")
                description: deviceCard.macKeys === "mac"
                    ? qsTr("In the same places as on a Mac's keyboard: Ctrl is Control, Win is Option and Alt is Command.")
                    : deviceCard.macKeys === "own"
                    ? qsTr("Pick what each key is there.")
                    : qsTr("Ctrl is Command, Win is Control and Alt is Option, so Ctrl+C copies there too.")
                Segmented {
                    objectName: "besideMacKeys"
                    options: [
                        { value: "windows", label: qsTr("As on Windows") },
                        { value: "mac", label: qsTr("As on a Mac") },
                        { value: "own", label: qsTr("Your own") }
                    ]
                    value: deviceCard.macKeys
                    onPicked: (keys) => deviceCard.saveBeside({ macKeys: keys })
                }
            }
            Repeater {
                // The names on the keys, the same in every language.
                model: [
                    { option: "macCtrl", name: "Ctrl", usual: "command" },
                    { option: "macWin", name: "Win", usual: "control" },
                    { option: "macAlt", name: "Alt", usual: "option" }
                ]
                ListRow {
                    id: macKeyRow
                    required property var modelData
                    width: deviceCard.width
                    readonly property bool platformExcluded: !settingsLogic.sendsMouse || page.onMac || !deviceCard.isMac
                        || deviceCard.macKeys !== "own"
                    visible: !platformExcluded && deviceCard.isBeside
                    subRow: true
                    title: modelData.name
                    Segmented {
                        objectName: "beside:" + macKeyRow.modelData.option
                        options: [
                            { value: "command", label: "Command" },
                            { value: "control", label: "Control" },
                            { value: "option", label: "Option" }
                        ]
                        value: deviceCard.besideOpts[macKeyRow.modelData.option] || macKeyRow.modelData.usual
                        onPicked: (key) => deviceCard.saveBeside({ [macKeyRow.modelData.option]: key })
                    }
                }
            }
            // The other way round: a Mac's own keys on a PC (#1807).
            Divider {
                width: parent.width
                visible: pcKeysRow.visible
            }
            ListRow {
                id: pcKeysRow
                objectName: "besidePcKeysRow"
                width: parent.width
                property bool fromAMac: page.onMac
                readonly property bool asOnAPc: deviceCard.besideOpts.pcKeys === "pc"
                readonly property bool platformExcluded: !settingsLogic.sendsMouse || !fromAMac || !deviceCard.isPc || deviceCard.isMac
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.keyboard
                title: qsTr("Keys on that PC")
                description: asOnAPc
                    ? qsTr("In the same places as on a PC's keyboard: Control is Ctrl, Option is Win and Command is Alt.")
                    : qsTr("Command is Ctrl, Control is Win and Option is Alt, so Command+C copies there too.")
                Segmented {
                    objectName: "besidePcKeys"
                    options: [
                        { value: "mac", label: qsTr("As on a Mac") },
                        { value: "pc", label: qsTr("As on a PC") }
                    ]
                    value: pcKeysRow.asOnAPc ? "pc" : "mac"
                    onPicked: (keys) => deviceCard.saveBeside({ pcKeys: keys })
                }
            }
            // Left-button drag scrolls like a finger swipe on the phone's screen (#1070).
            Divider {
                width: parent.width
                visible: settingsLogic.sendsMouse && deviceCard.isBeside && !deviceCard.isPc
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                visible: !platformExcluded && deviceCard.isBeside && !deviceCard.isPc
                iconPath: StrokeIcons.settingsPointer
                title: qsTr("Drag with left button to scroll")
                description: qsTr("Dragging scrolls like a finger instead of like a mouse.")
                Toggle {
                    objectName: "besideDragToScrollToggle"
                    label: qsTr("Drag with left button to scroll")
                    checked: deviceCard.besideDragToScroll
                    onToggled: (on) => deviceCard.saveBeside({ dragToScroll: on })
                }
            }
            // The PC's cursor out of sight while the mouse is over there (#1329).
            // macOS lets only the app in front hide it: there it waits at the right edge.
            Divider {
                width: parent.width
                visible: settingsLogic.sendsMouse && deviceCard.isBeside
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                visible: !platformExcluded && deviceCard.isBeside
                description: page.onMac
                    ? qsTr("On a Mac it waits at the right edge of the screen, almost out of sight.")
                    : ""
                iconPath: StrokeIcons.eyeOff
                title: deviceCard.isPc
                    ? qsTr("Hide this PC's pointer while it's on that PC")
                    : qsTr("Hide the PC pointer while it's on the phone")
                Toggle {
                    label: deviceCard.isPc
                        ? qsTr("Hide this PC's pointer while it's on that PC")
                        : qsTr("Hide the PC pointer while it's on the phone")
                    checked: Preferences.hideCursorOnPhone
                    onToggled: (on) => Preferences.hideCursorOnPhone = on
                }
            }
            SecureDesktopControlRow {
                deviceId: deviceCard.deviceId
                isPc: deviceCard.isPc
                width: parent.width
            }
            // For every device beside this PC (Discussion #432).
            Divider {
                width: parent.width
                visible: settingsLogic.sendsMouse && deviceCard.isBeside
            }
            ListRow {
                width: parent.width
                readonly property bool platformExcluded: !settingsLogic.sendsMouse
                visible: !platformExcluded && deviceCard.isBeside
                iconPath: StrokeIcons.settingsPointer
                title: qsTr("Keep the mouse on this PC")
                description: qsTr("Another PC's mouse can still come over here.")
                Toggle {
                    objectName: "besideMouseStays"
                    label: qsTr("Keep the mouse on this PC")
                    checked: Preferences.mouseStaysHere
                    onToggled: (on) => Preferences.mouseStaysHere = on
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
                text: qsTr("You can switch back any time in Appearance.")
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
        property bool keepNamesEdited: false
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
        // Where each phone folder goes on this PC, in the order of phoneFolders.
        readonly property var pcFolders: Preferences.folderSyncRulesJson.length >= 0
            ? JSON.parse(FolderSync.foldersFor(phoneId, editId, JSON.stringify(phoneFolders), pcBase, keepNames)) : []
        function pcFolderFor(folder) { return pcFolders[phoneFolders.indexOf(folder)] || "" }
        // Why these can't sync beside the folders synced already, if they can't.
        readonly property string folderProblem: Preferences.folderSyncRulesJson.length >= 0
            ? FolderSync.problem(phoneId, editId, JSON.stringify(phoneFolders), JSON.stringify(pcFolders), mode) : ""
        // The rule's phone, which may not be paired any more: then another is picked.
        property string rulePhone: ""
        readonly property var phones: JSON.parse(FolderSync.phones || "[]")
        readonly property bool phoneGone: editId.length > 0 && !phones.some(p => p.id === rulePhone)
        readonly property bool ready: phoneFolders.length > 0
            && phoneFolders.every(f => pcFolderFor(f).length > 0)
            && (editId.length > 0 ? phoneFolders.length === 1 : true)
            && (!phoneGone || phones.some(p => p.id === phoneId))
            && ignoreError.length === 0
            && folderProblem.length === 0
        cardWidth: 480

        function applyDefaultKeepNames() {
            if (!keepNamesEdited && editId.length === 0)
                keepNames = !(mode === "one_way_pc_to_phone" && phoneFolders.length <= 1)
        }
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
            keepNamesEdited = false
            picked = []
            typed = ""
            phoneFolderInput.text = ""
            open()
        }
        function openToEdit(rule) {
            stopBrowsing()
            rulePhone = rule.phoneId
            editId = rule.id
            phoneId = phoneGone && phones.length === 1 ? phones[0].id : rulePhone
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
            keepNamesEdited = false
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
                applyDefaultKeepNames()
            }
        }
        function togglePhoneFolder(folder) {
            const at = picked.indexOf(folder)
            if (editId.length > 0) {
                picked = [folder]
            } else if (at >= 0) {
                picked = picked.filter(f => f !== folder)
                applyDefaultKeepNames()
            } else {
                picked = picked.concat([folder])
                applyDefaultKeepNames()
            }
        }

        Column {
            width: parent.width
            spacing: 12
            Glides {}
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

            Txt {
                visible: sheet.phoneGone
                text: sheet.phones.length > 0 ? qsTr("Sync with") : qsTr("Pair a phone to sync this folder with.")
                role: "label"
            }
            Flow {
                objectName: "folderSyncPhones"
                width: parent.width
                spacing: 6
                visible: sheet.phoneGone && sheet.phones.length > 0
                Repeater {
                    model: sheet.phoneGone ? sheet.phones : []
                    delegate: Chip {
                        required property var modelData
                        objectName: "folderSyncPhone:" + modelData.id
                        text: modelData.name
                        interactive: true
                        selected: sheet.phoneId === modelData.id
                        onClicked: sheet.phoneId = modelData.id
                    }
                }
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
                Field {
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
                            sheet.applyDefaultKeepNames()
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
                description: qsTr("Each gets its own folder in the one you chose.")
                Toggle {
                    objectName: "folderSyncKeepNames"
                    label: qsTr("Keep each folder's name")
                        checked: sheet.keepNames
                        onToggled: (on) => {
                            sheet.keepNamesEdited = true
                            sheet.keepNames = on
                        }
                }
            }
            // Where each goes, when there's more than one or a name is added, and always when the
            // PC's files go to the phone.
            Column {
                width: parent.width
                spacing: 2
                    objectName: "folderSyncPreview"
                    visible: sheet.phoneFolders.length > 1 || (sheet.phoneFolders.length === 1
                        && (sheet.mode === "one_way_pc_to_phone" || (sheet.pcBase.length > 0 && sheet.keepNames)))
                Repeater {
                        model: sheet.phoneFolders
                    delegate: Txt {
                        required property string modelData
                        objectName: "folderSyncPreview:" + modelData
                        width: parent.width
                        role: "caption"
                        muted: true
                        elide: Text.ElideMiddle
                            text: modelData + (sheet.mode === "two_way" ? "  ⇄  " : sheet.mode === "one_way_pc_to_phone" ? "  ←  " : "  →  ") + sheet.pcFolderFor(modelData)
                    }
                }
            }

            Segmented {
                objectName: "folderSyncMode"
                options: [
                    { value: "one_way_phone_to_pc", label: qsTr("Phone to PC") },
                    { value: "one_way_pc_to_phone", label: qsTr("PC to phone") },
                    { value: "two_way", label: qsTr("Both ways") }
                ]
                    value: sheet.mode
                    onPicked: (v) => {
                        sheet.mode = v
                        sheet.applyDefaultKeepNames()
                    }
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                    text: sheet.mode === "one_way_pc_to_phone"
                    ? qsTr("Copies new and changed files from the PC to the phone. Nothing is deleted.")
                        : sheet.mode === "two_way"
                    ? qsTr("Copies changes both ways. If a file changed on both sides, both versions are kept.")
                    : qsTr("Copies new and changed files from the phone to the PC.")
            }

            ListRow {
                width: parent.width
                    visible: sheet.mode !== "one_way_pc_to_phone"
                    title: sheet.mode === "two_way" ? qsTr("Also remove deleted files") : qsTr("Also remove from the PC")
                    description: sheet.mode === "two_way"
                    ? qsTr("A file you delete on one side is deleted on the other. The PC uses the Recycle Bin, and keeps the file if its drive has none. The phone moves photos and videos to its trash if it has one. Other files are gone for good.")
                    : qsTr("A synced file you delete on the phone goes to the PC's Recycle Bin. It stays if its drive has none.")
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
                text: qsTr("One pattern per line, as in .gitignore, like build/ or *.tmp. Ignored files don't sync and are never deleted.")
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
                    FieldArea {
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
                description: qsTr("Files and folders that start with a dot, like .env.")
                Toggle {
                    objectName: "folderSyncIncludeDotfiles"
                    label: qsTr("Include dotfiles")
                    checked: sheet.includeDotfiles
                    onToggled: (on) => sheet.includeDotfiles = on
                }
            }

            Txt {
                objectName: "folderSyncProblem"
                width: parent.width
                visible: sheet.folderProblem.length > 0
                wrapMode: Text.WordWrap
                role: "caption"
                color: Theme.error
                text: sheet.folderProblem
            }

            Row {
                anchors.right: parent.right
                spacing: 10
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                        objectName: "folderSyncSave"
                        text: sheet.editId.length > 0 ? qsTr("Save")
                            : sheet.phoneFolders.length > 1 ? qsTr("Add %n folders", "", sheet.phoneFolders.length)
                        : qsTr("Add")
                        enabled: sheet.ready
                    onClicked: {
                        if (sheet.editId.length > 0) {
                            const folder = sheet.phoneFolders[0]
                            if (sheet.phoneId !== sheet.rulePhone)
                                FolderSync.setPhone(sheet.editId, sheet.phoneId)
                            Preferences.updateFolderSyncRule(sheet.editId, folder, sheet.pcFolderFor(folder),
                                                             sheet.mode, sheet.removeDeleted,
                                                             sheet.ignorePatternsText, sheet.includeDotfiles)
                        } else {
                            // As shown now: each one added changes what the next would get.
                            const places = sheet.phoneFolders.map((f, i) => [f, sheet.pcFolders[i]])
                            for (const [folder, place] of places)
                                Preferences.addFolderSyncRule(sheet.phoneId, folder, place,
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
            Glides {}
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
                text: qsTr("Couldn't use this network interface.")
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
        id: ownPopupAppsSheet
        OwnPopupAppsSheet {}
    }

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
        // Still asking the system which it has.
        property bool looking: false
        function show() {
            networks = []
            looking = true
            open()
            AppController.findWifiNetworks()
        }
        Connections {
            target: AppController
            function onWifiNetworksFound(networks) {
                sheet.networks = JSON.parse(networks || "[]")
                sheet.looking = false
            }
        }
        cardWidth: 420
        Column {
            width: parent.width
            spacing: 12
            Glides {}
            Txt { width: parent.width; text: qsTr("Phone's hotspot network"); role: "headline"; wrapMode: Text.WordWrap }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                visible: !sheet.looking
                muted: true
                text: Qt.platform.os === "linux"
                        ? (sheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Your system keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from your system Wi-Fi list first."))
                        : (sheet.networks.length > 0
                        ? qsTr("Wi-Fi networks this PC has joined before. Windows keeps their passwords; NectarLink never sees them.")
                        : qsTr("This PC hasn't saved any Wi-Fi networks yet. Join the phone's hotspot once from Windows' Wi-Fi list first."))
            }
            Spinner {
                anchors.horizontalCenter: parent.horizontalCenter
                visible: sheet.looking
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

    // The monitors, and the devices around them (#1807).
    OnDemand {
        id: monitorsSheet
        MonitorsSheet {
            onMac: page.onMac
            devices: settingsLogic.devices.filter((d) => {
                void settingsLogic.revision
                return d.role !== "pc" || Preferences.besidePlaces.indexOf(d.id) >= 0 || AppController.peerTakesPointer(d.id)
            })
        }
    }

    OnDemand {
        id: languageSheet
        LanguageSheet { languages: page.languages }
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
                Field {
                    id: fontSearch
                    anchors.left: fontSearchIcon.right
                    anchors.leftMargin: 10
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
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
                    hint: qsTr("Search fonts")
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
        // Not while some of it is selected, to be copied: new text would drop that.
        function refresh() {
            if (logText.selectedText.length === 0)
                Diagnostics.findLog(logFilter.text)
        }
        Connections {
            target: Diagnostics
            function onLogFound(filter, text) {
                if (filter === logFilter.text && logText.selectedText.length === 0)
                    sheet.text = text
            }
        }
        // A moment after the last letter, not at each.
        Timer {
            id: filterDelay
            interval: 150
            onTriggered: Diagnostics.findLog(logFilter.text)
        }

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
                    width: parent.width - liveLog.width - liveLabel.width - 2 * parent.spacing
                    height: 36
                    radius: Theme.graphite ? Theme.radiusSm : height / 2
                    color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
                    border.width: logFilter.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
                    border.color: logFilter.activeFocus ? Theme.primary : Theme.outlineVariant
                    Field {
                        id: logFilter
                        anchors.fill: parent
                        anchors.leftMargin: 14
                        anchors.rightMargin: 14
                        verticalAlignment: TextInput.AlignVCenter
                        Accessible.name: qsTr("Show only lines with")
                            onTextChanged: {
                                logText.deselect()
                                filterDelay.restart()
                            }
                        hint: qsTr("Only lines with…")
                    }
                }
                Txt {
                    id: liveLabel
                    anchors.verticalCenter: parent.verticalCenter
                    role: "body"
                    text: qsTr("Show new lines")
                    TapHandler { onTapped: liveLog.flip() }
                }
                Toggle {
                    id: liveLog
                    anchors.verticalCenter: parent.verticalCenter
                    label: liveLabel.text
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
        id: callSpeakerSheet
        Sheet {
            id: sheet
            // The system's choices, then this PC's outputs, as the Calls section's row lists them.
            readonly property var speakers: {
                const all = [{ id: "", name: qsTr("System default") }]
                if (PhoneCall.callsDevice.length > 0)
                    all.push({ id: PhoneCall.callsDevice, name: qsTr("Windows' device for calls") })
                try { return all.concat(JSON.parse(PhoneCall.callSpeakers)) } catch (e) { return all }
            }
            cardWidth: 440
            Column {
                width: parent.width
                spacing: 12
                Txt { width: parent.width; text: qsTr("Speaker for calls"); role: "headline"; wrapMode: Text.WordWrap }
                Txt {
                    width: parent.width
                    muted: true
                    wrapMode: Text.WordWrap
                    text: qsTr("If the one you choose isn't there, the call stays on your phone.")
                }
                Repeater {
                    model: sheet.speakers
                    delegate: Button {
                        required property var modelData
                        readonly property bool chosen: modelData.id === PhoneCall.callSpeaker
                        width: parent.width
                        variant: chosen ? "tonal" : "text"
                        iconPath: chosen ? Icons.check : Icons.speaker
                        text: modelData.name
                        onClicked: {
                            PhoneCall.chooseCallSpeaker(modelData.id)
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
        id: micSetupSheet
        Sheet {
            id: micPanel
            cardWidth: 460
            property bool removing: false
            onOpenedChanged: if (opened) removing = false
            readonly property bool missing: PhoneMic.micSetup === "missing"
            readonly property bool ready: ["named", "stock", "custom"].indexOf(PhoneMic.micSetup) >= 0
            readonly property bool selected: ready && PhoneMic.micRender !== "" && PhoneMic.micRender === PhoneMic.output
            function run(action) {
                close()
                PhoneMic.micAction(action)
            }
            Column {
                width: parent.width
                spacing: 14
                Txt {
                    width: parent.width
                    text: micPanel.removing ? qsTr("Remove VB-CABLE?") : qsTr("Microphone for other apps")
                    role: "headline"
                    wrapMode: Text.WordWrap
                }
                Txt {
                    width: parent.width
                    muted: true
                    wrapMode: Text.WordWrap
                    text: micPanel.removing
                        ? qsTr("This removes the virtual microphone for all apps on this PC. Windows will ask for administrator approval. Restart your PC after removal.")
                        : micPanel.missing
                        ? qsTr("Download and install VB-CABLE to use your phone in other apps. Windows asks for administrator approval. Restart your PC after installation.")
                        : PhoneMic.micSetup === "restart" ? qsTr("Restart Windows to finish setup.")
                        : !micPanel.ready ? qsTr("Check VB-CABLE in Windows sound settings.")
                        : micPanel.selected ? qsTr("Select %1 as the microphone in your app.").arg(PhoneMic.micInput)
                        : qsTr("Use %1").arg(PhoneMic.micInput)
                }
                Txt {
                    width: parent.width
                    muted: true
                    visible: micPanel.missing && !micPanel.removing
                    wrapMode: Text.WordWrap
                    text: qsTr("Its microphone is then called NectarLink Microphone.")
                }
                // VB-Audio asks for this wherever its cable is offered.
                Txt {
                    objectName: "micLicence"
                    width: parent.width
                    muted: true
                    visible: !micPanel.removing
                    wrapMode: Text.WordWrap
                    text: qsTr("VB-CABLE is donationware by VB-Audio, and all donations are welcome. Using it at work needs a license from VB-Audio.")
                }
                Column {
                    width: parent.width
                    spacing: 4
                    visible: !micPanel.removing
                    Button {
                        text: "www.vb-cable.com"
                        variant: "text"
                        iconPath: Icons.openExternal
                        onClicked: Links.open("vbCable")
                    }
                    Button {
                        visible: !micPanel.missing
                        variant: "text"
                        text: qsTr("Sound settings")
                        iconPath: Icons.openExternal
                        onClicked: Qt.openUrlExternally("ms-settings:sound")
                    }
                    // Not from NectarLink: other apps may need it, so it's Windows' to remove.
                    Button {
                        objectName: "micInstalledApps"
                        visible: !micPanel.missing && !PhoneMic.micRemovable && PhoneMic.micSetup !== ""
                        variant: "text"
                        text: qsTr("Installed apps")
                        iconPath: Icons.openExternal
                        onClicked: Qt.openUrlExternally("ms-settings:appsfeatures")
                    }
                    Button {
                        objectName: "micRename"
                        width: Math.min(implicitWidth, parent.width)
                        wraps: true
                        visible: PhoneMic.micSetup === "stock" || PhoneMic.micSetup === "named"
                        enabled: PhoneMic.phase === "off"
                        variant: "outline"
                        text: qsTr("Rename to %1").arg(PhoneMic.micSetup === "stock" ? "NectarLink Microphone" : "CABLE Output")
                        onClicked: micPanel.run(PhoneMic.micSetup === "stock" ? "rename" : "restore")
                    }
                    Button {
                        objectName: "micRemove"
                        visible: PhoneMic.micRemovable
                        enabled: !PhoneMic.setupBusy && PhoneMic.phase === "off"
                        width: Math.min(implicitWidth, parent.width)
                        wraps: true
                        variant: "text"
                        text: qsTr("Remove VB-CABLE")
                        onClicked: micPanel.removing = true
                    }
                }
                Flow {
                    anchors.right: parent.right
                    width: Math.min(parent.width, micCancel.implicitWidth + micConfirm.implicitWidth + spacing)
                    spacing: 8
                    Button {
                        id: micCancel
                        objectName: "micSetupCancel"
                        variant: "text"
                        text: micPanel.missing || micPanel.removing ? qsTr("Cancel") : qsTr("Close")
                        onClicked: micPanel.close()
                    }
                    Button {
                        id: micConfirm
                        objectName: "micSetupConfirm"
                        width: Math.min(implicitWidth, parent.width)
                        wraps: true
                        enabled: !PhoneMic.setupBusy && PhoneMic.phase === "off"
                            && (micPanel.removing ? PhoneMic.micRemovable : !micPanel.selected || PhoneMic.device !== "")
                        variant: micPanel.removing ? "danger" : "fill"
                        text: micPanel.removing ? qsTr("Remove VB-CABLE")
                            : micPanel.missing ? qsTr("Install VB-CABLE")
                            : !micPanel.ready ? qsTr("Refresh")
                            : micPanel.selected ? qsTr("Test") : qsTr("Use microphone")
                        onClicked: {
                            if (micPanel.removing) {
                                micPanel.run("remove")
                            } else if (micPanel.selected) {
                                micPanel.close()
                                PhoneMic.start(PhoneMic.device)
                            } else {
                                micPanel.run(micPanel.missing ? "install" : micPanel.ready ? "use" : "refresh")
                            }
                        }
                    }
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
        // This phone answers this PC's administrator prompts: that goes too.
        readonly property bool answersPrompts: Qt.platform.os === "windows" && deviceId.length > 0
                                               && AppController.togglesRevision >= 0
                                               && AppController.secureDesktopEnabled(deviceId)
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
            Txt {
                objectName: "unpairPromptsNote"
                width: parent.width
                visible: sheet.answersPrompts
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("This phone can also answer this PC's administrator prompts. That ends too, and Windows asks for permission.")
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                    variant: "danger"
                    text: qsTr("Unpair")
                    onClicked: {
                            if (sheet.answersPrompts)
                                AppController.setSecureDesktopEnabled(sheet.deviceId, false)
                            AppController.unpair(sheet.deviceId)
                            sheet.close()
                        }
                    }
                }
            }
        }
    }

    // Settings, Updates: the version before said what it could do with the data.
    Connections {
        target: Updater
        function onGoBackAsked(keeps) {
            goBackSheet.load().keeps = keeps
            goBackSheet.open()
        }
    }
    OnDemand {
        id: goBackSheet
        GoBackSheet {}
    }

    // Asks before clearing one kind of history: it can't be brought back.
    OnDemand {
        id: clearOneSheet
        ConfirmSheet {}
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
                text: qsTr("Clear all local history and caches?")
                role: "headline"
                wrapMode: Text.WordWrap
            }
            Txt {
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                muted: true
                text: qsTr("Deletes clipboard history with pinned clips, Timeline, chat notes, notification history, cached messages, photo thumbnails and transfer history on this PC, and copied items and links waiting to be sent. Chats from apps can't be read again. Paired devices, settings and downloaded files stay.")
            }
            Row {
                anchors.right: parent.right
                spacing: 10
                    Button { variant: "text"; text: qsTr("Cancel"); onClicked: sheet.close() }
                Button {
                    variant: "danger"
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
