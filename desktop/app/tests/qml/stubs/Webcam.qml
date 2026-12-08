// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Webcam in QML tests: the virtual camera add-on's
// state, the stream's, and the camera window's (Discussion 941).
QtObject {
    property bool addonRegistered: false
    property bool addonBusy: false
    property bool addonNeedsProgramFiles: false
    property bool addonNeedsSignedApp: false
    property bool addonNeedsApproval: false
    property string addonStatus: ""
    property int setupCalls: 0
    function setupAddon() { setupCalls++ }
    function openApprovalSettings() {}
    function removeAddon() { addonRegistered = false }

    property string phase: "streaming"
    property string camera: "back"
    property string statusText: ""
    property bool windowOpen: true
    property bool windowOwnsStream: false
    property string windowDevice: "phone-1"
    property string windowDeviceName: "Pixel"
    // What the window saved last time, as JSON.
    property string place: "{}"
    signal windowRaiseRequested()

    // What the window asked for.
    property int cameraSets: 0
    property bool windowPreview: false
    property string openedFor: ""
    property int closeCalls: 0
    property var lastPlace: null

    function setCamera(value) { camera = value; cameraSets++ }
    function setPreviewVisible(owner, on) { if (owner === "window") windowPreview = on }
    function openWindow(device) { openedFor = device }
    function closeWindow() { closeCalls++ }
    function windowPlace() { return place }
    function saveWindowPlace(x, y, width, height, onTop, turn) {
        lastPlace = { x: x, y: y, width: width, height: height, onTop: onTop, turn: turn }
    }

    function reset() {
        phase = "streaming"
        camera = "back"
        statusText = ""
        windowOwnsStream = false
        windowDevice = "phone-1"
        windowDeviceName = "Pixel"
        place = "{}"
        cameraSets = 0
        openedFor = ""
        closeCalls = 0
        lastPlace = null
    }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    property string activeDevice: ""
    property int height: 1080
    property bool mirror: false
    function selectPhone(device) {}
    property string selectedPhone: ""
    property string selectedPhoneName: ""
    function setMirrorImage(on) {}
    function setResolution(height) {}
    function setTorchOnStart(on) {}
    function start(device) {}
    function stop() {}
    property bool torch: false
    property bool uhd: false
}
