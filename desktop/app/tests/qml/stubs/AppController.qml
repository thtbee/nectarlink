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
    signal mediaFlyoutHoverLeft()
    function workArea() { return null }
    function startContinuityCamera(kind) {}
    function cancelContinuityCamera() {}
    function triggerHighlight(target) { highlightTarget = target }
    function styleShelfWindow(window) {}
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
    function phoneToggles(deviceId) { return "" }
    property bool edgeDropOpen: false
    property bool edgeDropHovering: false
    property bool edgeDropSent: false
    property bool edgeDropOnline: true
    property bool edgeDropOpenOnDevice: false
    property int edgeDropFileCount: 0
    property string edgeDropPhoneName: ""
    function styleEdgeDropWindow() {}
    function finishEdgeDropClose() { edgeDropOpen = false }
    function closeCommandPalette() {}
    function noteCommandPaletteShown() {}
    function runCommandPalette(id) {}
    function searchCommandPalette(query) {}
    property string copied: ""
    function copyText(text) { copied = text }
    function checkForUpdates() {}
    function runDoctor() {}
    function doctorFix(id) {}
}
