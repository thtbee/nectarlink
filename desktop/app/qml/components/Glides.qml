// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Gives everything in a Column, Row, Flow or Grid a `Glide`, also what a
// Repeater in it makes: when one goes, the others close the gap, when one
// grows, the ones below move down, and a new one comes in. Put it in the
// layout, in front of what it holds:
//
//     Column {
//         Glides { id: glides }
//         Repeater { model: rows; delegate: ... }
//     }
//
// `leave(item, then)` for a row that's taken out here (Glide.leave).
// What's hidden and shown again counts as gone and come. What the layout
// starts with, and what comes while a page or the window moves, is just
// there.
//
// What has to be seen at once, such as a code to compare, says so with a
// `readonly property bool holdsStill: true` of its own.
//
// It looks at where things are when the layout has placed them, and makes a
// Glide only for what moves and only for as long: a page with hundreds of rows
// has one in each card for next to nothing.
Item {
    id: glides
    // The Column, Row, Flow or Grid.
    property Item of: parent
    property bool moves: true

    // Where each item was: item -> { x, y, seen, since }.
    property var _was: null
    // The glides there are now: item -> Glide.
    property var _now: new Map()
    property bool _filled: false
    // When the layout itself came on screen.
    property double _since: 0

    visible: false

    // The one for `item`, made if there's none; null for what isn't in it.
    function glideOf(item) {
        const g = _now.get(item)
        if (g)
            return g
        if (!of || !moves || !item || item.parent !== of)
            return null
        const made = one.createObject(glides, { item: item })
        _now.set(item, made)
        // Not kept if nothing comes of it.
        Qt.callLater(glides._sweep)
        return made
    }
    function leave(item, then) {
        const g = glideOf(item)
        if (g)
            g.leave(then)
        else
            then()
    }
    // Takes away the ones that are done, or whose item is gone.
    function _sweep() {
        // Asked for just before the page went.
        if (!_now)
            return
        for (const [item, g] of [..._now]) {
            if (g.moving || g.leaving)
                continue
            _now.delete(item)
            g.destroy()
        }
    }
    // What the layout leaves out: a Repeater, and what Qt draws an item's
    // layer with, which stands beside the item.
    function _unseen(child) {
        return child === glides || child instanceof Repeater || child instanceof ShaderEffectSource
            || child instanceof ShaderEffect || child.hasProxySource !== undefined
    }
    // The layout has placed what's in it. `still`: it's all just there.
    function _placed(still) {
        if (!of || !moves || !of.visible)
            return
        const first = _was === null
        const was = _was || new Map()
        const now = Date.now()
        const win = Window.window
        const placing = !win || win.placing === true
        const held = still || placing || Theme.reduceMotion || now - _since < 100
        const map = new Map()
        let top = NaN
        let news = 0
        for (let i = 0; i < of.children.length; i++) {
            const child = of.children[i]
            if (_unseen(child) || child.holdsStill === true)
                continue
            const before = was.get(child)
            const seen = child.visible
            // A layout doesn't place what has no size: its place is an old one.
            // Less than none is one that's closing (Grow).
            const there = seen && child.width > 0 && child.height !== 0
            const x = child.x, y = child.y
            const known = before !== undefined && before.seen
            map.set(child, { x: x, y: y, seen: seen, there: there, since: known ? before.since : now })
            if (!seen)
                continue
            if (!known) {
                // What it's filled with as it comes on screen is just there.
                if (!still && !first && _filled && !placing && now - _since >= 100)
                    glideOf(child).come(0, Theme.rowTravel, before === undefined ? Theme.stagger(news++) : 0)
                continue
            }
            const dx = before.x - x, dy = before.y - y
            if (dx === 0 && dy === 0)
                continue
            // One that's coming in goes on doing that, in its new place.
            if (held || !there || !before.there || now - before.since < 100) {
                if (placing && _now.has(child))
                    _now.get(child)._end()
                continue
            }
            // From one end of a long list to the other, nobody could follow it;
            // nor is it worth it where none of the way is in the window.
            if (isNaN(top))
                top = of.mapToItem(null, 0, 0).y
            if (Math.abs(dx) > win.width || Math.abs(dy) > win.height
                    || top + Math.max(y, before.y) + child.height < 0 || top + Math.min(y, before.y) > win.height)
                continue
            glideOf(child)._push(dx, dy)
        }
        for (const [item, g] of [..._now]) {
            if (map.has(item))
                continue
            _now.delete(item)
            g.destroy()
        }
        _was = map
    }
    Component {
        id: one
        Glide {
            told: true
            onMovingChanged: if (!moving) Qt.callLater(glides._sweep)
        }
    }
    Connections {
        target: glides.of
        enabled: glides.moves
        function onPositioningComplete() { glides._placed(false) }
        function onVisibleChanged() {
            if (!glides.of.visible) {
                for (const g of glides._now.values())
                    g._end()
                return
            }
            glides._since = Date.now()
            glides._placed(true)
        }
    }
    onMovesChanged: _placed(true)
    Component.onCompleted: Qt.callLater(() => { if (glides) glides._filled = true })
}
