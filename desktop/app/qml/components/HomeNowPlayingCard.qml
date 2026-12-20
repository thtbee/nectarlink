// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's Now playing card, while the phone card is Small.
HomeCardFrame {
    id: nowPlayingFrame
    required property Item home
    required property HomeLayoutController arrange
    required property HomePhoneControlsCard phoneControls
}
