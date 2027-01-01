// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A ListView's or GridView's `remove`: the row goes to the side and fades, as
// one picture, while the others close the gap (a Glide in the delegate). With
// `reuseItems` the delegate calls Glide's aside() and anew(): when another row
// changes its height meanwhile, Qt breaks this off and puts the row aside to
// use it again, but leaves it on the screen.
//
//     ListView { remove: RowLeaves {} }
Transition {
    id: leaves
    // Off while the list is filled anew, as for another search.
    property bool on: true
    enabled: on
    // The row's own Glide leaves it to this: it would draw it back to where it was.
    readonly property QtObject nobody: QtObject { property bool goes }
    function glideOf(row) {
        // Or the row says it itself, as a photo's tile does.
        if (row && row.goes !== undefined)
            return row
        const kids = row ? row.children : []
        for (let i = 0; i < kids.length; i++) {
            if (kids[i] instanceof Glide) return kids[i]
        }
        return row && row.glide instanceof Glide ? row.glide : nobody
    }
    readonly property real way: Theme.reduceMotion ? 0
        : (Qt.application.layoutDirection === Qt.RightToLeft ? -Theme.pageTravel : Theme.pageTravel)
    SequentialAnimation {
        PropertyAction { target: leaves.glideOf(leaves.ViewTransition.item); property: "goes"; value: true }
        PropertyAction { property: "layer.enabled"; value: !Theme.reduceMotion }
        ParallelAnimation {
            NumberAnimation { property: "opacity"; to: 0; duration: Theme.leaveTime; easing.type: Easing.InQuad }
            NumberAnimation {
                property: "x"
                // In a grid it isn't at 0.
                to: leaves.ViewTransition.item ? leaves.ViewTransition.item.x + leaves.way : leaves.way
                duration: Theme.leaveTime
                easing.type: Easing.InQuad
            }
        }
        PropertyAction { property: "layer.enabled"; value: false }
    }
}
