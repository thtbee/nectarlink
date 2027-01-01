// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The lower edge of something that gets taller or shorter: `value` is where
// to draw it while `item`'s height, and the layout around it, are done
// already. It moves with what a `Glide` moves below it, so the two stay one
// gutter apart. Used by Card, HomeCardFrame and Grow; at once while a page or
// the window moves, and for what has only just been made or shown.
QtObject {
    id: edge
    property Item item: null
    property bool moves: true
    readonly property bool running: _run !== null
    readonly property real value: _run ? _run.value : _height

    property real _height: 0
    property double _since: 0
    property MotionSpring _run: null

    // `item`'s owner calls these from its own handlers: a Connections for each
    // card would cost more than the card.
    function follow() {
        const from = value
        _height = item.height
        const win = item.Window.window
        if (!moves || Theme.reduceMotion || !item.visible || !win || win.placing === true || Date.now() - _since < 100) {
            _stop()
            return
        }
        if (!_run)
            _run = runs.createObject(edge, { value: from, target: from })
        _run.target = _height
        // Too little to move: it's there already, and never says it settled.
        if (!_run.running)
            _stop()
    }
    function shown() {
        _since = Date.now()
        _stop()
    }
    function _stop() {
        if (_run) {
            const run = _run
            _run = null
            run.destroy()
        }
    }
    readonly property Component runs: Component {
        MotionSpring {
            feel: Theme.springMove
            restDistance: 0.2
            restSpeed: 12
            onSettled: edge._stop()
        }
    }
    Component.onCompleted: {
        _since = Date.now()
        _height = item.height
    }
}
