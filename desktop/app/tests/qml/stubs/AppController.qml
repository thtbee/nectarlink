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
    property string currentPage: "home"
    property string highlightTarget: ""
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
    function triggerHighlight(target) { highlightTarget = target }
    function styleShelfWindow(window) {}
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
    function featureState(feature) { return "" }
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
