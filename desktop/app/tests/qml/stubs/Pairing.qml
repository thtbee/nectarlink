// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Pairing in QML tests: a QR code shows and nobody asks.
QtObject {
    property string state: "hosting"
    property string qrPath: ""
    property int qrSize: 0
    property double expiresAt: 0
    property string code: ""
    property string peerName: ""
    property string peerKind: ""
    property string askName: ""
    property bool asking: false
    property string failure: ""
    property string blocker: ""
    property string vpn: ""
    property string publicNetwork: ""
    property bool reachBusy: false
    property var nearby: []
    // What was asked, in order.
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function start() { record("start") }
    function pairNearby(device) { record("pairNearby|" + device) }
    function compareAsk() {
        record("compareAsk")
        asking = false
        state = "comparing"
    }
    function ignoreAsk() {
        record("ignoreAsk")
        asking = false
    }
    function confirm(match) { record("confirm|" + match) }
    function cancel() { record("cancel") }
    // Not recorded: the panel looks by itself while its code shows.
    property int reachChecks: 0
    function checkReach() { reachChecks++ }
    function allowInFirewall() { record("allowInFirewall") }
    function makePrivate() { record("makePrivate") }
    function setNearbyShown(shown) {}
    function installQr() { return JSON.stringify({ path: "M0 0h1v1h-1z", size: 29 }) }
}
