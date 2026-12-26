// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust HomeDiscovery in QML tests: no badges, nothing
// summarized for Home yet, Continuity Camera idle and LocalSend off.
QtObject {
    property int unreadMessagesBadge: 0
    property int missedCallsBadge: 0
    property int notificationsBadge: 0
    property string deviceBadges: ""
    property bool continuityCameraBusy: false
    property string continuityCameraStatus: ""
    property bool continuityPastePromptVisible: false
    property string continuityPastePromptTitle: ""
    property string continuityPastePromptBody: ""
    property bool localsendEnabled: false
    property bool localsendReceiving: false
    property string localsendPeersJson: "[]"
    property int localsendPairedHidden: 0
    function watchHomeSummary(device) {}
    function watchBadges(device) {}
    function setCallsOpen(open) {}
    function setNotificationsOpen(open) {}
    // What was asked, in order: "<call>" or "<call>|<argument>".
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function startContinuityCamera(kind) { record("startContinuityCamera|" + kind) }
    function cancelContinuityCamera() { record("cancelContinuityCamera") }
    // As the app's: an answer to the paste prompt closes it.
    function confirmContinuityPaste() {
        record("confirmContinuityPaste")
        continuityPastePromptVisible = false
    }
    function dismissContinuityPaste() {
        record("dismissContinuityPaste")
        continuityPastePromptVisible = false
    }
    function toggleLocalsend(enabled) { localsendEnabled = enabled }
    function refreshLocalsend() {}
    function allowUnencryptedLocalsend(id) { record("allowUnencryptedLocalsend|" + id) }
}
