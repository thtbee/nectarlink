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
    property bool doctorBusy: false
    property var doctorChecks: []
    property var commandPaletteResults: []
    property double commandPaletteOpenMs: 0
    signal activateRequested()
    function workArea() { return null }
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
