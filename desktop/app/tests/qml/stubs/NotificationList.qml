// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust NotificationList in QML tests.
QtObject {
    property int count: 0
    property int alertCount: 0
    property int alertRevision: 0
    property string latestApp: ""
    property string latestTitle: ""
    property string latestIcon: ""
    property string latestDevice: ""
    property string latestKey: ""
    property string undoLabel: ""
    property bool historyEnabled: false
    property string apps: "[]"
    property string search: ""
    property string deviceFilter: ""
    property string previewDevice: ""
    property int previewLimit: 0
    property int visibleCount: 0
    property bool hasDismissible: false

    property var dismissCalls: []
    property var dismissGroupCalls: []
    property var dismissAllCalls: []
    property var copyTextCalls: []
    property var copyCodeCalls: []
    property var replyCalls: []
    property var runActionCalls: []
    property var toggleGroupCalls: []
    property int undoDismissCount: 0
    property int clearUndoCount: 0
    property var appRules: ({})
    // The apps with a version for this PC.
    property var pcApps: []
    property var removeAppCalls: []
    property var markSeenCalls: []
    // Whether a notification opens in Messages or Calls (the setting on, and
    // the phone able to show it there), and what was asked of it.
    property bool opensInApp: false
    property var openInAppCalls: []

    function reset() {
        count = 0
        alertCount = 0
        alertRevision = 0
        latestApp = ""
        latestTitle = ""
        latestIcon = ""
        latestDevice = ""
        latestKey = ""
        undoLabel = ""
        rowKeys = []
        dismissCalls = []
        dismissGroupCalls = []
        dismissAllCalls = []
        copyTextCalls = []
        copyCodeCalls = []
        replyCalls = []
        runActionCalls = []
        toggleGroupCalls = []
        undoDismissCount = 0
        clearUndoCount = 0
        appRules = ({})
        pcApps = []
        removeAppCalls = []
        setOwnPopupsCalls = []
        markSeenCalls = []
        opensInApp = false
        openInAppCalls = []
        pictures = ({})
        shapes = ({})
        openPictureCalls = []
    }

    function countFor(device) { return count }
    // The rows a test shows, as "<device>|<key>".
    property var rowKeys: []
    function rowOf(device, key) { return rowKeys.indexOf(device + "|" + key) }
    function dismiss(device, key) { dismissCalls = dismissCalls.concat([{ device: device, key: key }]) }
    function dismissGroup(device, app) { dismissGroupCalls = dismissGroupCalls.concat([{ device: device, app: app }]) }
    function dismissAll(device) { dismissAllCalls = dismissAllCalls.concat([device]) }
    function toggleGroup(app) { toggleGroupCalls = toggleGroupCalls.concat([app]) }
    function undoDismiss() { undoDismissCount += 1; undoLabel = "" }
    function clearUndo() { clearUndoCount += 1; undoLabel = "" }
    function runAction(device, key, action) { runActionCalls = runActionCalls.concat([{ device: device, key: key, action: action }]) }
    function reply(device, key, action, text) { replyCalls = replyCalls.concat([{ device: device, key: key, action: action, text: text }]) }
    function copyCode(code) { copyCodeCalls = copyCodeCalls.concat([code]) }
    function copyText(title, text) { copyTextCalls = copyTextCalls.concat([{ title: title, text: text }]) }
    function appRule(app) { return appRules[app] || "show" }
    function setAppRule(app, rule) {
        const next = Object.assign({}, appRules)
        next[app] = rule
        appRules = next
    }
    property var setOwnPopupsCalls: []
    function setOwnPopups(app, on) { setOwnPopupsCalls = setOwnPopupsCalls.concat([{ app: app, on: on }]) }
    function runsOnPc(app) { return pcApps.indexOf(app) >= 0 }
    // The pictures there are, by imageId, and which were opened outside the app.
    property var pictures: ({})
    property var openPictureCalls: []
    function picture(image) { return pictures[image] || "" }
    // Their height for their width, where it's known before they've loaded.
    property var shapes: ({})
    function pictureShape(image) { return shapes[image] || 0 }
    function openPicture(image) { openPictureCalls = openPictureCalls.concat([image]) }
    function markSeen(device, key) { markSeenCalls = markSeenCalls.concat([{ device: device, key: key }]) }
    function canOpenInApp(device, key) { return opensInApp }
    function openInApp(device, key) {
        openInAppCalls = openInAppCalls.concat([{ device: device, key: key }])
        return opensInApp
    }
    function removeApp(app) { removeAppCalls = removeAppCalls.concat([app]) }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    function clearHistory() {}
    function setHistoryEnabled(on) {}
}
