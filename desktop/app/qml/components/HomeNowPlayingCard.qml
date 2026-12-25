// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Home's Now playing card, while the phone card is Small.
HomeCardFrame {
    id: nowPlayingFrame
    required property Item home
    required property HomeLayoutController arrange
    required property HomePhoneControlsCard phoneControls

    idle: home.media.activeMediaRow < 0
    restingNote: qsTranslate("HomePage", "Shows when something plays")

    HomePlayerPanel {
        width: parent.width
        media: home.media
        active: !arrange.playerInDevice
        ownCard: true
        expanded: nowPlayingFrame.size === "l" || Preferences.mediaLayout === "full"
        listMaxRows: nowPlayingFrame.size === "s" ? 2 : 4
        phoneVolume: phoneControls.state ? phoneControls.state.volume : 65
    }
}
