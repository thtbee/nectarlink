// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Takes the clicks meant for something that's on its way out and still seen:
// a row that left its list, a dialog that closes, the page that's left. It
// stands over that, or between it and what's on top. What's under it isn't
// disabled, or its buttons would turn grey as it goes, and a drag begun there
// would be dropped.
MouseArea {
    // Off: the wheel goes to what's under it, such as the list a row was in.
    property bool takesWheel: true
    acceptedButtons: Qt.AllButtons
    hoverEnabled: true
    preventStealing: true
    onWheel: (wheel) => wheel.accepted = takesWheel
    // A press goes past a MouseArea to the pointer handlers under it (#1309).
    TapHandler {
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }
}
