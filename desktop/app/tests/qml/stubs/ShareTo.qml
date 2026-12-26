// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust ShareTo (something shared from another app that
// waits for its device) in QML tests.
QtObject {
    property string waiting: ""
    property var picked: []
    property int cancels: 0
    function pick(device) { picked = picked.concat([device]); waiting = "" }
    function cancel() { cancels++; waiting = "" }
    function refresh() {}
}
