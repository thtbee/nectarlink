// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// The Island's expanded pill content (380x88, on hover or an incoming call).
// IslandWindow places it inside the pill.
Item {
    id: expandedView
    required property Window islandWin
}
