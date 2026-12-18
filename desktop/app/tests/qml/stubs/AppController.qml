// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust AppController in QML tests: still, light, no
// phone or wallpaper colors.
QtObject {
    property list<string> ringingDevices
    property bool systemDark: false
    property bool reduceMotion: true
    property bool powerSaver: false
    property string phoneColors: ""
    property string wallpaperColors: ""
    property string systemAccent: ""
    property string currentPage: "home"
    property string highlightTarget: ""
    property int capsRevision: 0
    property bool notificationsPaused: false
    property bool toastsEnabled: true
    property int notificationsBadge: 0
    property string openedGuideDoc: ""
    property var featureStates: ({})
    property bool continuityCameraBusy: false
    property string continuityCameraStatus: ""
    property bool doctorBusy: false
    property var doctorChecks: []
    property string linkTestResults: ""
    property bool linkTestBusy: false
    property var commandPaletteResults: []
    property double commandPaletteOpenMs: 0
    property bool mediaFlyoutOpen: true
    property bool mediaFlyoutHover: false
    property bool mediaFlyoutNoActivate: false
    property int mediaFlyoutRevision: 0
    property int phoneTogglesRevision: 0
    property int closeFlyoutCalls: 0
    property bool lastCloseFromFocusLoss: false
    property int activateFlyoutCalls: 0
    property var lastPositionedSize: null
    signal activateRequested()
    signal toggleMainRequested()
    signal mediaFlyoutHoverLeft()
    signal islandShowRequested()
    property bool islandHiddenForTray: false
    property int openNowPlayingCalls: 0
    function setIslandHidden(hidden) { islandHiddenForTray = Boolean(hidden) }
    function openNowPlaying() { openNowPlayingCalls++ }
    property var workAreaForTest: null
    function workArea() { return workAreaForTest }
    function shelfWorkArea(x, y, width, height) { return "[0,0,1920,1080]" }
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
    function textMatches(query, plain, names) {
        lastTextMatch = { query: query, plain: plain, names: names }
        const q = query.trim().toLocaleLowerCase()
        return q.length === 0 || plain.toLocaleLowerCase().indexOf(q) >= 0
            || names.toLocaleLowerCase().indexOf(q) >= 0
    }
    // What PickerOpener reported, as { what, outcome } (#1328).
    property var filePickerReports: []
    function filePickerShown(what, outcome) {
        filePickerReports = filePickerReports.concat([{ what: what, outcome: outcome }])
    }
    function startContinuityCamera(kind) {}
    function cancelContinuityCamera() {}
    function triggerHighlight(target) { highlightTarget = target }
    property bool layerShellSupported: false
    property bool onNiri: false
    property bool onHyprland: false
    property int placeIslandOnHyprlandCalls: 0
    function placeIslandOnHyprland(title, width, height, edge, position) { placeIslandOnHyprlandCalls++ }
    property real laserX: 0
    property real laserY: 0
    property bool laserActive: false
    property int styleShelfWindowCalls: 0
    function styleShelfWindow(window) { styleShelfWindowCalls++ }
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
    function closeMediaFlyout(fromFocusLoss) {
        closeFlyoutCalls++
        lastCloseFromFocusLoss = Boolean(fromFocusLoss)
        // In the app's order: closed first, then the hover state cleared.
        mediaFlyoutOpen = false
        mediaFlyoutHover = false
        mediaFlyoutNoActivate = false
    }
    function mediaFlyoutPosition(width, height) { return ({}) }
    function positionMediaFlyout(width, height) { lastPositionedSize = { width: width, height: height } }
    function activateMediaFlyout() {
        activateFlyoutCalls++
        mediaFlyoutHover = false
        mediaFlyoutNoActivate = false
    }
    // A phone's quick settings by device ID, as Rust's JSON gives them.
    property var phoneToggleStates: ({})
    function phoneToggles(deviceId) {
        return phoneToggleStates[deviceId] !== undefined ? JSON.stringify(phoneToggleStates[deviceId]) : ""
    }
    property bool edgeDropOpen: false
    property bool edgeDropHovering: false
    property bool edgeDropSent: false
    property bool edgeDropOnline: true
    property bool edgeDropOpenOnDevice: false
    property int edgeDropFileCount: 0
    property string edgeDropPhoneName: ""
    function styleEdgeDropWindow() {}
    function finishEdgeDropClose() { edgeDropOpen = false }
    property int closeCommandPaletteCalls: 0
    property string lastCommandPaletteRun: ""
    function closeCommandPalette() { closeCommandPaletteCalls++ }
    function noteCommandPaletteShown() {}
    function runCommandPalette(id) { lastCommandPaletteRun = id }
    function searchCommandPalette(query) {}
    property string copied: ""
    function copyText(text) { copied = text }
    property int syncNowCalls: 0
    function syncNow() { syncNowCalls++ }
    function checkForUpdates() {}
    // How many times the Connection Doctor was opened.
    property int doctorRuns: 0
    function runDoctor() { doctorRuns += 1 }
    function doctorFix(id) {}
    function testConnection() {}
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
    function isQuitting() { return false }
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
    property bool accessibilityGrantedForTest: true
    property int openAccessibilitySettingsCalls: 0
    function accessibilityGranted() { return accessibilityGrantedForTest }
    function openAccessibilitySettings() { openAccessibilitySettingsCalls++ }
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
                    for (const feature of (dev.role === "pc" ? row.pcFeature : row.feature) || []) {
                        const b = blockOf(dev.id, feature)
                        if (b === "ask" || b === "other") { block = b; break }
                        if (b === "limit" && block === "") block = b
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
    function unlockNeedsProgramFiles() { return false }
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
    property int turnOnBluetoothLinkCalls: 0
    property int pairOverBluetoothCalls: 0
    function turnOnBluetoothLink() { turnOnBluetoothLinkCalls++ }
    function pairOverBluetooth() { pairOverBluetoothCalls++ }
    function recheckBluetoothLink() {}
    property bool canInstallUnattended: false
    property bool canUpdate: false
    function checkRelays() {}
    function clearClipboardHistory() { recordShelfCall("clearAll", []) }
    function clearUnpinnedClipboardHistory() { recordShelfCall("clearUnpinned", []) }
    function clearEverything() {}
    function clearMessageCache() {}
    function clearNotificationHistory() {}
    function clearPhotoThumbnails() {}
    function clearReceivedFileHistory() {}
    property string clipboardHistory: "[]"
    property bool shelfCopySucceeds: true
    property string shelfPasteOutcome: "pasted"
    function copyClipboardHistory(id) {
        recordShelfCall("copyClip", [id])
        return shelfCopySucceeds
    }
    function pasteClipboardHistory(id) {
        recordShelfCall("pasteClip", [id])
        return shelfPasteOutcome
    }
    function noteShelfTarget() { recordShelfCall("noteShelfTarget", []) }
    property int currentDevice: 0
    property string dataRetentionSummary: "{}"
    function deleteClipboardHistory(id) {}
    property string deviceName: "Desk PC"
    function editRelay(url, action) { return "" }
    function homeSummary(device) { return "{}" }
    property int homeSummaryRevision: 0
    function hotspotNetwork(device) { return "" }
    function installUpdate() {}
    property bool localsendEnabled: false
    property string localsendPeersJson: "[]"
    property bool localsendReceiving: false
    function logsUrl() { return "" }
    function networkInterfaces() { return "[]" }
    function openWhatsNew() {}
    property string pcBeacon: ""
    property string bluetoothLinkStatus: ""
    function pinClipboardHistory(id, pinned) {}
    function readLog(filter) { return "" }
    function refreshDataRetention() {}
    function refreshLocalsend() {}
    property bool relayCheckBusy: false
    property string relayProbes: "[]"
    function relaySnapshot() { return JSON.stringify({ servers: [], home: [], routes: [] }) }
    function ring(device, on) {}
    function selectRelayInterface(name) { return "" }
    function sendClipboard(device) {}
    // The Shelf (ShelfWindow.qml): what it was given and what it asked for.
    property string shelfItems: ""
    property bool shelfNoActivate: false
    property var shelfCalls: []
    function recordShelfCall(name, args) { shelfCalls = shelfCalls.concat([{ name: name, args: args }]) }
    function closeShelf() { recordShelfCall("closeShelf", []) }
    function setShelfWatchingOutside(watching) { recordShelfCall("watchOutside", [watching]) }
    // A mouse button held down somewhere (#1324).
    property bool pointerHeld: false
    function shelfPointerHeld() { return pointerHeld }
    signal shelfPressedAway()
    function refreshShelf() {}
    function setShelfDevice(device) { recordShelfCall("setShelfDevice", [device]) }
    function dropToShelf(device, urls, text) { recordShelfCall("dropToShelf", [device, urls, text]) }
    function startShelfDrag(kind, id, text) { recordShelfCall("startShelfDrag", [kind, id, text]); return false }
    function activateShelfItem(kind, action, idOrPath) {
        recordShelfCall("activateShelfItem", [kind, action, idOrPath])
    }
    function movePinnedClipboardHistory(id, beforeId) { recordShelfCall("movePinned", [id, beforeId]) }
    function editClipboardHistoryText(id, text) { recordShelfCall("editText", [id, text]) }
    property string clipboardHistoryPolicy: '{"incognito":false,"items":50,"seconds":604800}'
    function applyClipboardHistoryPolicy(incognito, items, seconds) {
        clipboardHistoryPolicy = JSON.stringify({ incognito: incognito, items: items, seconds: seconds })
    }
    function clearClipboardHistoryRange(minutes) { recordShelfCall("clearRange", [minutes]) }
    // What clipboardHistoryPolicyRemoves answers, and the limits it was last asked about.
    property int clipsToDelete: 0
    property var clipLimitsAsked: null
    function clipboardHistoryPolicyRemoves(items, seconds) {
        clipLimitsAsked = [items, seconds]
        return clipsToDelete
    }
    function sendClipboardHistory(device, id) { recordShelfCall("sendClipboardHistory", [device, id]) }
    function setHotspotNetwork(device, network) {}
    // Every setPhoneToggle call, as [device, id, value].
    property var phoneToggleCalls: []
    function setPhoneToggle(device, id, value) { phoneToggleCalls = phoneToggleCalls.concat([[device, id, value]]) }
    function setProximityCalibrating(deviceId) {}
    function setReconnect(device, on) {}
    property string timelinePreview: "[]"
    function toggleLocalsend(enabled) {}
    function unpair(device) {}
    property bool updateBusy: false
    property double updateCheckedAt: 0
    property double updateProgress: 0
    property string updateStatus: ""
    property string updateVersion: ""
    property string version: "0.1.7"
    property string wakeAdapter: ""
    property string wakeState: "none"
    function watchHomeSummary(device) {}
    function whatsNew() { return JSON.stringify({ version: "0.1.7", mode: "empty", newCount: 0, groups: [], url: "" }) }
    function markWhatsNewSeen() {}
    function wifiNetworks() { return "[]" }
}
