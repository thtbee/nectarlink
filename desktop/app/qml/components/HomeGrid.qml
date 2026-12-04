// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// Places the cards of an arranged Home (#476): wide cards in a band above
// the columns, the columns, then a band below. Its children are
// HomeCardFrames, made once and never rebuilt: a change to the layout only
// gives them a new x and y, and they glide there. Widths change at once (a
// card's content is laid out again only when its width really changes), and
// nothing runs per frame but the springs. The placement is the same as
// `HomeLayout::place` in home_layout.rs; docs/design/home-layout-cases.json
// pins both down.
Item {
    id: grid
    property HomeLayoutController controller
    // Off while the window is being resized or the page isn't shown, so cards
    // follow at once instead of gliding.
    property bool allowMotion: true

    readonly property int gutter: Theme.gutter
    readonly property real laneMinWidth: controller && controller.catalog.laneMinWidth ? controller.catalog.laneMinWidth : 300
    readonly property int maxLanes: controller && controller.catalog.maxLanes ? controller.catalog.maxLanes : 3
    readonly property int columns: controller && controller.layout.columns ? controller.layout.columns : 2
    // How many columns show: what the layout asks for, or fewer when they don't fit.
    readonly property int lanes: Math.max(1, Math.min(columns, maxLanes, Math.floor((width + gutter) / (laneMinWidth + gutter))))

    // Glide only once the page has settled, so cards don't fly in when it
    // opens or when a device's page is first shown.
    property bool armed: false
    readonly property bool animating: allowMotion && armed && !Theme.reduceMotion
    onAllowMotionChanged: {
        armed = false
        if (allowMotion)
            arm.restart()
    }
    Timer { id: arm; interval: 350; onTriggered: grid.armed = true }

    Binding {
        target: grid.controller
        when: grid.controller !== null
        property: "lanes"
        value: grid.lanes
    }

    // Each column's left edge and width, from the layout's weights.
    readonly property var geometry: {
        const n = lanes
        if (n === 1)
            return [{ x: 0, w: width }]
        const saved = controller && controller.layout.weights ? controller.layout.weights[String(n)] : undefined
        let weights = saved && saved.length === n && saved.every(v => v > 0) ? saved : null
        if (weights === null)
            weights = Array(n).fill(1)
        const sum = weights.reduce((a, b) => a + b, 0)
        const usable = width - gutter * (n - 1)
        let x = 0
        return weights.map(v => {
            const w = Math.round(usable * v / sum)
            const lane = { x: x, w: w }
            x += w + gutter
            return lane
        })
    }

    readonly property var frames: {
        const out = []
        for (let i = 0; i < children.length; i++) {
            if (children[i].cardId !== undefined)
                out.push(children[i])
        }
        return out
    }
    function frameOf(id) {
        for (let i = 0; i < frames.length; i++) {
            if (frames[i].cardId === id)
                return frames[i]
        }
        return null
    }

    // Where each shown card goes across: its column, or the full width in a
    // band. No heights here, so a card growing never changes a width.
    readonly property var slots: {
        const out = ({})
        if (!controller)
            return out
        const shown = controller.shownCards()
        const firstLane = shown.findIndex(c => !c.wide)
        for (let i = 0; i < shown.length; i++) {
            const c = shown[i]
            if (c.wide) {
                out[c.id] = { x: 0, w: width, band: firstLane < 0 || i < firstLane ? "top" : "bottom", lane: 0 }
            } else {
                const lane = Math.min(c.lane || 0, lanes - 1)
                out[c.id] = { x: geometry[lane].x, w: geometry[lane].w, band: "lanes", lane: lane }
            }
        }
        return out
    }

    // Where each shown card goes down: the top band stacked, each column card
    // under the one before it in its column, the bottom band under the
    // tallest column. Cards that don't show take no space.
    readonly property var placement: {
        const tops = ({})
        if (!controller)
            return ({ tops: tops, height: 0, bottoms: [0] })
        const shown = controller.shownCards()
        const heightOf = id => {
            const f = frameOf(id)
            return f ? f.implicitHeight : 0
        }
        let y = 0
        let i = 0
        for (; i < shown.length && shown[i].wide; i++) {
            tops[shown[i].id] = y
            y += heightOf(shown[i].id) + gutter
        }
        const bottoms = geometry.map(() => y)
        let anyLaneCard = false
        for (let j = i; j < shown.length; j++) {
            const c = shown[j]
            if (c.wide)
                continue
            anyLaneCard = true
            const lane = Math.min(c.lane || 0, lanes - 1)
            tops[c.id] = bottoms[lane]
            bottoms[lane] += heightOf(c.id) + gutter
        }
        if (anyLaneCard)
            y = Math.max(y, Math.max.apply(null, bottoms))
        for (let j = i; j < shown.length; j++) {
            const c = shown[j]
            if (!c.wide)
                continue
            tops[c.id] = y
            y += heightOf(c.id) + gutter
        }
        return ({ tops: tops, height: Math.max(0, y - gutter), bottoms: bottoms })
    }
    readonly property var tops: placement.tops
    implicitHeight: placement.height

    // The shortest column, where an added card goes.
    function shortestLane() {
        const bottoms = placement.bottoms
        let best = 0
        for (let i = 1; i < bottoms.length; i++) {
            if (bottoms[i] < bottoms[best])
                best = i
        }
        return best
    }

    // Edit mode: Tab goes card to card in reading order; past the last (or
    // before the first) it leaves the grid.
    function focusNext(fromId, step) {
        const order = controller.shownCards().map(c => c.id)
        const reason = step > 0 ? Qt.TabFocusReason : Qt.BacktabFocusReason
        const at = order.indexOf(fromId) + step
        if (at >= 0 && at < order.length) {
            const next = frameOf(order[at])
            if (next) {
                next.forceActiveFocus(reason)
                return
            }
        }
        const from = frameOf(fromId)
        let item = from ? from.nextItemInFocusChain(step > 0) : null
        for (let guard = 0; item && inside(item) && guard < 1000; guard++)
            item = item.nextItemInFocusChain(step > 0)
        if (item)
            item.forceActiveFocus(reason)
    }
    // Edit mode took over: focus in a card's content (the Type on phone box,
    // say) goes to the card, so keys arrange it instead of reaching the content.
    function takeFocusFromContent() {
        const now = grid.Window.activeFocusItem
        if (!now || !inside(now))
            return
        for (let p = now; p && p !== grid; p = p.parent) {
            if (p.cardId !== undefined && p.parent === grid) {
                if (p !== now)
                    p.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }
    }
    function inside(item) {
        for (let p = item; p; p = p.parent) {
            if (p === grid)
                return true
        }
        return false
    }

    // Tab and screen readers follow the children's order, so after a move
    // the cards are put back in reading order. Nothing is rebuilt: each card
    // steps out to the shelf and back in, at the end.
    property string order: ""
    function restack() {
        if (!controller)
            return
        const ids = (controller.layout.cards || []).map(c => c.id)
        const key = ids.join(",")
        if (key === order)
            return
        order = key
        const byId = ({})
        for (let i = 0; i < frames.length; i++)
            byId[frames[i].cardId] = frames[i]
        const focused = grid.Window.activeFocusItem
        const reason = focused && focused.focusReason !== undefined ? focused.focusReason : Qt.OtherFocusReason
        for (let i = 0; i < ids.length; i++) {
            const f = byId[ids[i]]
            if (f) {
                f.parent = shelf
                f.parent = grid
            }
        }
        if (focused && !focused.activeFocus && inside(focused))
            focused.forceActiveFocus(reason)
    }
    Component.onCompleted: {
        Qt.callLater(restack)
        if (allowMotion)
            arm.restart()
    }

    Connections {
        target: grid.controller
        function onLayoutChanged() { Qt.callLater(grid.restack) }
        function onEditingChanged() {
            if (grid.controller.editing)
                grid.takeFocusFromContent()
        }
        function onAnnounce(message) {
            if (typeof grid.Accessible.announce === "function")
                grid.Accessible.announce(message)
        }
        function onFocusRequested(cardId) {
            Qt.callLater(() => {
                const f = grid.frameOf(cardId)
                if (f && f.visible)
                    f.forceActiveFocus(Qt.TabFocusReason)
            })
        }
    }

    // Holds a card for a moment while it's put back in order; it reads the
    // same places, so nothing moves.
    Item {
        id: shelf
        readonly property var slots: grid.slots
        readonly property var tops: grid.tops
        readonly property bool animating: false
    }

    // Edit mode: the columns, faintly.
    Repeater {
        model: grid.controller && grid.controller.editing ? grid.geometry : []
        delegate: Shape {
            id: laneShape
            required property var modelData
            x: modelData.x - 6
            y: -6
            width: modelData.w + 12
            height: Math.max(grid.height, 160) + 12
            z: -1
            ShapePath {
                strokeColor: Theme.outlineVariant
                strokeWidth: 1
                strokeStyle: ShapePath.DashLine
                dashPattern: [4, 4]
                fillColor: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.02 : 0.015)
                PathRectangle {
                    x: 0.5
                    y: 0.5
                    width: laneShape.width - 1
                    height: laneShape.height - 1
                    radius: Theme.radiusLg + 6
                }
            }
        }
    }
}
