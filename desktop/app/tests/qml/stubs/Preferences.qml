// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Preferences in QML tests: Bloom, light.
QtObject {
    property string theme: "bloom"
    property string uiLanguage: "en"
    property string colorMode: "light"
    property bool amoled: false
    property bool enterSends: false
    property bool enterSendsAsked: false
    property bool markReadOnPhone: false
    property bool openNotificationsInApp: false
    property bool appIconBadge: true
    property bool showChatAppsInMessages: true
    property bool starPromptDone: false
    property bool starPromptUpdated: false
    property int starPromptMinutes: 0
    property bool communityPromptDone: false
    property bool communityPromptDue: false
    property int communityPromptCount: 0
    property bool quietWhenLocked: false
    property bool notificationBadgeAll: false
    property int uiScale: 100
    property int textSize: 100
    property string fontFamily: ""
    property string textRendering: "auto"
    property string reduceMotion: "system"
    property string phonePicture: "theme"
    property bool defaultNativeText: false
    property string systemFont: "Stub System Font"
    property var stubFontFamilies: []
    function fontFamilies() { return JSON.stringify(stubFontFamilies) }
    property bool combMotion: false
    property bool smoothMotion: true
    property bool systemTitleBar: false
    property string firstPhoneOff: ""
    property bool backdrop: true
    property string fluentBackdrop: "mica"
    property string seed: ""
    property string commandPaletteHotkey: ""
    property bool streamPcAudioToPhone: false
    property string mediaTime: "remaining"
    property bool exclusivePlayback: false
    property bool discordPresence: false
    property bool discordCover: false
    // Whether the app has a Discord application id (#925).
    property bool stubDiscordAvailable: false
    function discordPresenceAvailable() { return stubDiscordAvailable }
    property string mediaView: "player"
    property string mediaLayout: "compact"
    property bool mediaShowOpenApp: true
    property bool mediaActiveAtBottom: false
    property bool mediaSolidColour: false
    property string mediaPlayerOrder: "auto"
    property string mediaPlayerCustomOrder: "[]"
    property bool nectarIsland: true
    property bool nectarIslandCalls: true
    property bool nectarIslandMedia: true
    property string nectarIslandEdge: "top"
    property string nectarIslandPosition: "center"
    property bool nectarIslandStepAside: true
    property string nectarIslandLook: "dark"
    property bool nectarIslandPcMedia: false
    property bool nectarIslandNotifications: true
    property bool nectarIslandTransfers: true
    property int nectarIslandSize: 100
    property string nectarIslandShow: "activity"
    property bool nectarIslandSmall: false
    property bool menuBarStatus: true
    property string trayLeftClick: "open"
    property string trayDoubleClick: "open"
    property string trayMiddleClick: "none"
    property string trayMiddleDoubleClick: "none"
    property string trayWheel: "none"
    property string trayHover: "off"
    property bool mediaTray: false
    property bool mediaTrayKeep: false
    property string mediaTrayHover: "flyout"
    property string mediaTrayWheel: "none"
    property string mediaTrayLeftClick: "play_pause"
    property string mediaTrayDoubleClick: "play_pause"
    property string mediaTrayMiddleClick: "next"
    property string mediaTrayMiddleDoubleClick: "previous"
    property int skipSeconds: 10
    property string callMedia: "pause"
    property bool callMediaSkipQuiet: true
    property string notificationMedia: "nothing"
    property int ownPopupSeconds: 0
    property string newSettings: "[]"
    property var seenSections: []
    function markNewSettingsSeen(section) { seenSections = seenSections.concat([section]) }
    function folderSyncShown() {}
    // Apps pinned to the top of the Apps page (#477), by device.
    property int pinsRevision: 0
    property var pins: ({})
    // Every phone's pinned apps while they're shared (#1628), otherwise null.
    property var sharedPins: null
    function pinsAppsEverywhere() { return sharedPins !== null }
    function setPinsAppsEverywhere(on) {
        if (on === pinsAppsEverywhere())
            return
        if (on) {
            const all = []
            Object.keys(pins).forEach(d => pins[d].forEach(k => { if (all.indexOf(k) < 0) all.push(k) }))
            sharedPins = all
        } else {
            const next = {}
            Object.keys(pins).forEach(d => next[d] = sharedPins)
            pins = next
            sharedPins = null
        }
        pinsRevision++
    }
    function pinnedApps(device) { return JSON.stringify(sharedPins || pins[device] || []) }
    function setAppPinned(device, key, on) {
        if (sharedPins) {
            const rest = sharedPins.filter(k => k !== key)
            sharedPins = on ? rest.concat([key]) : rest
            pinsRevision++
            return
        }
        const next = Object.assign({}, pins)
        const list = (next[device] || []).filter(k => k !== key)
        next[device] = on ? list.concat([key]) : list
        pins = next
        pinsRevision++
    }
    function movePinnedApp(device, key, to) {
        const list = (sharedPins || pins[device] || []).slice()
        const from = list.indexOf(key)
        const at = list.indexOf(to)
        if (from < 0 || at < 0 || from === at)
            return
        list.splice(from, 1)
        list.splice(at, 0, key)
        if (sharedPins)
            sharedPins = list
        else
            pins = Object.assign({}, pins, { [device]: list })
        pinsRevision++
    }
    // Settings to a file and back (#1607): what checking a file answers, and the calls.
    property string settingsFileReport: '{"ok":true,"error":"","applied":3,"changed":2,"skipped":[],"excluded":0}'
    property var settingsExports: []
    property var settingsImports: []
    function exportSettings(url) { settingsExports = settingsExports.concat([url]) }
    signal settingsFileChecked(string url, string report)
    // Off: the file's folder hasn't answered yet.
    property bool settingsFileAnswers: true
    function checkSettingsFile(url) { if (settingsFileAnswers) settingsFileChecked(url, settingsFileReport) }
    function importSettings(url) { settingsImports = settingsImports.concat([url]) }
    // Apps hidden from the Apps page, and phones whose page leaves out turned-off apps (#1606).
    property var hidden: ({})
    property var hideOff: ({})
    // Every phone's hidden apps while they're shared (#1628), otherwise null.
    property var sharedHidden: null
    function hidesAppsEverywhere() { return sharedHidden !== null }
    function setHidesAppsEverywhere(on) {
        if (on === hidesAppsEverywhere())
            return
        if (on) {
            const all = []
            Object.keys(hidden).forEach(d => hidden[d].forEach(k => { if (all.indexOf(k) < 0) all.push(k) }))
            sharedHidden = all
        } else {
            const next = {}
            Object.keys(hidden).forEach(d => next[d] = sharedHidden)
            hidden = next
            sharedHidden = null
        }
        pinsRevision++
    }
    function hiddenApps(device) { return JSON.stringify(sharedHidden || hidden[device] || []) }
    function setAppHidden(device, key, on) {
        if (sharedHidden) {
            const rest = sharedHidden.filter(k => k !== key)
            sharedHidden = on ? rest.concat([key]) : rest
            pinsRevision++
            return
        }
        const next = Object.assign({}, hidden)
        const list = (next[device] || []).filter(k => k !== key)
        next[device] = on ? list.concat([key]) : list
        hidden = next
        pinsRevision++
    }
    // Groups of apps that open together (#1085).
    property var groups: []
    function appGroups() { return JSON.stringify(groups) }
    function saveAppGroup(id, device, name, apps) {
        const group = { id: id || "g" + (groups.length + 1), device: device, name: name, apps: JSON.parse(apps) }
        groups = id ? groups.map(g => g.id === id ? group : g) : groups.concat([group])
        pinsRevision++
        return group.id
    }
    function removeAppGroup(id) {
        groups = groups.filter(g => g.id !== id)
        pinsRevision++
    }
    function hideOffApps(device) { return hideOff[device] === true }
    function setHideOffApps(device, on) {
        const next = Object.assign({}, hideOff)
        next[device] = on
        hideOff = next
        pinsRevision++
    }
    property string settingsLayout: "sidebar"
    property bool settingsLayoutOffer: false
    property var layoutAnswers: []
    function answerSettingsLayoutOffer(tryIt) {
        layoutAnswers = layoutAnswers.concat([tryIt])
        settingsLayoutOffer = false
        if (tryIt)
            settingsLayout = "one_page"
    }
    property bool hideFromScreenCapture: false
    property bool hideFromScreenCaptureSupported: false
    property bool clearPhotoThumbnailsOnDisconnect: false
    property bool iphonePhotosAsJpeg: false
    property bool rightClickLongPress: false
    property bool mirrorMouse: false
    property bool phoneDesktop: false
    property string mirrorBackHotkey: ""
    property string mirrorHomeHotkey: ""
    property string mirrorRecentsHotkey: ""
    property string mirrorNotificationsHotkey: ""
    property bool hideMirrorToolbar: false
    property bool mirrorToolbarBottom: false
    property bool mirrorToolbarLeft: false
    property bool mirrorToolbarOutside: false
    property string mirrorToolbarLayout: "top"
    property bool closeToTray: true
    property bool closeChoiceMade: false
    property bool hideTrayIcon: false

    // ---- Home layouts (#476) ----
    // A small stand-in for home_layout.rs: enough rules for the page's menu,
    // keys, drags and undo to be checked here. The rules themselves are
    // tested in Rust. `homeOps` is every change the page asked for. The
    // layout is free-form, as the PC's is: on a 12-column grid, cards in
    // order, each with its first column (x) and span (w).
    readonly property var homeCatalogData: ({
        cards: [
            { id: "device", sizes: ["s", "m", "l"], wide: true, hideable: false, autoHide: false, items: [] },
            { id: "nowPlaying", sizes: ["s", "m", "l"], wide: true, hideable: true, autoHide: true, items: [] },
            { id: "quickActions", sizes: ["s", "m", "l"], wide: true, hideable: true, autoHide: false,
              items: ["mirror", "sendFiles", "sendClipboard", "findPhone"] },
            { id: "notifications", sizes: ["s", "m", "l"], wide: true, hideable: true, autoHide: false, items: [] },
            { id: "chat", sizes: ["s", "m", "l"], wide: false, hideable: true, autoHide: false, items: [] },
            { id: "typeOnPhone", sizes: ["s", "m"], wide: false, hideable: true, autoHide: false, items: [] },
            // The live cards: there only while something is going on. Not
            // in this default, as in a layout saved before they could be
            // arranged; tst_homelivecards gives a phone the layout Rust
            // loads that as, with them at the top.
            { id: "call", sizes: ["m"], wide: true, hideable: false, autoHide: false, items: [] },
            { id: "webcam", sizes: ["s", "m"], wide: true, hideable: false, autoHide: false, items: [] },
            { id: "transfers", sizes: ["s", "m"], wide: true, hideable: false, autoHide: false, items: [] }
        ],
        default: {
            v: 1, columns: 2, weights: { "2": [3, 2], "3": [2, 1, 1] }, grid: 12,
            cards: [
                { id: "device", lane: 0, size: "m", x: 0, w: 7 },
                { id: "chat", lane: 1, size: "m", x: 7, w: 5 },
                { id: "nowPlaying", lane: 0, size: "m", autoHide: true, x: 0, w: 7 },
                { id: "quickActions", lane: 0, size: "m", items: ["mirror", "sendFiles", "sendClipboard"], x: 0, w: 7 },
                { id: "typeOnPhone", lane: 1, size: "s", x: 7, w: 5 },
                { id: "notifications", lane: 0, size: "m", x: 0, w: 7 }
            ]
        },
        maxLanes: 3, laneMinWidth: 300, gutter: 16, gridColumns: 12, cardMinWidth: 240
    })
    property int homeLayoutRevision: 0
    property bool homeCanUndo: false
    property bool homeCanRedo: false
    property var homeLayouts: ({})
    property var homeOps: []
    property var homeUndoStack: []
    property var homeRedoStack: []
    property var homeSessionStart: null
    property var homeEndedSession: null
    property var homeUsedForAll: null

    function resetHomeStub() {
        homeLayouts = ({})
        homeOps = []
        homeUndoStack = []
        homeRedoStack = []
        homeSessionStart = null
        homeEndedSession = null
        homeUsedForAll = null
        homeChanged()
    }
    function homeChanged() {
        homeCanUndo = homeUndoStack.length > 0
        homeCanRedo = homeRedoStack.length > 0
        homeLayoutRevision++
    }
    function homeCatalog() { return JSON.stringify(homeCatalogData) }
    function homeLayoutOf(id) {
        return homeLayouts[id] !== undefined ? homeLayouts[id] : JSON.parse(JSON.stringify(homeCatalogData.default))
    }
    function homeLayout(id) { return JSON.stringify(homeLayoutOf(id)) }
    function homePut(id, layout) {
        const all = Object.assign({}, homeLayouts)
        all[id] = layout
        homeLayouts = all
    }
    function homeRecord(id, next) {
        homeUndoStack = homeUndoStack.concat([homeLayout(id)])
        homeRedoStack = []
        homeEndedSession = null
        homePut(id, next)
        homeChanged()
    }
    function homeApply(layout, op) {
        const next = JSON.parse(JSON.stringify(layout))
        const i = next.cards.findIndex(c => c.id === op.card)
        const spec = homeCatalogData.cards.find(s => s.id === op.card)
        if (i < 0 || !spec)
            return null
        const c = next.cards[i]
        switch (op.op) {
        case "place": {
            if (c.hidden === true || (op.size !== undefined && spec.sizes.indexOf(op.size) < 0))
                return null
            const w = Math.max(1, Math.min(12, op.w))
            const x = Math.max(0, Math.min(op.x, 12 - w))
            if (op.index === i && x === c.x && w === c.w && (op.size === undefined || op.size === c.size))
                return null
            next.cards.splice(i, 1)
            c.x = x
            c.w = w
            if (op.size !== undefined)
                c.size = op.size
            next.cards.splice(Math.min(op.index, next.cards.length), 0, c)
            return next
        }
        case "setSize":
            if (spec.sizes.indexOf(op.size) < 0 || c.size === op.size)
                return null
            c.size = op.size
            return next
        case "stepSize": {
            const k = spec.sizes.indexOf(c.size) + (op.by > 0 ? 1 : -1)
            if (k < 0 || k >= spec.sizes.length)
                return null
            c.size = spec.sizes[k]
            return next
        }
        case "hide":
            if (!spec.hideable || c.hidden === true)
                return null
            c.hidden = true
            return next
        case "show":
            if (c.hidden !== true)
                return null
            c.hidden = false
            c.x = Math.max(0, Math.min(op.x !== undefined ? op.x : c.x, 12 - c.w))
            next.cards.splice(i, 1)
            next.cards.push(c)
            return next
        case "setAutoHide":
            if (!spec.autoHide || (c.autoHide === true) === op.on)
                return null
            c.autoHide = op.on
            return next
        case "setItems": {
            const items = op.items.filter(x => spec.items.indexOf(x) >= 0)
            if (items.length === 0 || JSON.stringify(items) === JSON.stringify(c.items || []))
                return null
            c.items = items
            return next
        }
        }
        // move, moveTo and setWide are for columns and bands, not a grid.
        return null
    }
    function previewHomeLayout(layout, op) {
        const next = homeApply(JSON.parse(layout), JSON.parse(op))
        return next ? JSON.stringify(next) : ""
    }
    function changeHomeLayout(id, opText) {
        const op = JSON.parse(opText)
        homeOps = homeOps.concat([op])
        const next = homeApply(homeLayoutOf(id), op)
        if (!next)
            return false
        homeRecord(id, next)
        return true
    }
    function setHomeLayout(id, layout) {
        homeOps = homeOps.concat([{ op: "set" }])
        if (layout === homeLayout(id))
            return false
        homeRecord(id, JSON.parse(layout))
        return true
    }
    function undoHomeLayout(id) {
        if (homeUndoStack.length === 0)
            return false
        const previous = homeUndoStack[homeUndoStack.length - 1]
        homeUndoStack = homeUndoStack.slice(0, -1)
        homeRedoStack = homeRedoStack.concat([homeLayout(id)])
        homePut(id, JSON.parse(previous))
        homeChanged()
        return true
    }
    function redoHomeLayout(id) {
        if (homeRedoStack.length === 0)
            return false
        const next = homeRedoStack[homeRedoStack.length - 1]
        homeRedoStack = homeRedoStack.slice(0, -1)
        homeUndoStack = homeUndoStack.concat([homeLayout(id)])
        homePut(id, JSON.parse(next))
        homeChanged()
        return true
    }
    function resetHomeLayout(id) {
        const current = homeLayoutOf(id)
        const next = JSON.parse(JSON.stringify(homeCatalogData.default))
        next.columns = current.columns
        homeOps = homeOps.concat([{ op: "reset" }])
        if (JSON.stringify(next) === JSON.stringify(current))
            return false
        homeRecord(id, next)
        return true
    }
    function beginHomeEdit(id) {
        homeSessionStart = homeLayout(id)
        homeUndoStack = []
        homeRedoStack = []
        homeEndedSession = null
        homeChanged()
    }
    function endHomeEdit(id) {
        const changed = homeSessionStart !== null && homeSessionStart !== homeLayout(id)
        homeEndedSession = changed ? homeSessionStart : null
        homeSessionStart = null
        return changed
    }
    function revertHomeEdit(id) {
        if (homeEndedSession === null)
            return false
        const start = homeEndedSession
        homeRecord(id, JSON.parse(start))
        return true
    }
    function useHomeLayoutForAll(id, others) {
        homeUsedForAll = { device: id, others: JSON.parse(others) }
    }
    property bool screenEdgeDrop: false
    property string screenEdgeDropSide: "right"
    // Devices pinned to the sidebar (#873), as the app keeps them: a JSON
    // list of IDs, changed only through the calls below.
    property string railDevices: "[]"
    function maxRailDevices() { return 8 }
    function railList() {
        try { return JSON.parse(railDevices) } catch (e) { return [] }
    }
    function setRailPinned(deviceId, on) {
        const list = railList()
        if (on === (list.indexOf(deviceId) >= 0))
            return
        if (!on)
            railDevices = JSON.stringify(list.filter(id => id !== deviceId))
        else if (list.length < maxRailDevices())
            railDevices = JSON.stringify(list.concat([deviceId]))
    }
    function moveRailDevice(deviceId, to) {
        const list = railList()
        const from = list.indexOf(deviceId)
        if (from < 0)
            return
        list.splice(from, 1)
        list.splice(Math.max(0, Math.min(to, list.length)), 0, deviceId)
        railDevices = JSON.stringify(list)
    }

    // Order of the movable pages in the sidebar (#1062).
    readonly property var defaultRailPages: ["notifications", "messages", "calls", "photos", "apps", "deck", "guide", "adb"]
    property string railPages: JSON.stringify(defaultRailPages)
    readonly property bool railPagesCustom: railPages !== JSON.stringify(defaultRailPages)
    function normalizeRailPages(list) {
        const kept = []
        if (Array.isArray(list)) {
            for (const raw of list) {
                const key = String(raw || "").trim().toLowerCase()
                if (defaultRailPages.indexOf(key) >= 0 && kept.indexOf(key) < 0)
                    kept.push(key)
            }
        }
        for (const def of defaultRailPages) {
            if (kept.indexOf(def) < 0)
                kept.push(def)
        }
        return kept
    }
    function railPageList() {
        try { return normalizeRailPages(JSON.parse(railPages)) } catch (e) { return defaultRailPages.slice() }
    }
    function moveRailPage(page, to) {
        const list = railPageList()
        const from = list.indexOf(page)
        if (from < 0)
            return
        list.splice(from, 1)
        list.splice(Math.max(0, Math.min(to, list.length)), 0, page)
        railPages = JSON.stringify(normalizeRailPages(list))
    }
    function resetRailPages() {
        railPages = JSON.stringify(defaultRailPages)
    }

    // Pages hidden from the sidebar (#1608): movable keys only, in the
    // default order, as settings/runtime.rs keeps them.
    property string hiddenRailPages: "[]"
    function setRailPageHidden(page, hidden) {
        let list = []
        try { list = JSON.parse(hiddenRailPages) } catch (e) { list = [] }
        const want = new Set(list.filter((k) => k !== page))
        if (hidden && defaultRailPages.indexOf(page) >= 0)
            want.add(page)
        hiddenRailPages = JSON.stringify(defaultRailPages.filter((k) => want.has(k)))
    }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    function addAutomationRule(json) {}
    function parseIgnoreLines(raw) {
        return String(raw || "").split(/\r?\n/).map((l) => l.replace(/\r$/, "")).filter((l) => l.trim().length > 0)
    }
    function validateIgnorePatterns(patterns) {
        const lines = String(patterns || "").split(/\r?\n/)
        for (let i = 0; i < lines.length; i++) {
            const line = lines[i].trim()
            if (line.length === 0 || line.startsWith("#"))
                continue
            // Simple stand-in for glob syntax validation (unclosed bracket).
            if (line.indexOf("[") >= 0 && line.indexOf("]") < line.indexOf("["))
                return "Invalid ignore pattern on line " + (i + 1) + "."
        }
        return ""
    }
    function addFolderSyncRule(deviceId, phoneFolder, pcFolder, mode, removeDeleted, ignorePatterns, includeDotfiles) {
        let list = []
        try { list = JSON.parse(folderSyncRulesJson || "[]") } catch (e) {}
        const id = "sync-" + (list.length + 1)
        const rule = {
            id: id,
            phoneId: String(deviceId || ""),
            phoneFolder: String(phoneFolder || ""),
            pcFolder: String(pcFolder || ""),
            mode: String(mode || "one_way_phone_to_pc"),
            enabled: true,
            removeDeleted: Boolean(removeDeleted),
            ignorePatterns: parseIgnoreLines(ignorePatterns),
            includeDotfiles: Boolean(includeDotfiles)
        }
        folderSyncRulesJson = JSON.stringify(list.concat([rule]))
    }
    property bool agentAccessEnabled: false
    property bool agentReadOnly: false
    property bool autoClipboard: false
    property bool autoCopyOtp: false
    property bool autoUpdate: false
    property string automationRulesJson: "[]"
    property bool awayMode: false
    property bool batteryAlerts: false
    property bool disconnectAlerts: false
    property int batteryFullThreshold: 90
    property int batteryLowThreshold: 20
    property bool bluetoothLink: false
    function chooseReceivedFolder(url) {}
    function choosePhonesFolder(url) {}
    function chooseRecordingsFolder(url) {}
    function chooseRingSound(url) {}
    property bool clearCopiedOtp: false
    property bool clipboardAutoCopyReceivedFiles: false
    property bool clipboardHistory: false
    property bool clipboardMoveToTop: true
    property string offlineClipboardRetry: "1d"
    property string continuityPhotoHotkey: ""
    property string continuityScanHotkey: ""
    property bool dailyCount: false
    property bool detailedLog: false
    property bool flowFollowClipboard: false
    property string folderSyncRulesJson: "[]"
    function folderUrl(path) { return "" }
    property bool forwardPcNotificationsToPhone: false
    property bool hiveInviteDismissed: true
    property bool holdWhenLocked: false
    function hostName() { return "" }
    property bool installUpdates: false
    property bool keepPopupsPaused: false
    property string language: ""
    property string layoutDirection: ""
    function languages() { return "[]" }
    property bool localApiEnabled: false
    property int localApiPort: 7654
    property bool localApiPrivate: false
    property string localApiTokenPath: ""
    property string localApiState: "off"
    property bool localContactsSystem: false
    function localFolder(url) { return "" }
    property int mirrorFps: 60
    property string mirrorQuality: "auto"
    property bool muteWhileWatched: false
    property bool boostPhoneSpeaker: false
    property string networkInterface: ""
    property int notificationHistoryDays: 7
    property bool notificationSound: false
    function obsHasPassword() { return false }
    function obsPort() { return 4455 }
    property bool openSharedFiles: false
    property string ownName: ""
    property int pcScreenFps: 30
    property bool extraMonitorFollows: true
    property int pcScreenResolution: 1080
    property string besidePlaces: "[]"
    // Three monitors as in the design: 2 is the main one, 1 to its left, 3 above it.
    property var besideMonitors: [
        { id: "m2", name: "", number: 2, main: true, x: 0, y: 0, width: 2560, height: 1440 },
        { id: "m1", name: "", number: 1, main: false, x: -1920, y: 360, width: 1920, height: 1080 },
        { id: "m3", name: "", number: 3, main: false, x: 320, y: -1080, width: 1920, height: 1080 }
    ]
    property var besideEdges: [
        { monitor: "m2", side: "right" }, { monitor: "m1", side: "left" }, { monitor: "m1", side: "top" },
        { monitor: "m3", side: "left" }, { monitor: "m3", side: "right" }, { monitor: "m3", side: "top" },
        { monitor: "m2", side: "bottom" }, { monitor: "m1", side: "bottom" }
    ]
    signal besideLayoutRead(string layout)
    property int besideLayoutCalls: 0
    function besideLayout() {
        besideLayoutCalls++
        const places = JSON.parse(besidePlaces).map((p) => ({
            device: p.device, side: p.side, off: Boolean(p.off),
            at: besideMonitors.some((m) => m.id === p.monitor && !m.leftOut) ? [{ monitor: p.monitor, from: 0, to: 1 }] : []
        }))
        const used = (id) => besideMonitors.some((m) => m.id === id && !m.leftOut)
        return JSON.stringify({ monitors: besideMonitors, edges: besideEdges.filter((e) => used(e.monitor)), places: places })
    }
    function leaveOutMonitor(monitor, out) {
        besideMonitors = besideMonitors.map((m) => Object.assign({}, m, m.id === monitor ? { leftOut: out } : {}))
    }
    // The real one has them swap when that edge is taken.
    function putBeside(deviceId, monitor, side) {
        const others = JSON.parse(besidePlaces).filter((p) => p.device !== deviceId)
        besidePlaces = JSON.stringify(others.concat([{ device: deviceId, monitor: monitor, side: side }]))
    }
    function takeAwayBeside(deviceId) {
        besidePlaces = JSON.stringify(JSON.parse(besidePlaces).filter((p) => p.device !== deviceId))
    }
    function turnOnBeside(deviceId) {
        besidePlaces = JSON.stringify(JSON.parse(besidePlaces).map((p) =>
            p.device === deviceId ? { device: p.device, monitor: p.monitor, side: p.side } : p))
    }
    property bool hideCursorOnPhone: true
    property bool mouseStaysHere: false
    property string besideOptions: "{}"
    property int besidePreviewCalls: 0
    signal besideZonePreviewRequested(string device)
    function saveBesideOption(deviceId, optionsJson) {
        let all = {}
        try { all = JSON.parse(besideOptions || "{}") } catch (e) {}
        let parsed = {}
        try { parsed = JSON.parse(optionsJson || "{}") } catch (e) {}
        all[deviceId] = parsed
        besideOptions = JSON.stringify(all)
    }
    function previewBesideZone(deviceId) {
        besidePreviewCalls += 1
        besideZonePreviewRequested(deviceId)
    }
    property int phoneSoundBufferMs: 100
    function previewRingSound() {}
    property string receivedFolder: ""
    property bool receivedFolderIsDefault: true
    property bool receivedFolderUnavailable: false
    property string phonesFolder: ""
    property bool phonesFolderIsDefault: true
    property bool phonesFolderUnavailable: false
    property string phonesFolderNeeds: ""
    property string recordingsFolder: ""
    property bool recordingsFolderIsDefault: true
    property string recordingsFormat: "m4a"
    function removeAutomationRule(ruleId) {}
    function saveAutomationRule(json) {
        const rules = JSON.parse(automationRulesJson || "[]")
        const rule = Object.assign({ id: "auto-" + (rules.length + 1), enabled: true }, JSON.parse(json))
        automationRulesJson = JSON.stringify(rules.concat([rule]))
    }
    function removeFolderSyncRule(ruleId) {}
    function resetAllHomeLayouts() { return false }
    function resetReceivedFolder() {}
    function resetPhonesFolder() {}
    function resetRecordingsFolder() {}
    function resetRingSound() {}
    function restartWalkthrough() {}
    property bool ringSoundMissing: false
    property string ringSoundName: ""
    function ringSoundPatterns() { return "" }
    function saveObs(port, password, replacePassword) {}
    property bool sendToMenu: false
    property string desktopShortcutsJson: ""
    property int shortcutChangesAsked: 0
    function refreshDesktopShortcuts() {}
    function changeDesktopShortcuts() { shortcutChangesAsked++ }
    property bool canTell: true
    function canTellIfUsed() { return canTell }
    function setAutomationRuleDevice(ruleId, device) {
        automationRulesJson = JSON.stringify(JSON.parse(automationRulesJson || "[]")
            .map((r) => r.id === ruleId ? Object.assign({}, r, { device: device || undefined }) : r))
    }
    function setAutomationRuleEnabled(ruleId, enabled) {
        automationRulesJson = JSON.stringify(JSON.parse(automationRulesJson || "[]")
            .map((r) => r.id === ruleId ? Object.assign({}, r, { enabled: enabled }) : r))
    }
    function setFolderSyncRuleEnabled(ruleId, enabled) {
        folderSyncRulesJson = JSON.stringify(JSON.parse(folderSyncRulesJson || "[]")
            .map((r) => r.id === ruleId ? Object.assign({}, r, { enabled: enabled }) : r))
    }
    // The system refused a switch's change (`startWithWindows`).
    signal switchFailed(string key, string reason)
    function setNickname(deviceId, nickname) {}
    property bool sharePcStorage: false
    property string shelfHotkey: ""
    property string shelfControls: '{"closeOnCopy":false,"pasteOnDoubleClick":true,"autoCloseSeconds":0,"showClipDevice":true,"pinnedCollapsed":false,"edgeEnabled":false,"edgeLeft":false,"edgeOffset":50,"edgeHeight":25,"edgeThickness":4,"edgeIndicator":"off"}'
    property string shelfGeometry: "null"
    function saveShelfControls(controls) { shelfControls = controls }
    function saveShelfGeometry(x, y, width, height) {
        shelfGeometry = JSON.stringify([x, y, width, height])
    }
    property bool startWithWindows: false
    function stopRingSoundPreview() {}
    property bool suggestClipboardActions: false
    property bool syncDnd: false
    function syncFoldersNow() {}
    property bool syncPasswords: false
    property bool clipboardExcludedAppsSupported: true
    property string clipboardExcludedApps: "[]"
    property var stubRunningClipboardApps: []
    signal runningClipboardAppsReady(string apps)
    function runningClipboardApps() {
        Qt.callLater(() => runningClipboardAppsReady(JSON.stringify(stubRunningClipboardApps)))
    }
    function addClipboardExcludedApp(app) {
        let raw = String(app || "").trim()
        if (raw.startsWith("file:///"))
            raw = decodeURIComponent(raw.slice(8))
        raw = raw.replace(/[\\/]+$/, "")
        const parts = raw.split(/[\\/]/)
        const exe = parts[parts.length - 1].trim()
        if (exe.length === 0)
            return
        let list = []
        try { list = JSON.parse(clipboardExcludedApps || "[]") } catch (e) {}
        if (list.some((a) => String(a.exe || "").toLowerCase() === exe.toLowerCase()))
            return
        const running = stubRunningClipboardApps.find((a) => String(a.exe || "").toLowerCase() === exe.toLowerCase())
        const name = running ? running.name : (exe.toLowerCase().endsWith(".exe") && exe.length > 4 ? exe.slice(0, -4) : exe)
        const icon = running ? (running.icon || "") : ""
        clipboardExcludedApps = JSON.stringify(list.concat([{ exe: exe, name: name, icon: icon, mode: "excluded" }]))
    }
    function removeClipboardExcludedApp(exe) {
        const target = String(exe || "").trim().toLowerCase()
        let list = []
        try { list = JSON.parse(clipboardExcludedApps || "[]") } catch (e) {}
        clipboardExcludedApps = JSON.stringify(list.filter((a) => String(a.exe || "").toLowerCase() !== target))
    }
    function setClipboardExcludedAppMode(exe, mode) {
        const target = String(exe || "").trim().toLowerCase()
        const normalized = String(mode || "").toLowerCase() === "history_only" ? "history_only" : "excluded"
        let list = []
        try { list = JSON.parse(clipboardExcludedApps || "[]") } catch (e) {}
        clipboardExcludedApps = JSON.stringify(list.map((a) => {
            if (String(a.exe || "").toLowerCase() === target)
                return Object.assign({}, a, { mode: normalized })
            return a
        }))
    }
    property bool syncWifiOnly: false
    property int folderSyncIntervalSecs: 60
    property bool smallerCopiedPhotoPng: false
    function testObs() {}
    property int timelineRetentionDays: 30
    property int chatRetentionDays: 0
    property string startEmpty: ""
    // What chatNotesOlderThan answers, and the days it was last asked about.
    property int chatNotesToDelete: 0
    property int chatNotesAskedDays: -1
    function chatNotesOlderThan(days) {
        chatNotesAskedDays = days
        return chatNotesToDelete
    }
    property bool trayOneColour: false
    property string typeOtpHotkey: ""
    property bool typeOtpHotkeyOn: false
    property string besideSwitchHotkey: ""
    property string besideLeftHotkey: ""
    property string besideRightHotkey: ""
    property string besideTopHotkey: ""
    property string mouseStaysHotkey: ""
    property string lockPhoneHotkey: ""
    property string takenHotkeys: ""
    function undoResetAllHomeLayouts() { return false }
    property string updateChannel: "stable"
    property bool updateChannelShared: false
    function updateFolderSyncRule(ruleId, phoneFolder, pcFolder, mode, removeDeleted, ignorePatterns, includeDotfiles) {
        let list = []
        try { list = JSON.parse(folderSyncRulesJson || "[]") } catch (e) {}
        folderSyncRulesJson = JSON.stringify(list.map((r) => {
            if (r.id !== ruleId)
                return r
            return Object.assign({}, r, {
                phoneFolder: String(phoneFolder || r.phoneFolder),
                pcFolder: String(pcFolder || r.pcFolder),
                mode: String(mode || r.mode),
                removeDeleted: Boolean(removeDeleted),
                ignorePatterns: parseIgnoreLines(ignorePatterns),
                includeDotfiles: Boolean(includeDotfiles)
            })
        }))
    }
    property bool usbDebugging: false
    function usbDebuggingAtStart() { return false }
    property bool walkthroughCompleted: true
    property int walkthroughStep: 0
    property bool whatsNewDismissed: true
}
