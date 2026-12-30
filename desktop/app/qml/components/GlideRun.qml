// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// One movement of a Glide's item, from where it's drawn now to its place: the
// springs, the picture it is meanwhile, and how much of it is there as it
// comes. Made by Glide, not by pages.
QtObject {
    id: run
    required property Item item
    signal ended()

    property real _seen: 1
    property bool _over: false
    // The layer is this movement's, not the item's own.
    property bool _pictured: false
    property var _others: []

    // From that much further away, as fast as it's going already.
    function push(dx, dy) {
        alongX.value += dx
        alongY.value += dy
        _go()
    }
    function come(x, y, waitFor) {
        fade.stop()
        _seen = 0
        fade.duration = Theme.reduceMotion ? Theme.fadeFast : Theme.fadeNormal
        alongX.value = x
        alongY.value = y
        if (waitFor > 0) {
            wait.interval = waitFor
            wait.start()
        } else {
            fade.start()
            _go()
        }
        _picture()
    }
    // At once: as if it had never moved.
    function end() {
        if (_over)
            return
        _over = true
        wait.stop()
        fade.stop()
        _seen = 1
        alongX.jump(0)
        alongY.jump(0)
        if (item) {
            item.layer.enabled = false
            item.transform = _others
        }
        ended()
    }
    function _go() {
        alongX.kick()
        alongY.kick()
        _picture()
        _check()
    }
    function _check() {
        if (!_over && !alongX.running && !alongY.running && !fade.running && !wait.running)
            end()
    }
    function _picture() {
        // Only a movement needs one: what fades in its place can do without, and
        // without a graphics card a picture is black where nothing is. Nor can
        // there be one of what has no height, as it closes (Grow).
        if (_over || Theme.reduceMotion || item.layer.enabled || item.width <= 0 || item.height <= 0)
            return
        const win = item.Window.window
        for (let p = win ? win.activeFocusItem : null; p; p = p.parent)
            if (p === item) return
        _pictured = true
        _fit()
    }
    // As large as the item, also when that gets taller on its way: a picture of
    // another size is drawn stretched. None of a very long one: 8 million
    // pixels are 32 MB. Nor of nothing.
    function _fit() {
        if (_over || !_pictured)
            return
        const dpr = item.Screen.devicePixelRatio
        const across = Math.round(item.width * dpr), down = Math.round(item.height * dpr)
        const fits = across > 0 && down > 0 && across * down <= 8e6 && down <= 16000
        if (fits) {
            item.layer.smooth = true
            item.layer.textureSize = Qt.size(across, down)
        }
        item.layer.enabled = fits
    }

    readonly property Translate _shift: Translate {
        x: alongX.value
        y: alongY.value
    }
    component Along: MotionSpring {
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
        onRunningChanged: if (!running) Qt.callLater(run._check)
    }
    readonly property list<QtObject> _parts: [
        Connections {
            target: run.item
            function onWidthChanged() { run._fit() }
            function onHeightChanged() { run._fit() }
        },
        Along { id: alongX },
        Along { id: alongY },
        Timer {
            id: wait
            onTriggered: {
                fade.start()
                run._go()
            }
        },
        NumberAnimation {
            id: fade
            target: run
            property: "_seen"
            to: 1
            easing.type: Easing.OutCubic
            onRunningChanged: if (!running) Qt.callLater(run._check)
        },
        // It has its own opacity back after it.
        Binding {
            target: run.item
            property: "opacity"
            value: run._seen
            when: run._seen < 1
            restoreMode: Binding.RestoreBindingOrValue
        }
    ]

    Component.onCompleted: {
        const others = []
        for (let i = 0; i < item.transform.length; i++)
            others.push(item.transform[i])
        _others = others
        item.transform = others.concat([_shift])
    }
}
