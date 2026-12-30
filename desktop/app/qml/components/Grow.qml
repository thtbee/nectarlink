// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Something that opens and closes under its header: closed, it takes no room;
// opening, its lower edge moves down over what's in it, and what's below makes
// room (put `Glides` in the column they're all in). What's in it stands still
// and is whole from the start, so nothing is laid out again on the way.
//
//     Column {
//         Glides {}
//         Header { onClicked: more.open = !more.open }
//         Grow { id: more; width: parent.width; Column { ... } }
//     }
//
// A Card grows by itself, whatever changes in it.
Item {
    id: grow
    property bool open: false
    // Off: open and closed at once.
    property bool moves: true
    default property alias content: inner.data
    readonly property bool moving: edge.running

    implicitHeight: open ? inner.height : 0
    height: implicitHeight

    onHeightChanged: edge.follow()
    onVisibleChanged: edge.shown()
    HeightEdge {
        id: edge
        item: grow
        moves: grow.moves
    }
    Item {
        width: grow.width
        height: edge.value
        clip: edge.running
        visible: grow.open || edge.running
        Item {
            id: inner
            objectName: "growContent"
            width: parent.width
            height: childrenRect.height
        }
    }
    onOpenChanged: if (open && moves && Theme.reduceMotion) fade.restart()
    NumberAnimation {
        id: fade
        target: inner
        property: "opacity"
        from: 0
        to: 1
        duration: Theme.fadeFast
    }
}
