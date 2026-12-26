// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Quick actions at the Small size (#1084): one row of same-size tiles
// (QuickActionTile), sharing the width as the phone's toggles do.
//
// When the row can't give every tile `minTileWidth`, it folds onto more
// rows rather than scrolling, so every action stays in sight and on the
// Tab order: the rows are filled evenly (8 actions that fit 5 a row make
// two rows of 4) and every tile keeps the same size.
//
// The delegate sets `width: strip.tileWidth` and `height: strip.tileHeight`.
Item {
    id: strip
    property alias model: repeater.model
    property alias delegate: repeater.delegate
    property real spacing: 6
    // Narrowest a tile gets before the row folds; grows with Text size.
    property real minTileWidth: Math.round(72 * Math.max(1, Theme.textScale))
    readonly property alias count: repeater.count

    readonly property int fitPerRow: Math.max(1, Math.floor((width + spacing) / (minTileWidth + spacing)))
    readonly property int rows: count > 0 ? Math.ceil(count / fitPerRow) : 0
    readonly property int columns: rows > 0 ? Math.ceil(count / rows) : 1
    readonly property real tileWidth: Math.max(0, (width - spacing * (columns - 1)) / columns)
    // The tallest tile's height, so a name on two lines makes every tile
    // in the strip that tall and the row stays even.
    readonly property real tileHeight: {
        let tallest = 52
        // Tiles come and go after the count changes; this sees them.
        if (strip._itemsRevision < 0)
            return tallest
        for (let i = 0; i < repeater.count; i++) {
            const item = repeater.itemAt(i)
            if (item)
                tallest = Math.max(tallest, item.implicitHeight)
        }
        return Math.ceil(tallest)
    }
    property int _itemsRevision: 0

    function itemAt(index) { return repeater.itemAt(index) }

    implicitHeight: grid.implicitHeight

    Grid {
        id: grid
        width: parent.width
        columns: strip.columns
        spacing: strip.spacing
        Repeater {
            id: repeater
            onItemAdded: strip._itemsRevision++
            onItemRemoved: strip._itemsRevision++
        }
    }
}
