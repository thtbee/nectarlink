// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A card that comes out of where it was asked for: a menu out of the pointer,
// a panel out of its button. It grows from `origin` as one picture, and fades
// where it is when it goes. For menus and panels that aren't a ContextMenu,
// which uses it too:
//
//     Item {
//         visible: pop.shown
//         PopOut {
//             id: pop
//             open: menu.opened
//             origin: Qt.point(width, 0)
//             width: 300; height: rows.height
//             Rectangle { anchors.fill: parent; ... }
//         }
//     }
//
// What's around it follows `shown` for what's seen and its own `opened` for
// keys and clicks: on its way out it takes none.
Picture {
    id: pop
    property bool open: false
    // Where it comes out of, in its own coordinates. Outside it, the nearest edge.
    property point origin: Qt.point(0, 0)
    readonly property bool shown: open || _seen > 0
    readonly property bool moving: grown.running || fade.running

    property real _seen: 0
    property bool _ready: false
    MotionSpring {
        id: grown
        feel: Theme.springMove
        prompt: true
        enabled: !Theme.reduceMotion
        restDistance: 0.002
        restSpeed: 0.05
    }
    NumberAnimation {
        id: fade
        target: pop
        property: "_seen"
        duration: Theme.fadeFast
    }
    function _follow() {
        if (open) {
            if (_seen === 0)
                grown.jump(0)
            grown.target = 1
        }
        // Gone before it had grown: it goes on where it is.
        grown.kick()
        fade.stop()
        fade.to = open ? 1 : 0
        fade.easing.type = open ? Easing.OutCubic : Easing.InQuad
        fade.start()
    }
    onOpenChanged: if (_ready) _follow()
    // One that's made open: once the spring in it is ready too.
    function _begin() {
        // Gone again in the same turn.
        if (_ended)
            return
        _ready = true
        if (open)
            _follow()
    }
    property bool _ended: false
    Component.onCompleted: Qt.callLater(_begin)
    Component.onDestruction: _ended = true

    enabled: open
    on: moving && !Theme.reduceMotion
    opacity: _seen
    transform: Scale {
        origin.x: Math.max(0, Math.min(pop.width, pop.origin.x))
        origin.y: Math.max(0, Math.min(pop.height, pop.origin.y))
        xScale: Theme.menuScale + (1 - Theme.menuScale) * grown.value
        yScale: xScale
    }
}
