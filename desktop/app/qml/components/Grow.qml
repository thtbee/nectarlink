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
    // What's in it counts as visible though it's closed, for as long as it's looked through
    // (SettingsSection.reading).
    property bool reading: false

    implicitHeight: room.height
    // Closed, it takes no room at once. But a Column doesn't draw what has no
    // height, and it's still seen closing: until then it has one that comes to
    // nothing with the Column's spacing.
    height: _there && !open && parent instanceof Column ? -Math.max(0.000001, parent.spacing) : implicitHeight

    // Whether any of it is seen. Said once the edge knows whether it moves:
    // what's in it isn't gone for a moment as it starts to close.
    property bool _there: false
    function _look() { _there = open || edge.running }

    onVisibleChanged: edge.shown()
    Component.onCompleted: _look()
    // The room it takes, open or closed.
    Item {
        id: room
        height: grow.open ? inner.height : 0
        onHeightChanged: {
            edge.follow()
            grow._look()
        }
    }
    HeightEdge {
        id: edge
        item: room
        moves: grow.moves
        onRunningChanged: if (!running) grow._look()
    }
    Item {
        width: grow.width
        height: edge.value
        clip: edge.running
        visible: grow._there || grow.reading
        Item {
            id: inner
            objectName: "growContent"
            width: parent.width
            height: childrenRect.height
        }
        // Closed is closed: what's seen of it takes no more clicks.
        Loader {
            anchors.fill: parent
            active: grow._there && !grow.open
            sourceComponent: Shield { takesWheel: false }
        }
    }
    onOpenChanged: {
        if (open || room.height === 0)
            _look()
        if (open && moves && Theme.reduceMotion)
            fade.restart()
    }
    NumberAnimation {
        id: fade
        target: inner
        property: "opacity"
        from: 0
        to: 1
        duration: Theme.fadeFast
    }
}
