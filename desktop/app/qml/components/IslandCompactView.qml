// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// The Island's compact pill content (340x40): the left slot, the title and
// the media controls. IslandWindow places it inside the pill.
Item {
    id: compactView
    required property Window islandWin
}
