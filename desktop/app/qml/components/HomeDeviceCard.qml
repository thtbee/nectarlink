// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Home's phone card: its picture, name and connection, with Now playing beside
// them at Medium and Large.
HomeCardFrame {
    id: deviceFrame
    required property Item home
    required property HomeLayoutController arrange
    required property Item page
    required property HomePhoneControlsCard phoneControls
    required property HomeNicknameSheet nicknameSheet
}
