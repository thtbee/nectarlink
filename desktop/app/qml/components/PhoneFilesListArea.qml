// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The Files list of the folder shown, with what to say when it has nothing
// to show, and where files dropped in land.
Item {
    required property Item pane
    required property Item heads
    required property ContextMenu menu
    required property ListModel rowModel
}
