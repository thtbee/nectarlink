// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust TransferList in QML tests. Like the real one, a test
// changes the rows first and `active` after.
ListModel {
    property int active: 0
    property int waitingCount: 0
    property var cancelledIds: []
    property var openedIds: []
    property var shownInFolderIds: []
    function cancel(id) { cancelledIds = cancelledIds.concat([id]) }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    function accept(id) {}
    function cancelAllQueued(device) {}
    function cancelQueueItem(id) {}
    function clearFinished() {}
    function clearFinishedQueue() {}
    property bool hasFailedOrExpiredQueue: false
    function open(id) { openedIds = openedIds.concat([id]) }
    function pause(id) {}
    function resume(id) {}
    function retryQueueItem(id) {}
    function send(device, urls) {}
    function sendHandoff(device, urls) {}
    property string sendQueue: "[]"
    function showInFolder(id) { shownInFolderIds = shownInFolderIds.concat([id]) }
}
