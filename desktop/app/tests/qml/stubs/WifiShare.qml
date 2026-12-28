// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust WifiShare (sharing one Wi-Fi network, #1781) in QML tests.
QtObject {
    property string offer: "{}"
    property string share: "{}"
    property string phones: "{}"
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function open(device) { record("open:" + device) }
    function pick(network) { record("pick:" + network) }
    function typeOne() { record("type") }
    function sharePicked() { record("share") }
    function shareTyped(name, password) { record("typed:" + name + ":" + password) }
    function close() { record("close") }
    function accept(offer, join) { record("accept:" + offer + ":" + join) }
    function decline(offer) { record("decline:" + offer) }
    function copyPassword(offer) { record("copy:" + offer) }
}
