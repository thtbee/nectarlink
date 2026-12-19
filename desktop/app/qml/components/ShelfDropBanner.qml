// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The banner at the foot of the Shelf: drop or flick items here to send,
// what was just sent, and Undo while a send can still be cancelled.
Rectangle {
    id: dropBanner
    required property Window shelfWin
    required property DropArea shelfDropArea
    required property Item deviceDropZones
}
