// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's Now playing card: the player the phone or this PC has on. It takes
// no space while nothing plays (unless "Hide when nothing plays" is off).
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
        ownCard: true
        expanded: nowPlayingFrame.size === "l" || Preferences.mediaLayout === "full"
        listMaxRows: nowPlayingFrame.size === "s" ? 2 : 4
        phoneVolume: phoneControls.state ? phoneControls.state.volume : 65
    }
}
