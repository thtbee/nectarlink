// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// What a ListView's rows need besides a `Glide` each (which the delegate has
// as `glide`), beside the view in its parent:
//
//     ListGlides { id: glides; view: list }
//     ListView {
//         id: list
//         remove: RowLeaves { on: !glides.fresh }
//         delegate: Item {
//             readonly property Glide glide: Glide { moves: !glides.fresh }
//             ListView.onAdd: if (!glides.fresh) glide.come(0, Theme.rowTravel)
//         }
//     }
//
// - When something above the list opens or closes and the list is moved, its
//   rows go along from where they were. One that hangs from the bottom goes
//   by its lower edge. The list itself, and what it's clipped by, is in its
//   place at once.
// - `refill()`: these are other rows now (another conversation, a search,
//   older ones read), and they're just there. Call it in the same turn as the
//   change, before or after.
// - `shift(y)`: the page scrolled the list by that much itself, to stay at
//   the end.
// `offset` is how far the rows still are from their place, for what's drawn
// behind them.
Item {
    id: glides
    required property ListView view
    readonly property bool fresh: settle.running
    readonly property real offset: way.value

    readonly property real _edge: view.y + (view.verticalLayoutDirection === ListView.BottomToTop ? view.height : 0)
    property real _was: 0
    property bool _ready: false

    visible: false

    function refill() {
        settle.restart()
        Qt.callLater(glides._lay)
    }
    // Rows are made in here, which can take longer than the timer. Hidden, they
    // wait until they're seen.
    function _lay() {
        if (view.visible)
            view.forceLayout()
        settle.restart()
    }
    function shift(y) {
        const win = view.Window.window
        if (y === 0 || isNaN(y) || fresh || Theme.reduceMotion || !view.visible || !win || win.placing === true
                || Math.abs(y) > view.height)
            return
        const rows = view.contentItem.children
        for (let i = 0; i < rows.length; i++) {
            if (rows[i].glide instanceof Glide)
                rows[i].glide.shift(0, y)
        }
        way.value += y
        way.kick()
    }
    on_EdgeChanged: {
        const by = _was - _edge
        _was = _edge
        if (_ready)
            shift(by)
    }
    Component.onCompleted: {
        _was = _edge
        _ready = true
    }

    MotionSpring {
        id: way
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
        enabled: !Theme.reduceMotion
    }
    // As long as a Glide takes a row for one that has only just been made.
    Timer { id: settle; interval: 100 }
}
