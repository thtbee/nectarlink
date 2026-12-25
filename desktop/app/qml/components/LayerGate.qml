// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQml

// Whether an item's layer is on (`layer.enabled: gate.on`): on as soon as
// it's wanted, and off only once whatever Qt is in the middle of is done.
//
// Turning a layer off deletes, right away, the items Qt draws it with, which
// sit beside the item in its parent. When a window's display scale changes
// (moved to a monitor with another scale, or the scale changed), Qt walks
// every item in the window and reloads images as it goes. An image that
// reloads is Loading again for a moment, and a layer that followed it went
// off in the middle of that walk, which then read the deleted items and
// crashed (#1260).
QtObject {
    property bool wanted: false
    property bool on: false

    function settle() { on = wanted }

    onWantedChanged: {
        if (wanted)
            on = true
        else
            Qt.callLater(settle)
    }
    Component.onCompleted: on = wanted
}
