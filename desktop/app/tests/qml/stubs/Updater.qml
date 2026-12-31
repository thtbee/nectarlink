// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Updater in QML tests: this copy doesn't update
// itself and nothing is on offer.
QtObject {
    property bool whatsNewPending: false
    property bool canInstallUnattended: false
    property bool offForAnotherAccount: false
    property bool canUpdate: false
    // Installed only for this account.
    property bool onlyMe: false
    property int installForEveryoneCalls: 0
    function installForEveryone() { installForEveryoneCalls++ }
    property bool updateBusy: false
    property double updateCheckedAt: 0
    property double updateProgress: 0
    property string updateStatus: ""
    property string updateVersion: ""
    property string lastUpdate: ""
    property string goBackTo: ""
    property double goBackUntil: 0
    property int goBackCalls: 0
    function askAboutGoingBack() { goBackAsked("everything") }
    signal goBackAsked(string keeps)
    function goBack() { goBackCalls++ }
    // How many times each was asked for.
    property int checkForUpdatesCalls: 0
    property int installUpdateCalls: 0
    function checkForUpdates() { checkForUpdatesCalls++ }
    function installUpdate() { installUpdateCalls++ }
    // What whatsNew() answers, as the app's JSON.
    property string whatsNewJson: JSON.stringify({ version: "0.1.7", mode: "empty", newCount: 0, groups: [], url: "" })
    function whatsNew() { return whatsNewJson }
    // As the app's: closing What's new marks its notes seen.
    function markWhatsNewSeen() { whatsNewPending = false }
    signal whatsNewRequested()
    function openWhatsNew() { whatsNewRequested() }
}
