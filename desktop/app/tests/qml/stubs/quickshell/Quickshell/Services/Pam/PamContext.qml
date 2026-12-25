// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQml

// Stands in for Quickshell's PamContext: it counts its transactions, and a test ends
// them with `completed`.
QtObject {
    property string config: ""
    property bool active: false
    property bool responseRequired: false
    property int starts: 0
    property int aborts: 0

    signal pamMessage()
    signal completed(int result)

    function start(): bool {
        active = true;
        starts++;
        return true;
    }

    function abort() {
        active = false;
        aborts++;
    }

    onCompleted: active = false
}
