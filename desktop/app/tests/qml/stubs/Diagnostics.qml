// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Diagnostics in QML tests: nothing checked yet, no
// relays, and Wake-on-LAN not set up.
QtObject {
    property bool doctorBusy: false
    // A JSON string, as the app's.
    property string doctorChecks: "[]"
    property string linkTestResults: ""
    property bool linkTestBusy: false
    property bool relayCheckBusy: false
    property string relayProbes: "[]"
    property string pcBeacon: ""
    property string bluetoothLinkStatus: ""
    // As `bluetooth_link::only_json`, and what was asked for.
    property string bluetoothOnlyPhones: "{}"
    property var bluetoothOnlyCalls: []
    function setBluetoothOnly(device, on) { bluetoothOnlyCalls = bluetoothOnlyCalls.concat([{ device: device, on: on }]) }
    property string keyPlace: ""
    property var keyringCalls: []
    function keepKeyInKeyring(on) { keyringCalls = keyringCalls.concat([on]) }
    property string wakeAdapter: ""
    property string wakeState: "none"
    property string dataRetentionSummary: "{}"
    // How many times the Connection Doctor was opened.
    property int doctorRuns: 0
    signal doctorRequested()
    function runDoctor() {
        doctorRuns += 1
        doctorRequested()
    }
    // The fixes asked for.
    property var doctorFixes: []
    function doctorFix(id) { doctorFixes = doctorFixes.concat(id) }
    function testConnection() {}
    property int turnOnBluetoothLinkCalls: 0
    property int pairOverBluetoothCalls: 0
    function turnOnBluetoothLink() { turnOnBluetoothLinkCalls++ }
    function pairOverBluetooth() { pairOverBluetoothCalls++ }
    function recheckBluetoothLink() {}
    function logsUrl() { return "" }
    signal logFound(string filter, string text)
    function findLog(filter) { logFound(filter, "") }
    // How many times Storage and privacy asked for its counts again.
    property int refreshDataRetentionCalls: 0
    function refreshDataRetention() { refreshDataRetentionCalls++ }
    function relaySnapshot() { return JSON.stringify({ servers: [], home: [], routes: [] }) }
    function editRelay(url, action) { return "" }
    function checkRelays() {}
    function networkInterfaces() { return "[]" }
    function selectRelayInterface(name) { return "" }
    function clearNotificationHistory() {}
    function clearMessageCache() {}
    function clearPhotoThumbnails() {}
    property int freePhoneCopiesCalls: 0
    function freePhoneCopies() { freePhoneCopiesCalls++ }
    function clearReceivedFileHistory() {}
    function clearEverything() {}
}
