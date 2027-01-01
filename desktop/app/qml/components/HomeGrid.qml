// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Places the cards of an arranged Home (#476) on a grid of columns
// (free-form): each card starts at a column and spans any number of them,
// and in the layout's order each one sits right under the lowest card
// already in its columns, one gutter below. So there are no holes, every gap
// is the gutter, and every edge is on a column line. A card is never
// narrower than the catalog's `cardMinWidth` (on a narrow window it takes
// more columns), and under two columns' width Home is one column, in order.
//
// Its children are HomeCardFrames, made once and never rebuilt: a change to
// the layout only gives them a new place, and they glide there. Widths
// change at once (a card's content is laid out again only when its width
// really changes), and nothing runs per frame but the springs and the card
// in your hand. In Customize it also runs the drag and resize gestures the
// cards start: one change, saved as one undo step, when you let go.
Item {
    id: grid
    property HomeLayoutController controller
    // Off while the window is being resized or the page isn't shown, so cards
    // follow at once instead of gliding.
    property bool allowMotion: true
    // The page's scroller: it scrolls while a card is held near its edge.
    property Flickable scroller: null

    readonly property int gutter: Theme.gutter
    readonly property int columns: controller ? controller.gridColumns : 12
    readonly property real cardMinWidth: controller && controller.catalog.cardMinWidth ? controller.catalog.cardMinWidth : 240
    readonly property real laneMinWidth: controller && controller.catalog.laneMinWidth ? controller.catalog.laneMinWidth : 300
    // Under two columns' width, one column (as Home was before it could be arranged).
    readonly property bool stacked: width < laneMinWidth * 2 + gutter
    // One column and the gutter after it.
    readonly property real step: (width + gutter) / columns
    // The fewest columns a card takes to be wide enough.
    readonly property int minSpan: stacked ? columns
        : Math.max(1, Math.min(columns, Math.ceil((cardMinWidth + gutter) / Math.max(1, step) - 0.0001)))
    // Bottom-edge travel for one size step.
    readonly property real resizeStep: 48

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

    Binding { target: grid.controller; when: grid.controller !== null; property: "minSpan"; value: grid.minSpan }
    Binding { target: grid.controller; when: grid.controller !== null; property: "stacked"; value: grid.stacked }
    Binding { target: grid.controller; when: grid.controller !== null; property: "holding"; value: grid.heldId.length > 0 }
    Binding { target: grid.controller; when: grid.controller !== null; property: "order"; value: grid.readingOrder }

    // A column line's x: rounded the same way for every card, so edges line
    // up to the pixel and every gap is one gutter.
    function edge(column, pitch = step) {
        return Math.round(column * pitch)
    }
    function spanPx(x, w, pitch = step) {
        const left = edge(x, pitch)
        return ({ x: left, w: edge(x + w, pitch) - gutter - left })
    }

    // The cards. `children` also changes with each picture of one on its way
    // (its layer stands beside it) and as they're put in order: none of that is
    // another card, and working out every place again for it would never end.
    property var frames: []
    property bool restacking: false
    readonly property var _cards: {
        const out = []
        for (let i = 0; i < children.length; i++) {
            if (children[i].cardId !== undefined)
                out.push(children[i])
        }
        return out
    }
    on_CardsChanged: {
        if (!restacking && (_cards.length !== frames.length || _cards.some(f => frames.indexOf(f) < 0)))
            frames = _cards
    }
    function frameOf(id) {
        for (let i = 0; i < frames.length; i++) {
            if (frames[i].cardId === id)
                return frames[i]
        }
        return null
    }
    function heights() {
        const out = ({})
        for (let i = 0; i < frames.length; i++)
            out[frames[i].cardId] = frames[i].implicitHeight
        return out
    }

    // Where each shown card goes across. No heights here, so a card growing
    // never changes a width.
    readonly property var slots: {
        const out = ({})
        if (!controller)
            return out
        const shown = controller.shownCards()
        // Across the columns that are used (see displayLines).
        const pitch = (width + gutter) / controller.displayColumns
        for (let i = 0; i < shown.length; i++) {
            const s = controller.displaySpanOf(shown[i])
            const px = spanPx(s.x, s.w, pitch)
            out[shown[i].id] = { x: px.x, w: px.w, column: s.x, span: s.w }
        }
        return out
    }

    // Where each shown card goes down: in order, under the lowest card
    // already in its columns. Cards that don't show take no space.
    readonly property var placement: {
        const tops = ({})
        const bottoms = Array(columns).fill(0)
        if (!controller)
            return ({ tops: tops, height: 0, bottoms: bottoms })
        const h = heights()
        const shown = controller.shownCards()
        for (let i = 0; i < shown.length; i++) {
            const s = controller.spanOf(shown[i])
            let top = 0
            for (let k = s.x; k < s.x + s.w; k++)
                top = Math.max(top, bottoms[k])
            tops[shown[i].id] = top
            const bottom = top + (h[shown[i].id] || 0) + gutter
            for (let k = s.x; k < s.x + s.w; k++)
                bottoms[k] = bottom
        }
        const lowest = Math.max.apply(null, bottoms)
        return ({ tops: tops, height: Math.max(0, lowest - gutter), bottoms: bottoms })
    }
    readonly property var tops: placement.tops
    implicitHeight: placement.height

    // The shown cards top to bottom, then left to right: Tab and screen
    // readers go this way.
    readonly property var readingOrder: {
        if (!controller)
            return []
        const t = tops
        const s = slots
        return controller.shownCards().map(c => c.id)
            .filter(id => t[id] !== undefined && s[id] !== undefined)
            .sort((a, b) => (t[a] - t[b]) || (s[a].x - s[b].x))
    }

    // Where Add cards puts a card: the start column where Home is lowest
    // for its width (the leftmost of equals).
    function addSpot(id) {
        if (!controller || stacked)
            return 0
        const c = controller.card(id)
        const w = controller.spanOf(c ? Object.assign({}, c, { x: 0 }) : null).w
        const bottoms = placement.bottoms
        let best = 0
        let bestTop = Infinity
        for (let x = 0; x + w <= columns; x++) {
            let top = 0
            for (let k = x; k < x + w; k++)
                top = Math.max(top, bottoms[k])
            if (top < bestTop) {
                bestTop = top
                best = x
            }
        }
        return best
    }

    // ---- Drag and resize ----

    // The card in your hand, and whether it's being moved or resized.
    property string heldId: ""
    property string heldKind: ""
    // The mouse button is down (the card follows the pointer, no gliding).
    property bool pointerHeld: false
    // Moving: where the held card's top-left corner is, in the grid.
    property point heldPos: Qt.point(0, 0)
    property point grabOffset: Qt.point(0, 0)
    property point pointerScene: Qt.point(0, 0)
    property point pressAt: Qt.point(0, 0)
    // Resizing: which edges are held.
    property var heldEdges: ({ left: false, right: false, bottom: false })
    // Where the card was ({ index, x, w, size, span }) and where it would go.
    property var heldStart: null
    property var heldTarget: null
    // What the resize makes, for its badge.
    readonly property string heldText: heldKind === "resize" && heldTarget && controller
        ? controller.resizeText(controller.spanOf(controller.card(heldId)).w, heldTarget.size) : ""

    function startOf(id) {
        const cards = controller.saved.cards || []
        const index = cards.findIndex(c => c.id === id)
        if (index < 0)
            return null
        const c = cards[index]
        return ({ index: index, x: c.x || 0, w: c.w || columns, size: c.size, span: controller.spanOf(c) })
    }
    function canHold(id) {
        return controller !== null && controller.editing && controller.picked.length === 0
            && heldId.length === 0 && frameOf(id) !== null
    }
    function toGrid(scene) {
        return grid.mapFromItem(null, scene.x, scene.y)
    }

    // A card lifts to move: `scene` is where the press was.
    function beginMove(id, scene) {
        if (!canHold(id))
            return false
        const start = startOf(id)
        if (!start)
            return false
        const frame = frameOf(id)
        const p = toGrid(scene)
        heldStart = start
        heldTarget = start
        grabOffset = Qt.point(p.x - frame.x, p.y - frame.y)
        heldPos = Qt.point(frame.x, frame.y)
        pressAt = p
        pointerHeld = true
        heldKind = "move"
        heldId = id
        controller.preview = controller.saved
        return true
    }
    // A card's edges (`edges`: left, right, bottom) are taken to resize it.
    function beginResize(id, scene, edges) {
        if (!canHold(id))
            return false
        const start = startOf(id)
        if (!start)
            return false
        heldStart = start
        heldTarget = start
        heldEdges = edges
        pressAt = toGrid(scene)
        pointerScene = scene
        pointerHeld = true
        heldKind = "resize"
        heldId = id
        controller.preview = controller.saved
        return true
    }
    // The pointer moved (or the page scrolled under it).
    function moveHeld(scene) {
        if (heldId.length === 0 || !pointerHeld)
            return
        pointerScene = scene
        const p = toGrid(scene)
        let target
        if (heldKind === "move") {
            const frame = frameOf(heldId)
            const w = frame ? frame.width : 0
            heldPos = Qt.point(Math.max(0, Math.min(p.x - grabOffset.x, width - w)), Math.max(0, p.y - grabOffset.y))
            target = moveTarget(heldPos)
        } else {
            target = resizeTarget(p.x - pressAt.x, p.y - pressAt.y)
        }
        if (target && !controller.same(target, heldTarget)) {
            heldTarget = target
            controller.preview = controller.withPlace(controller.saved, heldId, target)
            if (heldKind === "resize")
                controller.announce(heldText)
        }
    }
    // Let go: `keep` saves where it is (one undo step), else it goes back.
    function endHeld(keep) {
        if (heldId.length === 0)
            return
        const id = heldId
        const target = heldTarget
        const moved = keep && target !== null && !controller.same(target, heldStart)
        // Gliding comes back on before the card leaves your hand, so it
        // settles into its place instead of jumping there.
        pointerHeld = false
        if (moved && controller.place(id, target))
            controller.announce(heldKind === "move"
                ? qsTr("%1 moved: %2").arg(controller.title(id)).arg(controller.where(id))
                : qsTr("%1: %2").arg(controller.title(id)).arg(heldText))
        else if (!keep)
            controller.announce(heldKind === "move" ? qsTr("Move cancelled") : qsTr("Resize cancelled"))
        controller.preview = null
        heldKind = ""
        heldId = ""
        heldTarget = null
        heldStart = null
        Qt.callLater(restack)
    }

    // Where a held card lands: the column its left edge is nearest to, and
    // the place in the order where it would sit nearest the height it's held
    // at. The closer to where it was on a tie, so a wobble changes nothing.
    function moveTarget(pos) {
        const cards = controller.saved.cards || []
        const from = heldStart.index
        const me = cards[from]
        const span = heldStart.span
        let x = stacked ? span.x : Math.max(0, Math.min(Math.round(pos.x / step), columns - span.w))
        // Where it already shows: keep what's saved.
        if (x === span.x)
            x = heldStart.x
        const rest = cards.filter(c => c.id !== heldId)
        const shown = rest.filter(c => controller.isShown(c))
        const before = cards.slice(0, from).filter(c => controller.isShown(c)).length
        const h = heights()
        const startColumn = x === heldStart.x ? span.x : x
        const bottoms = Array(columns).fill(0)
        let best = null
        for (let i = 0; i <= shown.length; i++) {
            let top = 0
            for (let k = startColumn; k < startColumn + span.w; k++)
                top = Math.max(top, bottoms[k])
            const distance = Math.abs(top - pos.y)
            const change = Math.abs(i - before)
            if (best === null || distance < best.distance - 0.5
                    || (Math.abs(distance - best.distance) <= 0.5 && change < best.change))
                best = { at: i, distance: distance, change: change }
            if (i < shown.length) {
                const s = controller.spanOf(shown[i])
                let t = 0
                for (let k = s.x; k < s.x + s.w; k++)
                    t = Math.max(t, bottoms[k])
                const b = t + (h[shown[i].id] || 0) + gutter
                for (let k = s.x; k < s.x + s.w; k++)
                    bottoms[k] = b
            }
        }
        // Back in the list: before the shown card it goes before (or last).
        const index = best.at === before ? from
            : best.at < shown.length ? rest.indexOf(shown[best.at]) : rest.length
        return ({ index: index, x: x, w: heldStart.w, size: me.size })
    }
    // What a resize makes from how far the edges moved: columns from the
    // sides (never below `minSpan`, never past the grid), sizes from the bottom.
    function resizeTarget(dx, dy) {
        const s = heldStart.span
        let x = s.x
        let w = s.w
        if (!stacked) {
            const by = Math.round(dx / step)
            if (heldEdges.right)
                w = Math.max(minSpan, Math.min(s.w + by, columns - s.x))
            else if (heldEdges.left) {
                x = Math.max(0, Math.min(s.x + by, s.x + s.w - minSpan))
                w = s.w + (s.x - x)
            }
        }
        let size = heldStart.size
        if (heldEdges.bottom) {
            const sizes = controller.spec(heldId).sizes || []
            const at = sizes.indexOf(heldStart.size)
            if (at >= 0)
                size = sizes[Math.max(0, Math.min(sizes.length - 1, at + Math.round(dy / resizeStep)))]
        }
        // Columns it already shows at: keep what's saved.
        const same = x === s.x && w === s.w
        return ({ index: heldStart.index, x: same ? heldStart.x : x, w: same ? heldStart.w : w, size: size })
    }

    // Near the page's top or bottom edge, the page scrolls under the card.
    Timer {
        interval: 16
        repeat: true
        running: grid.pointerHeld && grid.heldKind === "move" && grid.scroller !== null
        onTriggered: {
            const f = grid.scroller
            const p = f.mapFromItem(null, grid.pointerScene.x, grid.pointerScene.y)
            const zone = 48
            let by = 0
            if (p.y < zone)
                by = -Math.ceil(14 * (zone - Math.max(0, p.y)) / zone)
            else if (p.y > f.height - zone)
                by = Math.ceil(14 * (Math.min(f.height, p.y) - (f.height - zone)) / zone)
            if (by === 0)
                return
            const top = f.originY
            const bottom = f.originY + Math.max(0, f.contentHeight - f.height)
            const next = Math.max(top, Math.min(bottom, f.contentY + by))
            if (next !== f.contentY) {
                f.contentY = next
                grid.moveHeld(grid.pointerScene)
            }
        }
    }

    // ---- Keyboard focus and reading order ----

    // Edit mode: Tab goes card to card in reading order; past the last (or
    // before the first) it leaves the grid.
    function focusNext(fromId, step) {
        const order = readingOrder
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

    // Tab and screen readers follow the children's order, so after a change
    // the cards are put back in reading order (then the ones not shown, in
    // the layout's order). Nothing is rebuilt: each card steps out to the
    // shelf and back in, at the end. Never while a card is in your hand.
    property string order: ""
    function restack() {
        if (!controller || heldId.length > 0)
            return
        const shown = readingOrder
        const rest = (controller.layout.cards || []).map(c => c.id).filter(id => shown.indexOf(id) < 0)
        const ids = shown.concat(rest)
        const key = ids.join(",")
        if (key === order)
            return
        order = key
        const byId = ({})
        for (let i = 0; i < frames.length; i++)
            byId[frames[i].cardId] = frames[i]
        const focused = grid.Window.activeFocusItem
        const reason = focused && focused.focusReason !== undefined ? focused.focusReason : Qt.OtherFocusReason
        restacking = true
        for (let i = 0; i < ids.length; i++) {
            const f = byId[ids[i]]
            if (f) {
                f.parent = shelf
                f.parent = grid
            }
        }
        restacking = false
        frames = _cards
        if (focused && !focused.activeFocus && inside(focused))
            focused.forceActiveFocus(reason)
    }
    Component.onCompleted: {
        frames = _cards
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
            else
                grid.endHeld(false)
            Qt.callLater(grid.restack)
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
    onStackedChanged: Qt.callLater(restack)
    // While arranging, a size step can change which card comes first: Tab
    // keeps to what's on screen.
    onReadingOrderChanged: if (controller && controller.editing) Qt.callLater(restack)

    // Holds a card for a moment while it's put back in order; it reads the
    // same places, so nothing moves.
    Item {
        id: shelf
        readonly property var slots: grid.slots
        readonly property var tops: grid.tops
        readonly property bool animating: false
    }

    // While a card is held: the columns, faintly, to snap to.
    Repeater {
        model: grid.controller && grid.controller.editing && !grid.stacked ? grid.columns : 0
        delegate: Rectangle {
            required property int index
            readonly property var px: grid.spanPx(index, 1)
            x: px.x
            width: px.w
            height: Math.max(grid.height, 160)
            z: -1
            radius: Theme.radiusSm
            color: Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.06 : 0.045)
            opacity: grid.heldId.length > 0 ? 1 : 0
            visible: opacity > 0
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        }
    }

    // Where the held card will land.
    Rectangle {
        id: slotMark
        objectName: "homeDropSlot"
        readonly property var where: grid.heldKind === "move" ? grid.slots[grid.heldId] : undefined
        readonly property var frame: grid.heldKind === "move" ? grid.frameOf(grid.heldId) : null
        visible: where !== undefined && frame !== null
        // It starts where the card is, then glides from place to place.
        property bool placed: false
        function settle() { placed = visible }
        onVisibleChanged: Qt.callLater(slotMark.settle)
        MotionSpring {
            id: markX
            target: slotMark.where !== undefined ? slotMark.where.x : 0
            feel: Theme.springMove
            restDistance: 0.25
            restSpeed: 5
            enabled: grid.animating && slotMark.placed
        }
        MotionSpring {
            id: markY
            target: slotMark.where !== undefined && grid.tops[grid.heldId] !== undefined ? grid.tops[grid.heldId] : 0
            feel: Theme.springMove
            restDistance: 0.25
            restSpeed: 5
            enabled: grid.animating && slotMark.placed
        }
        x: markX.value
        y: markY.value
        width: where !== undefined ? where.w : 0
        height: frame ? frame.height : 0
        z: 0
        radius: Theme.radiusLg
        color: Theme.graphite ? "transparent" : Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.08)
        border.width: 1.5
        border.color: Theme.primary
    }

    // What a resize makes, at the card's bottom corner.
    Rectangle {
        id: badge
        objectName: "homeResizeBadge"
        readonly property var where: grid.heldKind === "resize" ? grid.slots[grid.heldId] : undefined
        readonly property var frame: grid.heldKind === "resize" ? grid.frameOf(grid.heldId) : null
        visible: where !== undefined && frame !== null && grid.heldText.length > 0
        z: 10
        width: badgeText.implicitWidth + 20
        height: badgeText.implicitHeight + 10
        x: where !== undefined ? Math.max(where.x + 8, where.x + where.w - width - 28) : 0
        y: frame ? frame.y + frame.height - height - 8 : 0
        radius: height / 2
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.outlineVariant
        Txt {
            id: badgeText
            anchors.centerIn: parent
            role: "caption"
            weight: 600
            text: grid.heldText
        }
    }
}
