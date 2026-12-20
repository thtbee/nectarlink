// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Home's quick settings card: the phone's toggles and this PC's, and Sound &
// display (ringer, volume, brightness).
HomeCardFrame {
    id: phoneControls
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
}
