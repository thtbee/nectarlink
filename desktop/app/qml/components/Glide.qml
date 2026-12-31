// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Moves one item, whatever puts it in its place: a row in a list, a card in a
// column. The layout stays as it is and is done at once; this draws the item
// where it was and lets it go to where it is, so nothing is laid out for a
// frame of it. For a whole Column, Row or Flow, `Glides` gives one to each.
//
// - When the layout moves the item, it glides there. Not while the window
//   changes size, a page comes in, or it has only just been made or shown.
// - `come(x, y, wait)`: it's new here, and comes from that far away.
// - `leave(then)`: it goes, the others close the gap at once, and `then` is
//   called: what takes the row out of the model. Not taken out after all
//   (the phone said no), it's back a moment later.
// - `shift(x, y)`: what it stands in was moved by that much the other way, a
//   list by a bar above it, or a view that went back because its content got
//   shorter at the end. It's drawn from where it was, and one that's leaving
//   goes on where it was seen (ListGlides, the Shelf).
//
// In a ListView's delegate, with RowLeaves as the view's `remove`:
//     Glide { id: glide }
//     ListView.onAdd: glide.come(0, Theme.rowTravel)
//     ListView.onPooled: glide.aside(index < 0)     (these two with reuseItems)
//     ListView.onReused: glide.anew()
//
// Text only sits on whole pixels and would tick on its way: while it moves,
// the item is one picture. Not with the focus in it, whose ring is around it.
// What it moves with (GlideRun) is made for each movement and gone after it.
Item {
    id: glide
    property Item item: parent
    // Off: it's always where it is.
    property bool moves: true
    // What's hidden and then shown again comes in too.
    property bool comes: false
    // Glides made it for one movement, and tells it what moves.
    property bool told: false
    readonly property bool moving: _run !== null
    property bool leaving: false
    // Its row is on its way out of a view, which moves it (RowLeaves).
    property bool goes: false
    onGoesChanged: {
        if (!goes) {
            if (_shield)
                _shield.destroy()
            return
        }
        _from = item.x
        // Gone from the list: a click or a key in its place isn't for it.
        _shield = shields.createObject(item.parent, { of: item })
        const win = item.Window.window
        const focused = win ? win.activeFocusItem : null
        for (let p = focused; p; p = p.parent) {
            if (p === item) {
                focused.focus = false
                break
            }
        }
    }

    property Item _shield: null
    property real _from: 0
    property real _x: 0
    property real _y: 0
    property double _since: 0
    property GlideRun _run: null
    property var _then: null
    property Item _ghost: null

    visible: false

    // A page or the window is moving everything: what changes now isn't news.
    function _held() {
        const win = item ? item.Window.window : null
        return !win || !item.visible || win.placing === true
    }
    function _reset() {
        _x = item ? item.x : 0
        _y = item ? item.y : 0
        _since = Date.now()
        if (item && !item.visible)
            _end()
    }
    function _end() {
        if (_run) {
            const run = _run
            _run = null
            run.end()
        }
    }
    function _moved() {
        const dx = _x - item.x, dy = _y - item.y
        _x = item.x
        _y = item.y
        if ((dx === 0 && dy === 0) || !moves || goes || Theme.reduceMotion)
            return
        if (_held()) {
            _end()
            return
        }
        // Placed for the first time, or on a page that has just come back. If
        // it's coming in, it goes on doing that, in its place.
        if (Date.now() - _since >= 100)
            _push(dx, dy)
    }
    function _push(dx, dy) {
        // From one end of a long list to the other, nobody could follow it;
        // nor is it worth it where none of the way is in the window.
        const win = item.Window.window
        const top = item.mapToItem(null, 0, 0).y
        if (Math.abs(dx) > win.width || Math.abs(dy) > win.height
                || Math.max(top, top + dy) + item.height < 0 || Math.min(top, top + dy) > win.height)
            return
        _begin().push(dx, dy)
    }
    function _begin() {
        if (!_run)
            _run = runs.createObject(glide, { item: item })
        return _run
    }

    // A view puts the row aside, `gone` when it was taken out of the model,
    // to use it again (reuseItems). It stops; one that's gone is hidden too,
    // which Qt forgets when its leaving was broken off (RowLeaves).
    function aside(gone) {
        _end()
        if (goes) {
            item.layer.enabled = false
            if (_shield)
                _shield.destroy()
        }
        if (gone)
            item.visible = false
    }
    // Used again for another one, that's just there: also after one that left,
    // to the side and out of sight.
    function anew() {
        _end()
        if (!item.visible)
            item.visible = true
        if (goes) {
            goes = false
            item.opacity = 1
            item.x = _from
        }
        _reset()
    }

    function come(x, y, waitFor) {
        const win = item ? item.Window.window : null
        // One that's being made isn't known to be in a window yet.
        if (!item || (win && win.placing === true))
            return
        const still = !moves || Theme.reduceMotion
        _begin().come(still ? 0 : x, still ? 0 : y, waitFor || 0)
    }

    function shift(x, y) {
        // What's going stays where it was seen.
        if (_ghost) {
            _ghost.x += x
            _ghost.y += y
        }
        if (moves && !goes && !Theme.reduceMotion && !_held() && (told || Date.now() - _since >= 100))
            _push(x, y)
    }

    function leave(then) {
        if (leaving)
            return
        // What's seen going is a picture of it.
        if (!moves || !Theme.pictures || _held()) {
            then()
            return
        }
        // Where layouts leave it alone, over the others.
        let over = item.parent
        while (over.parent && over.spacing !== undefined)
            over = over.parent
        _then = then
        const at = item.mapToItem(over, 0, 0)
        _ghost = ghosts.createObject(over, { x: at.x, y: at.y, width: item.width, height: item.height })
        leaving = true
    }
    function _gone() {
        const then = _then
        _then = null
        if (then)
            then()
    }

    Component {
        id: runs
        GlideRun {
            onEnded: {
                if (glide._run === this)
                    glide._run = null
                destroy()
            }
        }
    }
    Component {
        id: shields
        // Beside the row: in one that's a Column it would be laid out.
        Shield {
            required property Item of
            x: of.x
            y: of.y
            z: of.z + 0.5
            width: of.width
            height: of.height
            takesWheel: false
        }
    }
    Component {
        id: ghosts
        ShaderEffectSource {
            id: picture
            property real part: 0
            // Off just before it goes: a Binding that's destroyed doesn't give
            // back what it found.
            property bool hides: true
            readonly property real way: Qt.application.layoutDirection === Qt.RightToLeft ? -1 : 1
            z: 5
            sourceItem: glide.item
            live: false
            opacity: 1 - part
            transform: Translate { x: Theme.reduceMotion ? 0 : picture.way * picture.part * Theme.pageTravel }
            NumberAnimation on part {
                from: 0
                to: 1
                duration: Theme.leaveTime
                easing.type: Easing.InQuad
                onFinished: glide._gone()
            }
            // Hidden, a layout has no room for it.
            Binding {
                target: glide.item
                property: "visible"
                value: false
                when: picture.hides
                restoreMode: Binding.RestoreBindingOrValue
            }
            // Still in the model: it wasn't taken out after all.
            Timer {
                interval: 2000
                running: picture.part === 1
                onTriggered: {
                    glide.leaving = false
                    picture.hides = false
                    picture.destroy()
                }
            }
        }
    }

    Connections {
        target: glide.item
        enabled: !glide.told
        function onXChanged() { glide._moved() }
        function onYChanged() { glide._moved() }
        function onVisibleChanged() {
            if (glide.leaving)
                return
            glide._reset()
            if (glide.item.visible && glide.comes && !glide._held())
                glide.come(0, Theme.rowTravel)
        }
    }
    onItemChanged: _reset()
    Component.onCompleted: _reset()
    Component.onDestruction: {
        // The list went away in the middle: what was asked for still happens.
        _gone()
        if (_ghost)
            _ghost.destroy()
        if (_shield)
            _shield.destroy()
        _end()
    }
}
