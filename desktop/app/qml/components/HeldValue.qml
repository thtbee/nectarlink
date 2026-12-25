// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// What a slider shows for something on the phone: where the user puts it,
// held until the phone reports about that value or a few seconds pass, so it
// doesn't jump back and forth while the answer is on its way. Bind `actual`
// to what the phone reports.
Timer {
    id: value
    property real actual: 0
    // A report this close is the answer: a phone's volume has 15 or so steps.
    property real tolerance: 7
    property real held: -1
    property bool dragging: false
    readonly property real shown: held >= 0 ? held : actual

    interval: 3000
    onTriggered: drop()
    onActualChanged: if (!dragging && held >= 0 && Math.abs(actual - held) <= tolerance) drop()

    // While the pointer has it.
    function drag(to) {
        stop()
        dragging = true
        held = to
    }
    // Let go there, or moved there with a key.
    function set(to) {
        dragging = false
        held = to
        restart()
    }
    function drop() {
        stop()
        dragging = false
        held = -1
    }
}
