// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The Shelf's phone picker and search field, under its header.
Row {
    id: pickerAndSearch
    required property Window shelfWin
    required property Flickable contentFlick
    required property ContextMenu deviceMenu
}
