// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Mirror in QML tests: one window, the phone's whole
// screen, under control. Calls are counted, and the last resize kept.
QtObject {
    property string windows: JSON.stringify([{
        key: "test", name: "Pixel", phase: "showing", online: true, canControl: true, app: false
    }])
    signal enterBySend(string key)
    property bool muted: false
    // HarmonyOS phones that HDC can control (#541), and what Settings asked of it.
    property string hdc: "{}"
    property var hdcCalls: []
    property var lastResize: null
    property var presses: []
    // Text sent to the phone, in order.
    property var texts: []
    // Windows that asked their phone to turn control on.
    property var controlRequests: []
    property var startedApps: []
    // The Apps page (#762): the phone's apps as the bridge gives them, and what was asked.
    property string apps: "[]"
    property string appsDevice: ""
    property string appsState: ""
    property string appsError: ""
    property string recentApps: "[]"
    property var loadedApps: []
    // Sharper icons by app key, and the apps whose icon was asked for.
    property string appIcons: "{}"
    property var neededIcons: []
    // System apps (#762): every app on the phone, and the loads asked for.
    property string allApps: "[]"
    property string allAppsState: ""
    property string allAppsError: ""
    property var loadedAllApps: []
    property var managed: []
    property var installs: []
    property var uninstalled: []

    // Another PC's screen: the screens picked, as "<key>|<id>", the sound
    // switched, and what was asked for, in order.
    property var pcCalls: []

    function pickScreen(key, id) { pcCalls = pcCalls.concat(["screen|" + key + "|" + id]) }
    function togglePcSound(key) { pcCalls = pcCalls.concat(["sound|" + key]) }
    function setMonitor(key, screen, w, h) {
        pcCalls = pcCalls.concat([screen.length > 0 ? "monitor|" + key + "|" + w + "x" + h : "window|" + key])
    }

    function closeCopyHint(key) { pcCalls = pcCalls.concat(["copyHint|" + key]) }
    // Whether the screen is kept on, as the window last said it.
    property bool screenOn: false
    function keepScreenOn(key, on) { screenOn = on }

    function reset() {
        pcCalls = []
        startedApps = []
        apps = "[]"
        appsDevice = ""
        appsState = ""
        appsError = ""
        recentApps = "[]"
        loadedApps = []
        appIcons = "{}"
        neededIcons = []
        allApps = "[]"
        allAppsState = ""
        allAppsError = ""
        loadedAllApps = []
        managed = []
        installs = []
        uninstalled = []
        continueOpen = false
        continuing = []
        desktopPhones = []
        openedDesktops = []
    }

    function startApp(device, app, label) {
        startedApps = startedApps.concat([{ device: device, app: app, label: label, notificationKey: "" }])
    }
    // Whether the phone lets a window go on with what's open there, and the "<device>/<app>" that do.
    property bool continueOpen: false
    property var continuing: []
    function canContinueOpen(device) { return continueOpen }
    // The phones that show their desktop in a window, and the ones it was opened of.
    property var desktopPhones: []
    property var openedDesktops: []
    function offersDesktop(device) { return desktopPhones.indexOf(device) >= 0 }
    function startDesktop(device) { openedDesktops = openedDesktops.concat([device]) }
    function continuesOpen(device, key) { return continuing.indexOf(device + "/" + key) >= 0 }
    function setContinuesOpen(device, key, on) {
        continuing = continuing.filter(s => s !== device + "/" + key).concat(on ? [device + "/" + key] : [])
    }
    property var openedGroups: []
    function openAppGroup(id) { openedGroups = openedGroups.concat([id]) }
    function loadApps(device) { loadedApps = loadedApps.concat([device]) }
    function needAppIcon(device, key) { neededIcons = neededIcons.concat([key]) }
    function loadAllApps(device) { loadedAllApps = loadedAllApps.concat([device]) }
    function manageApp(device, pkg, label, action) {
        managed = managed.concat([{ device: device, pkg: pkg, label: label, action: action }])
    }
    function installApks(device, urls) {
        const apks = urls.filter(u => /\.apk$/i.test(u))
        installs = installs.concat([{ device: device, urls: urls }])
        return apks.length
    }
    function uninstallApp(device, pkg, label) { uninstalled = uninstalled.concat([pkg]) }
    property bool appShortcuts: false
    property var shortcuts: []
    function appShortcutsSupported() { return appShortcuts }
    function hasAppShortcut(device, key) { return shortcuts.indexOf(device + "/" + key) >= 0 }
    function addAppShortcut(device, key, label) { shortcuts = shortcuts.concat([device + "/" + key]) }
    function removeAppShortcut(device, key, label) { shortcuts = shortcuts.filter(s => s !== device + "/" + key) }
    function startAppFromNotification(device, app, label, notificationKey) {
        startedApps = startedApps.concat([{ device: device, app: app, label: label, notificationKey: notificationKey }])
    }
    function resize(key, w, h, scale) { lastResize = { width: w, height: h, scale: scale } }
    function press(key, what) { presses = presses.concat([what]) }
    property var savedGeometry: null
    function saveGeometry(key, x, y, w, h) { savedGeometry = { width: w, height: h } }
    function changeZoom(key, steps) { return false }
    function zoomDisplay(key, w, h) {}
    // What the taskbar gets for a window, by "<device>/<app>" ("#screen" for the screen).
    property var relaunches: ({})
    function relaunch(device, pkg) { return relaunches[device + "/" + pkg] || "" }
    function syncClipboardOnFocus(key) {}
    function setInFront(key, inFront) {}
    function dropFiles(key, urls) { return true }
    function enterWindow(key) {}
    function leaveWindow() {}
    property var touches: []
    function touch(key, kind, x, y) { touches = touches.concat([kind]) }
    // The real mouse (#1856): each message as "x y buttons dx dy", or "away".
    property var mice: []
    function mouse(key, x, y, buttons, dx, dy, away) {
        mice = mice.concat([away ? "away" : [x.toFixed(2), y.toFixed(2), buttons, dx, dy].join(" ")])
    }
    // The phones that take one.
    property var mousePhones: []
    function takesMouse(device) { return mousePhones.indexOf(device) >= 0 }
    function requestControl(key) { controlRequests = controlRequests.concat([key]) }
    property int scrolls: 0
    function scroll(key, x, y, dx, dy) { scrolls++ }
    function screenshotClipboard(key) {}
    function screenshotFile(key) {}
    function toggleRecording(key) {}
    function text(key, t) { texts = texts.concat([t]) }
    function paste(key) {}
    function stop(key) { pcCalls = pcCalls.concat(["stop|" + key]) }
    function reopen(key) { pcCalls = pcCalls.concat(["reopen|" + key]) }
    function setDark(key, on) {}
    function setFlexible(key, on) {}
    function setStayAwake(key, on) {}
    function setScreenOff(key, on) {}
    function rotate(key, landscape) {}
    function toggleSound() {}

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    property string keepScreenOffPhones: "[]"
    property string keyboardDevice: ""
    function keyboardPaste(device) {}
    function keyboardPress(device, name) {}
    function keyboardText(device, text) {}
    function setKeepScreenOff(device, on) {}
    property var started: []
    function start(device) { started = started.concat([device]) }
    function stopKeyboard() {}
    function toggleKeyboard(device) {}

    // HDC control of a HarmonyOS phone (#541): each call kept as [name, device, value].
    function setHdcEnabled(device, on) { hdcCalls = hdcCalls.concat([["enabled", device, on]]) }
    function setHdcProgram(device, url) { hdcCalls = hdcCalls.concat([["program", device, url]]) }
    function setHdcTarget(device, target) { hdcCalls = hdcCalls.concat([["target", device, target]]) }
    function refreshHdcTargets(device) { hdcCalls = hdcCalls.concat([["refresh", device, ""]]) }
    function addHdcWireless(device, address) { hdcCalls = hdcCalls.concat([["wireless", device, address]]) }
    function testHdc(device) { hdcCalls = hdcCalls.concat([["test", device, ""]]) }
}
