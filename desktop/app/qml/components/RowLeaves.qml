// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A ListView's or GridView's `remove`: the row goes to the side and fades, as
// one picture, while the others close the gap (a Glide in the delegate).
//
//     ListView { remove: RowLeaves {} }
Transition {
    id: leaves
    // Off while the list is filled anew, as for another search.
    property bool on: true
    enabled: on
    SequentialAnimation {
        PropertyAction { property: "layer.enabled"; value: true }
        ParallelAnimation {
            NumberAnimation { property: "opacity"; to: 0; duration: Theme.leaveTime; easing.type: Easing.InQuad }
            NumberAnimation {
                property: "x"
                to: Theme.reduceMotion ? 0
                    : (Qt.application.layoutDirection === Qt.RightToLeft ? -Theme.pageTravel : Theme.pageTravel)
                duration: Theme.leaveTime
                easing.type: Easing.InQuad
            }
        }
        PropertyAction { property: "layer.enabled"; value: false }
    }
}
