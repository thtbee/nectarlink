// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    property var queueCalls: []
    function cancel(id) { cancelledIds = cancelledIds.concat([id]) }

    // What SettingsPage, HomePage and PendingQueuePanel read.
    function accept(id) {}
    function cancelAllQueued(device) { queueCalls = queueCalls.concat([{ name: "cancelAllQueued", args: [device] }]) }
    function cancelQueueItem(id) { queueCalls = queueCalls.concat([{ name: "cancelQueueItem", args: [id] }]) }
    function clearFinished() {}
    function clearFinishedQueue() { queueCalls = queueCalls.concat([{ name: "clearFinishedQueue", args: [] }]) }
    property bool hasFailedOrExpiredQueue: false
    function open(id) { openedIds = openedIds.concat([id]) }
    function pause(id) {}
    function resume(id) { queueCalls = queueCalls.concat([{ name: "resume", args: [id] }]) }
    function retryQueueItem(id) { queueCalls = queueCalls.concat([{ name: "retryQueueItem", args: [id] }]) }
    function send(device, urls) {}
    function sendHandoff(device, urls) {}
    property string sendQueue: "[]"
    function showInFolder(id) { shownInFolderIds = shownInFolderIds.concat([id]) }
}
