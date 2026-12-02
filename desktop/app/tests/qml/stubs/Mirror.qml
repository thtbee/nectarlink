// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Mirror in QML tests: one window, the phone's whole
// screen, under control. Calls are counted, and the last resize kept.
QtObject {
    property string windows: JSON.stringify([{
        key: "test", name: "Pixel", phase: "showing", online: true, canControl: true, app: false
    }])
    property bool muted: false
    property var lastResize: null
    property var presses: []
    property var startedApps: []

    function reset() {
        startedApps = []
    }

    function startApp(device, app, label) {
        startedApps = startedApps.concat([{ device: device, app: app, label: label }])
    }
    function resize(key, w, h) { lastResize = { width: w, height: h } }
    function press(key, what) { presses = presses.concat([what]) }
    function saveGeometry(key, x, y, w, h) {}
    function changeZoom(key, steps) { return false }
    function zoomDisplay(key, w, h) {}
    function relaunch(device, pkg) { return "" }
    function syncClipboardOnFocus(key) {}
    function dropFiles(key, urls) { return true }
    function enterWindow(key) {}
    function leaveWindow() {}
    function touch(key, kind, x, y) {}
    function requestControl(key) {}
    function scroll(key, x, y, dx, dy) {}
    function screenshotClipboard(key) {}
    function screenshotFile(key) {}
    function toggleRecording(key) {}
    function text(key, t) {}
    function paste(key) {}
    function stop(key) {}
    function reopen(key) {}
    function setDark(key, on) {}
    function setFlexible(key, on) {}
    function setStayAwake(key, on) {}
    function setScreenOff(key, on) {}
    function rotate(key, landscape) {}
    function toggleSound() {}
}
