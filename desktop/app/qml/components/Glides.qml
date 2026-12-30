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
// there. A layout that opens can have its first few come one after the other:
// `opens: true`.
Item {
    id: glides
    property Item of: parent
    property bool moves: true
    property bool opens: false

    property var _held: []
    property bool _filled: false
    // The layout itself is on screen, and has been. Told after what's in it.
    property bool _shown: false

    visible: false
    readonly property bool _placing: Window.window !== null && Window.window.placing === true

    function glideOf(item) {
        for (const g of _held)
            if (g && g.item === item) return g
        return null
    }
    function leave(item, then) {
        const g = glideOf(item)
        if (g)
            g.leave(then)
        else
            then()
    }
    // What the layout leaves out: a Repeater, and what Qt draws an item's
    // layer with, which stands beside the item. A Glide turns that layer on:
    // taken for a new row, it would get one too, and so on.
    function _unseen(child) {
        return child instanceof Repeater || child instanceof ShaderEffectSource || child instanceof ShaderEffect
            || child.hasProxySource !== undefined
    }
    // `fresh`: what isn't known yet has only just been put in.
    function _sync(fresh) {
        const there = []
        // Off, it has none.
        if (of && moves) {
            for (let i = 0; i < of.children.length; i++) {
                const child = of.children[i]
                if (child !== glides && !_unseen(child))
                    there.push(child)
            }
        }
        // By its item: a long list is filled a row at a time.
        const known = new Map()
        for (const g of _held) {
            if (g && g.item)
                known.set(g.item, g)
            else if (g)
                g.destroy()
        }
        const kept = []
        let news = 0
        for (const child of there) {
            const had = known.get(child)
            if (had) {
                known.delete(child)
                kept.push(had)
                continue
            }
            const g = one.createObject(glides, { item: child })
            kept.push(g)
            if (fresh && ((_filled && !_placing) || opens))
                g.come(0, Theme.rowTravel, Theme.stagger(news++))
        }
        known.forEach(g => g.destroy())
        _held = kept
    }
    Component {
        id: one
        Glide { comes: glides._shown && glides._filled }
    }
    Connections {
        target: glides.of
        function onChildrenChanged() { glides._sync(true) }
        function onVisibleChanged() { glides._shown = glides.of.visible }
    }
    onOfChanged: _sync()
    onMovesChanged: _sync()
    Component.onCompleted: {
        _sync(opens)
        _shown = of !== null && of.visible
        Qt.callLater(() => { glides._filled = true })
    }
}
