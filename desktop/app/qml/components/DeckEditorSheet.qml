// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The sheet to add or edit a Deck tile.
Sheet {
    id: editorSheet
    required property Item page
    required property FileDialog imagePicker
    required property FileDialog appFilePicker
}
