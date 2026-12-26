// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// What Home's Phone controls card shows (#1093). Every size has the toggles
// chosen, the phone's and this PC's (Phone as speaker, Play on phone, Phone
// sound on this PC, Phone as microphone), on one grid. Medium adds Phone
// sound volume while phone sound plays here, and Large opens Sound and
// display (ringer, volumes, brightness).
//
// The card's Sound and display button opens and closes that part at any size
// without touching the card's saved size: only Customize changes the size,
// and a new size shows what that size shows.
QtObject {
    id: sections

    // The card's saved size: "s", "m" or "l".
    property string size: "m"
    property bool connected: false

    // Sound and display is open: Large opens it, the button opens or closes it.
    property bool soundOpen: size === "l"
    onSizeChanged: soundOpen = size === "l"

    readonly property bool soundShown: connected && soundOpen
    // Phone sound volume: from Medium up, or with Sound and display open.
    readonly property bool extrasShown: size !== "s" || soundOpen

    function toggleSound() {
        soundOpen = !soundOpen
    }

    // The toggles to show, in the order chosen. `handoff` is the card's
    // MediaHandoffToggles (this PC's four); `phoneCan(id)` says whether the
    // connected phone can switch one of its own.
    function toggles(chosen, handoff, phoneCan) {
        return (chosen || []).filter(t => handoff.owns(t)
            ? handoff.shows(t)
            : connected && phoneCan(t))
    }
}
