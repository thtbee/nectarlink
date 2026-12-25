// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// A page for tst_pagehost.qml that goes from memory after a while, says when
// it's busy, and opens again where it was.
Item {
    property bool active: true
    property bool keepBuilt: false
    property int place: 0
    visible: active
    function savedState() { return { place: place } }
    function restoreState(state) { place = state.place }
}
