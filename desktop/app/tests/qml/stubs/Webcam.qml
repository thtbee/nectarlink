// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    property string source: "camera"
    property string activeSource: "camera"
    property bool phoneScreenSupported: true
    property bool videoFileSupported: true
    property bool pcWindowSupported: true
    property bool canStart: true
    property string videoFile: ""
    property string videoFileName: ""
    property string pcWindowId: ""
    property string pcWindowTitle: ""
    property string pcWindows: "[]"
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
    property var sourceSelects: []
    property var chosenVideoFiles: []
    property int clearVideoCalls: 0
    property int refreshWindowsCalls: 0
    property var selectedPcWindows: []
    property bool windowPreview: false
    property string openedFor: ""
    property int closeCalls: 0
    property var lastPlace: null

    // The streaming camera's controls, as JSON; empty when it has none.
    property string controls: ""
    property var focusTaps: []
    property var focusModes: []
    property var focusDistances: []
    property var exposures: []
    property var exposureLocks: []
    property var whiteBalances: []
    function focusAt(x, y, hold) { focusTaps.push({ x: x, y: y, hold: hold }) }
    function setFocusMode(mode) { focusModes.push(mode) }
    function setFocusDistance(distance) { focusDistances.push(distance) }
    function setExposure(value) { exposures.push(value) }
    function setExposureLock(on) { exposureLocks.push(on) }
    function setWhiteBalance(mode) { whiteBalances.push(mode) }

    function setCamera(value) { camera = value; cameraSets++ }
    function selectSource(value) { source = value; sourceSelects.push(value) }
    function chooseVideoFile(path) {
        chosenVideoFiles.push(path)
        videoFile = path
        const parts = path.split(/[\\/]/)
        videoFileName = parts.length > 0 ? parts[parts.length - 1] : path
    }
    function clearVideoFile() {
        clearVideoCalls++
        videoFile = ""
        videoFileName = ""
    }
    function refreshPcWindows() { refreshWindowsCalls++ }
    function selectPcWindow(id, title) {
        pcWindowId = id
        pcWindowTitle = title
        selectedPcWindows.push({ id: id, title: title })
    }
    // Whether Home wants the picture, as the last call said.
    property bool homePreview: false
    function setPreviewVisible(owner, on) {
        if (owner === "window")
            windowPreview = on
        else if (owner === "home")
            homePreview = on
    }
    function openWindow(device) { openedFor = device }
    function closeWindow() { closeCalls++ }
    function windowPlace() { return place }
    function saveWindowPlace(x, y, width, height, onTop, turn) {
        lastPlace = { x: x, y: y, width: width, height: height, onTop: onTop, turn: turn }
    }

    function reset() {
        phase = "streaming"
        camera = "back"
        source = "camera"
        activeSource = "camera"
        phoneScreenSupported = true
        videoFileSupported = true
        pcWindowSupported = true
        canStart = true
        videoFile = ""
        videoFileName = ""
        pcWindowId = ""
        pcWindowTitle = ""
        pcWindows = "[]"
        statusText = ""
        windowOwnsStream = false
        windowDevice = "phone-1"
        windowDeviceName = "Pixel"
        place = "{}"
        controls = ""
        focusTaps = []
        focusModes = []
        focusDistances = []
        exposures = []
        exposureLocks = []
        whiteBalances = []
        cameraSets = 0
        sourceSelects = []
        chosenVideoFiles = []
        clearVideoCalls = 0
        refreshWindowsCalls = 0
        selectedPcWindows = []
        openedFor = ""
        closeCalls = 0
        lastPlace = null
        activeDevice = ""
        starts = []
        selectedPhones = []
        autoStart = false
        autoStartSupported = true
    }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    property string activeDevice: ""
    property int height: 1080
    property bool mirror: false
    // What Home started (the phone's ID, or "" for a window or video file) and picked.
    property var starts: []
    property var selectedPhones: []
    function selectPhone(device) { selectedPhones.push(device) }
    property string selectedPhone: ""
    property string selectedPhoneName: ""
    function setMirrorImage(on) {}
    function setResolution(height) {}
    function setTorchOnStart(on) {}
    function start(device) { starts.push(device) }
    function stop() {}
    property bool torch: false
    property bool autoStart: false
    property bool autoStartSupported: true
    function setStartWithApps(on) { autoStart = on }
    property bool uhd: false
}
