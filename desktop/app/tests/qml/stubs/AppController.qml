// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust AppController in QML tests.
QtObject {
    property string status: "ready"
    property string error: ""
    property string currentPage: "home"
    property bool clearNotificationsAsked: false
    property string replyAsked: ""
    property string highlightTarget: ""
    property int capsRevision: 0
    property bool notificationsPaused: false
    property string openedGuideDoc: ""
    property var featureStates: ({})
    property double commandPaletteOpenMs: 0
    property int phoneTogglesRevision: 0
    signal activateRequested()
    signal toggleMainRequested()
    signal islandShowRequested()
    property bool islandHiddenForTray: false
    function setIslandHidden(hidden) { islandHiddenForTray = Boolean(hidden) }
    property int reopenAppCalls: 0
    function reopenApp() { reopenAppCalls++ }
    function noteMainWindow(shown) {}
    function noteMainAsked() {}
    function markSwitch(phase, pages) {}
    function collectsAtOnce() { return false }
    function stillForMs() { return 0 }
    property var workAreaForTest: null
    // A new object each time, as the app gives one.
    function workArea() { return workAreaForTest ? Object.assign({}, workAreaForTest) : workAreaForTest }
    // What's around Nectar Island (#949), set by the tests.
    property bool islandAwareForTest: false
    property int islandCoverForTest: 0
    property bool pointerInsideForTest: false
    property var lastIslandCoverArea: null
    function islandAware() { return islandAwareForTest }
    property int lookUnderIslandCalls: 0
    // Answers a moment later, as the app's worker thread does.
    signal islandCoverFound(int cover)
    function lookUnderIsland(x, y, width, height) {
        lookUnderIslandCalls++
        lastIslandCoverArea = Qt.rect(x, y, width, height)
        Qt.callLater(() => islandCoverFound(islandCoverForTest))
    }
    function pointerInside(x, y, width, height) { return pointerInsideForTest }
    // One surface per notification (macOS): what the Island last said.
    property bool islandTakesAlerts: false
    function setIslandTakesAlerts(on) { islandTakesAlerts = on }
    // Nectar Island in the macOS menu bar.
    signal islandPanelToggled()
    signal islandPanelDismissed()
    property var menuBarLive: null
    property bool menuBarItemShownForTest: true
    property var menuBarPanelAt: ({ x: 1030, y: 39 })
    property bool menuBarPanelShown: false
    function setMenuBarLive(kind, caller, seconds, percent, failed, tooltip) {
        menuBarLive = { kind: kind, caller: caller, seconds: seconds, percent: percent, failed: failed, tooltip: tooltip }
    }
    function menuBarPanelPosition(width, height) { return menuBarPanelAt }
    function menuBarItemShown() { return menuBarItemShownForTest }
    function setMenuBarPanelShown(shown) { menuBarPanelShown = shown }
    // The app also matches Chinese names by pinyin (search.rs); here, only as typed.
    property var lastTextMatch: null
    property string pendingDial: ""
    function textMatches(query, plain, names) {
        lastTextMatch = { query: query, plain: plain, names: names }
        const q = query.trim().toLocaleLowerCase()
        return q.length === 0 || plain.toLocaleLowerCase().indexOf(q) >= 0
            || names.toLocaleLowerCase().indexOf(q) >= 0
    }
    // Settings' search: the app ranks (settings_index); here every word has to
    // be in the row, and the rows keep their order. Tests set `foundSettings`
    // to say what's found.
    property var foundSettings: null
    property string lastSettingsRows: ""
    function findSettings(rows, query) {
        lastSettingsRows = rows
        const words = query.toLowerCase().split(/\s+/).filter((w) => w.length > 0)
        if (words.length === 0) return "[]"
        if (foundSettings !== null) return JSON.stringify(foundSettings)
        const found = []
        JSON.parse(rows).forEach((r, i) => {
            const text = [r.title, r.words, r.choices, r.description].join(" ").toLowerCase()
            if (words.every((w) => text.indexOf(w) >= 0)) found.push(i)
        })
        return JSON.stringify(found)
    }
    // What PickerOpener reported, as { what, outcome } (#1328).
    property var filePickerReports: []
    function filePickerShown(what, outcome) {
        filePickerReports = filePickerReports.concat([{ what: what, outcome: outcome }])
    }
    function triggerHighlight(target) { highlightTarget = target }
    property bool layerShellSupported: false
    property bool onNiri: false
    property bool onHyprland: false
    property int placeIslandOnHyprlandCalls: 0
    // The sizes asked of Hyprland.
    property var hyprlandSizes: []
    // The sizes the windows had as they asked.
    property var hyprlandSizesFrom: []
    function sizeOnHyprland(title, fromWidth, fromHeight, width, height) {
        hyprlandSizesFrom = hyprlandSizesFrom.concat([Qt.size(fromWidth, fromHeight)])
        hyprlandSizes = hyprlandSizes.concat([Qt.size(width, height)])
    }
    // What niri says of the app's windows; null: it doesn't answer.
    property var niriFloatingForTest: null
    signal niriWindowFound(string title, bool floating)
    function lookOnNiri(title) {
        if (niriFloatingForTest !== null)
            Qt.callLater(() => niriWindowFound(title, niriFloatingForTest === true))
    }
    function placeIslandOnHyprland(title, width, height, edge, position) { placeIslandOnHyprlandCalls++ }
    function featureState(device, feature) {
        if (feature === undefined)
            return ({})
        const key = device + ":" + feature
        if (featureStates[key] !== undefined)
            return featureStates[key]
        if (featureStates[feature] !== undefined)
            return featureStates[feature]
        return ({})
    }
    function toggleNotificationsPaused() { notificationsPaused = !notificationsPaused }
    function openGuideDoc(doc) { openedGuideDoc = doc }
    // A phone's quick settings by device ID, as Rust's JSON gives them.
    property var phoneToggleStates: ({})
    function phoneToggles(deviceId) {
        return phoneToggleStates[deviceId] !== undefined ? JSON.stringify(phoneToggleStates[deviceId]) : ""
    }
    property int closeCommandPaletteCalls: 0
    property string lastCommandPaletteRun: ""
    function closeCommandPalette() { closeCommandPaletteCalls++ }
    function noteCommandPaletteShown() {}
    function runCommandPalette(id) { lastCommandPaletteRun = id }
    property string copied: ""
    function copyText(text) { copied = text }
    property int syncNowCalls: 0
    function syncNow() { syncNowCalls++ }
    // Quitting (#814): what's live, as quit.rs gathers it, and what was asked.
    property string liveWorkJson: "[]"
    property bool trayAvailable: true
    property bool hasDevices: true
    property int quitAppCalls: 0
    property int quitNowCalls: 0
    property var islandTransferMenuAt: null
    property string islandTransferMenuAction: ""
    function liveWork() { return liveWorkJson }
    function hasTray() { return trayAvailable }
    property bool quitting: false
    function isQuitting() { return quitting }
    function quitApp() { quitAppCalls++ }
    function quitNow() { quitNowCalls++ }
    function showIslandTransferMenu(x, y) {
        islandTransferMenuAt = { x: x, y: y }
        return islandTransferMenuAction
    }

    // Settings' device cards and Permissions (#293).
    property int togglesRevision: 0
    // By device ID: [{ name, on }], and what peerPermissions reports.
    property var deviceTogglesFor: ({})
    property var peerPermissionsFor: ({})
    // "<device>|<what>" for each Ask on phone.
    property var asks: []
    function deviceToggles(device) { return deviceTogglesFor[device] || [] }
    // As the app's: the write happens later, off the GUI thread. Held, the
    // calls wait in `heldDeviceToggles` until `finishDeviceToggles()` or
    // `failDeviceToggle()`.
    property bool holdDeviceToggles: false
    property var heldDeviceToggles: []
    property int deviceToggleCalls: 0
    signal deviceToggleFailed(string device, string name, string reason)
    function setDeviceToggle(device, name, on) {
        deviceToggleCalls++
        if (holdDeviceToggles) {
            heldDeviceToggles = heldDeviceToggles.concat([{ device: device, name: name, on: on }])
            return
        }
        writeDeviceToggle(device, name, on)
    }
    function writeDeviceToggle(device, name, on) {
        const next = Object.assign({}, deviceTogglesFor)
        next[device] = (next[device] || []).map((t) => t.name === name ? { name: name, on: on } : t)
        deviceTogglesFor = next
        togglesRevision++
    }
    function finishDeviceToggles() {
        const held = heldDeviceToggles
        heldDeviceToggles = []
        for (const t of held)
            writeDeviceToggle(t.device, t.name, t.on)
    }
    function failDeviceToggle(reason) {
        const held = heldDeviceToggles
        heldDeviceToggles = []
        for (const t of held)
            deviceToggleFailed(t.device, t.name, reason)
        togglesRevision++
    }
    function peerPermissions(device) { return JSON.stringify(peerPermissionsFor[device] || {}) }
    property var pointerPeers: ({})
    function peerTakesPointer(device) {
        return pointerPeers[device] !== undefined ? Boolean(pointerPeers[device]) : true
    }
    property var oldPointerPeers: ({})
    function peerTooOldForTop(device) { return Boolean(oldPointerPeers[device]) }
    property bool accessibilityGrantedForTest: true
    property int openAccessibilitySettingsCalls: 0
    function accessibilityGranted() { return accessibilityGrantedForTest }
    // Like the real one, unless a test says otherwise.
    property bool sendsMouseForTest: Qt.platform.os === "windows"
    function sendsMouse() { return sendsMouseForTest }
    property string macInputPaneForTest: "accessibility"
    function macInputPane() { return macInputPaneForTest }
    function openAccessibilitySettings() { openAccessibilitySettingsCalls++ }
    property bool clipboardBlockedForTest: false
    property int openClipboardSettingsCalls: 0
    function clipboardBlocked() { return clipboardBlockedForTest }
    function openClipboardSettings() { openClipboardSettingsCalls++ }
    // The section chips as section_status.rs works them out, from the
    // feature states, switches and permissions above.
    function sectionStatuses(devicesJson, rowsJson) {
        const devices = JSON.parse(devicesJson || "[]")
        const sections = JSON.parse(rowsJson || "{}")
        // "ask", "other" or "limit"; "" for nothing in the way.
        const blockOf = (device, feature) => {
            const f = featureState(device, feature)
            if (f.state === "partial") return "limit"
            if (f.state === "unsupported") return "other"
            if (f.state !== "locked") return ""
            if (f.action === "grantPermission" || f.action === "allowOnPhone") return "ask"
            if (f.action === "raisePower" || f.action === "updateApp" || f.action === "enablePath") return "other"
            return ""
        }
        const out = {}
        for (const section in sections) {
            let need = false
            let limited = false
            for (const dev of devices) {
                for (const row of sections[section]) {
                    if (!row.toggle || (row.kinds || []).indexOf(dev.role) < 0) continue
                    let block = ""
                    const features = (dev.role === "pc" ? row.pcFeature : row.feature) || []
                    if (row.anyFeature) {
                        // Alternatives: one that works clears it, then a limit, then an ask.
                        const bs = features.map((f) => blockOf(dev.id, f))
                        block = bs.length === 0 || bs.indexOf("") >= 0 ? "" : bs.indexOf("limit") >= 0 ? "limit"
                            : bs.indexOf("ask") >= 0 ? "ask" : "other"
                    } else {
                        for (const feature of features) {
                            const b = blockOf(dev.id, feature)
                            if (b === "ask" || b === "other") { block = b; break }
                            if (b === "limit" && block === "") block = b
                        }
                    }
                    if (block === "" || !deviceToggles(dev.id).some((t) => t.name === row.toggle && t.on)) continue
                    if (block === "ask") need = true
                    else if (block === "limit") limited = true
                }
            }
            out[section] = need ? "need" : limited ? "limited" : ""
        }
        return out
    }
    function missingPermissions(devicesJson) {
        let n = 0
        for (const dev of JSON.parse(devicesJson || "[]")) {
            if (dev.role === "pc") continue
            const perms = (peerPermissionsFor[dev.id] || {}).permissions || []
            n += perms.filter((p) => !p.allowed).length
        }
        return n
    }
    function askPeer(device, what) { asks = asks.concat([device + "|" + what]) }
    function openPhoneStorage(device) {}
    property bool needsProgramFiles: false
    function unlockNeedsProgramFiles() { return needsProgramFiles }
    property var secureDesktopEnabledFor: ({})
    property bool secureDesktopNeedsProtectedFolderForTest: false
    property var secureDesktopCalls: []
    function secureDesktopEnabled(device) { return Boolean(secureDesktopEnabledFor[device]) }
    function secureDesktopNeedsProtectedFolder() { return secureDesktopNeedsProtectedFolderForTest }
    function setSecureDesktopEnabled(device, on) {
        secureDesktopCalls = secureDesktopCalls.concat([{ device: device, on: on }])
    }
    signal secureDesktopResult(string device, string result)
    property int secureDesktopOrphansForTest: 0
    property int removeSecureDesktopOrphansCalls: 0
    function secureDesktopOrphans() { return secureDesktopOrphansForTest }
    function removeSecureDesktopOrphans() { removeSecureDesktopOrphansCalls++ }
    // Why a device can't unlock this PC, by device ID ("" when it can).
    property var unlockUnavailableFor: ({})
    property var unlockSetUpFor: ({})
    property var unlockSetUpCalls: []
    function unlockUnavailable(device) { return unlockUnavailableFor[device] || "" }
    function unlockSetUp(device) { return Boolean(unlockSetUpFor[device]) }
    function setUpUnlock(device, password) {
        unlockSetUpCalls = unlockSetUpCalls.concat([{ device: device, password: password }])
    }
    signal unlockResult(string device, string result)
    signal phoneToggleFailed(string device, string id)

    // Open a link on another PC (#731): what's copied, and "<device>|<link>"
    // for each link sent. Web and geo: links count as links here.
    property string copiedLinkForTest: ""
    property var linksOpened: []
    function copiedLink() { return copiedLinkForTest }
    function isHandoffText(text) { return /^(https?:\/\/\S+|geo:\S+)$/i.test(String(text).trim()) }
    function openLinkOn(device, text) { linksOpened = linksOpened.concat([device + "|" + text]) }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    function askProximityOnPhone(deviceId) {}
    function canAskProximityOnPhone(deviceId) { return false }
    property int currentDevice: 0
    property string selectedDeviceId: ""
    property string deviceName: "Desk PC"
    function hotspotNetwork(device) { return "" }
    function setHotspotNetwork(device, network) {}
    // Every setPhoneToggle call, as [device, id, value].
    property var phoneToggleCalls: []
    function setPhoneToggle(device, id, value) { phoneToggleCalls = phoneToggleCalls.concat([[device, id, value]]) }
    function setProximityCalibrating(deviceId) {}
    function setReconnect(device, on) {}
    function unpair(device) {}
    property string version: "0.1.7"
    property bool startBlockedForTest: false
    function startBlocked() { return startBlockedForTest }
    signal wifiNetworksFound(string networks)
    function findWifiNetworks() { wifiNetworksFound("[]") }
}
