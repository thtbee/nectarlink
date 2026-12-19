// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// The Files toolbar: the path bar (or a field to type a path), search, sort
// and more, or what can be done with the picked files.
Item {
    id: toolbar
    required property Item pane
    required property Item folderPane
    required property ListView fileList
    required property ContextMenu menu
    required property FileDialog addFilesPicker
}
