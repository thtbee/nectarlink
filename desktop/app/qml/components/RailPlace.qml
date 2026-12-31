// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Where an item of the rail stands: `slot` places of `pitch` down. It goes to
// another slot on a spring, as one picture, also from where it was let go of
// (`held`, at `heldAt`). Another pitch (the window's height) has it there at
// once. The rail's mark reads the item's own `y` and goes along, so this isn't
// a Glide, which leaves `y` as it is. Made with `fresh`, the item fades in.
QtObject {
    id: place
    required property Item item
    property int slot: 0
    property real pitch: 0
    property bool held: false
    property real heldAt: 0
    property bool fresh: false
    readonly property real y: way.value
    readonly property bool moving: way.running

    readonly property real _at: slot * pitch
    property int _slot: 0
    property bool _known: false
    on_AtChanged: _follow()
    onHeldChanged: if (!held) {
        way.jump(heldAt)
        way.kick()
    }
    function _follow() {
        const goes = _known && !held && (_slot !== slot || way.running)
        _slot = slot
        way.target = _at
        if (!goes)
            way.jump(_at)
    }

    readonly property MotionSpring _way: MotionSpring {
        id: way
        feel: Theme.springMove
        restDistance: 0.25
        restSpeed: 5
        enabled: !Theme.reduceMotion
    }
    readonly property NumberAnimation _fade: NumberAnimation {
        id: fade
        target: place.item
        property: "opacity"
        from: 0
        to: 1
        duration: Theme.fadeNormal
        easing.type: Easing.OutCubic
    }
    readonly property Binding _picture: Binding {
        target: place.item
        property: "layer.enabled"
        value: way.running && !place.held && !place.item.activeFocus
    }
    readonly property Binding _size: Binding {
        target: place.item
        property: "layer.textureSize"
        value: Qt.size(Math.round(place.item.width * place.item.Screen.devicePixelRatio),
                       Math.round(place.item.height * place.item.Screen.devicePixelRatio))
    }
    Component.onCompleted: {
        _slot = slot
        _known = true
        way.target = _at
        way.jump(_at)
        if (fresh)
            fade.start()
    }
}
