// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The right side of the Photos toolbar: the camera, scan and Select actions.
Row {
    id: normalRightRow
    required property Item page
    required property Item gridPane
    required property FolderDialog defaultFolderPicker
}
