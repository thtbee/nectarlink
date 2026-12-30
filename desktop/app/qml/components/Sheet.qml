// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A modal dialog over the window: a scrim and a card that comes up from below,
// as one picture, and goes back down quicker than it came. Escape or a click on the scrim closes it
// (unless `dismissable` is false). A page's own sheet also dims the whole
// window, the rail and the title bar too, and sits in the window's middle.
// When what's in it gets taller or shorter, both its edges move there, and
// what's in it with the upper one: `Glides` in its column moves the rows.
ModalLayer {
    id: sheet
    property bool opened: false
    property bool dismissable: true
    property real cardWidth: 460
    // Off: as tall as what's in it at once (a code that has to be read).
    property alias grows: edge.moves
    default property alias content: body.data
    // Buttons that stay in sight under a long, scrolling content.
    property alias footer: footerBar.data
    readonly property bool hasFooter: footerBar.children.length > 0
    signal dismissed

    // How much of it is there, 0 to 1.
    property real entrance: 0
    readonly property bool moving: move.running || lift.running || edge.running
    // Whether it's seen, also on its way out: for rows that are only there
    // while it's open. Without them it would be empty as it goes.
    readonly property bool seen: opened || move.running
    NumberAnimation {
        id: move
        target: sheet
        property: "entrance"
    }
    // How far below its place the card is.
    MotionSpring {
        id: lift
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
        enabled: !Theme.reduceMotion
    }
    function follow() {
        // Closed on its way in, or opened on its way out, it turns round.
        if (opened && !visible)
            lift.jump(Theme.reduceMotion ? 0 : Theme.pageTravel)
        lift.target = opened ? 0 : Theme.leaveTravel
        lift.kick()
        move.stop()
        move.to = opened ? 1 : 0
        move.duration = opened && !Theme.reduceMotion ? Theme.fadeNormal : (opened ? Theme.fadeFast : Theme.leaveTime)
        move.easing.type = opened ? Easing.OutCubic : Easing.InQuad
        move.start()
    }
    onOpenedChanged: {
        follow()
        if (opened)
            rise()
    }

    // The page (or loader) a sheet was declared in, once it has moved up to
    // the window's own layer: it still shows only while that does.
    property Item home: null
    function rise() {
        const win = sheet.Window.window
        const host = win && win.sheetHost ? win.sheetHost : null
        if (!host || sheet.parent === host)
            return
        sheet.home = sheet.parent
        sheet.parent = host
    }

    // What it's called, for screen readers: its first headline.
    readonly property string heading: opened ? headingIn(body) : ""
    function headingIn(item) {
        for (const child of item.children) {
            if (!child.visible)
                continue
            if (child.role === "headline" && child.text)
                return child.text
            const found = headingIn(child)
            if (found.length > 0)
                return found
        }
        return ""
    }

    function open() { opened = true }
    function close() { opened = false }
    // Closes without the fade, where its window goes at the same time.
    function closeNow() {
        opened = false
        move.stop()
        lift.jump(lift.target)
        entrance = 0
    }

    Accessible.role: Accessible.Dialog
    Accessible.name: heading
    Accessible.focusable: topmost
    Accessible.focused: topmost && activeFocus
    modalActive: opened && visible

    function collectStops(parentItem, stops) {
        for (const child of parentItem.children) {
            if (!child.visible || !child.enabled)
                continue
            if (child.activeFocusOnTab)
                stops.push(child)
            collectStops(child, stops)
        }
    }

    function traverse(forward) {
        const stops = []
        collectStops(body, stops)
        collectStops(footerBar, stops)
        const index = stops.indexOf(sheet.Window.window.activeFocusItem)
        const next = index < 0 ? (forward ? 0 : stops.length - 1)
                              : (index + (forward ? 1 : -1) + stops.length) % stops.length
        const target = stops[next] || sheet
        target.forceActiveFocus(forward ? Qt.TabFocusReason : Qt.BacktabFocusReason)
        reveal(target)
    }

    // Scrolls `item` into view, in the sheet and in any list of its own it's in.
    function reveal(item) {
        for (let p = item.parent; p && p !== sheet; p = p.parent) {
            if (p.contentY === undefined || p.contentItem === undefined || p.contentHeight <= p.height)
                continue
            const top = item.mapToItem(p.contentItem, 0, 0).y - 12
            const bottom = top + item.height + 24
            if (top < p.contentY || item.height + 24 > p.height)
                p.contentY = Math.max(p.originY, Math.min(top, p.originY + p.contentHeight - p.height))
            else if (bottom > p.contentY + p.height)
                p.contentY = Math.min(p.originY + p.contentHeight, bottom) - p.height
        }
    }

    anchors.fill: parent
    visible: seen && (home === null || home.visible)
    z: 100

    // Not while its page is hidden (pages are kept alive): Esc belongs to
    // the page on screen.
    Shortcut {
        sequence: "Esc"
        enabled: sheet.topmost && sheet.dismissable
        onActivated: {
            sheet.close()
            sheet.dismissed()
        }
    }

    MouseArea {
        anchors.fill: parent
        enabled: sheet.opened
        acceptedButtons: Qt.NoButton
        hoverEnabled: true
        onWheel: (wheel) => wheel.accepted = true
    }
    // A press goes past that MouseArea to the pointer handlers of the page under the sheet, so a
    // click on a row, the card or the scrim was also a click on the Home card under it (#1309).
    // Taking the press for the sheet cancels theirs; the sheet's own handlers and buttons, above
    // this one, still get it first.
    TapHandler {
        enabled: sheet.opened
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }

    Rectangle {
        id: scrim
        anchors.fill: parent
        color: Theme.scrim
        opacity: sheet.entrance
        // Only taps outside the card: a tap on the card (or a button in it)
        // reaches this handler too.
        TapHandler {
            enabled: sheet.opened
            onTapped: (eventPoint) => {
                const p = card.mapFromItem(scrim, eventPoint.position)
                const inside = p.x >= 0 && p.y >= 0 && p.x <= card.width && p.y <= card.height
                if (!inside && sheet.dismissable) { sheet.close(); sheet.dismissed() }
            }
        }
    }

    // Glass: outer 1 px dark contact keyline around the floating modal sheet.
    Rectangle {
        visible: Theme.glass
        anchors.centerIn: spot
        width: card.width + 2
        height: card.height + 2
        radius: card.radius + 1
        color: "transparent"
        border.width: 1
        border.color: Theme.dark ? Qt.rgba(0, 0, 0, 0.46) : Qt.rgba(0, 0, 0, 0.12)
        opacity: sheet.entrance
        transform: Translate { y: lift.value }
    }

    // Where the card is once it's still, as tall as what's in it.
    Item {
        id: spot
        // The taller of what it was and what it gets, for as long as it moves.
        property real room: 0
        anchors.centerIn: parent
        width: card.width
        height: Math.min(body.childrenRect.height + card.pad * 2 + footerBar.height, sheet.height - 48)
        onHeightChanged: {
            room = Math.max(edge.value, height)
            edge.follow()
        }
        onVisibleChanged: edge.shown()
    }
    HeightEdge {
        id: edge
        item: spot
    }
    Picture {
        id: cardPicture
        x: spot.x
        y: spot.y
        width: spot.width
        height: edge.running ? spot.room : spot.height
        on: sheet.moving && !Theme.reduceMotion
        opacity: sheet.entrance
        transform: Translate { y: lift.value + (spot.height - card.height) / 2 }
    }
    Rectangle {
        id: card
        objectName: "sheetCard"
        parent: cardPicture.place
        readonly property real pad: 24
        // Keep room inside the Flickable's clip around `body` so a button's
        // Hive halo (4 px), Graphite shadow (3 px) or focus ring (3 px) on
        // the right or bottom edge isn't sliced off.
        readonly property real bleed: 8
        width: Math.min(sheet.cardWidth, sheet.width - 48)
        height: edge.value
        radius: Theme.radiusXl
        color: Theme.glass
            ? Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, Theme.amoled ? 0.86 : (Theme.dark ? 0.82 : 0.90))
            : Theme.surface
        border.width: Theme.glass ? 0 : 1
        border.color: Theme.outlineVariant
        clip: true

        GlassRim {
            radius: card.radius
            strength: 1.15
            sheen: 0.9
            elevated: false
        }

        ScrollRail { flick: sheetFlick }
        Flickable {
            id: sheetFlick
            objectName: "sheetFlick"
            // At its size at once: nothing in it is laid out on the way.
            x: card.pad - card.bleed
            y: x
            width: card.width - x * 2
            height: Math.max(0, spot.height - y - (sheet.hasFooter ? footerBar.height : y))
            contentWidth: width
            contentHeight: body.childrenRect.height + card.bleed * 2
            interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            Item {
                id: body
                objectName: "sheetBody"
                x: card.bleed
                y: card.bleed
                width: Math.max(0, sheetFlick.width - card.bleed * 2)
                height: childrenRect.height
            }
        }
    }

    // Nor does a click, or the second half of a double click.
    Shield {
        parent: cardPicture.place
        anchors.fill: parent
        z: 1
        visible: !sheet.opened
    }

    Item {
        id: footerBar
        objectName: "sheetFooter"
        parent: card
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: card.pad
        anchors.rightMargin: card.pad
        height: sheet.hasFooter ? 72 : 0
        visible: sheet.hasFooter
    }
    // More of the content goes on under the footer.
    Rectangle {
        parent: card
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.bottomMargin: footerBar.height
        height: 1
        color: Theme.outlineVariant
        visible: sheet.hasFooter && !sheetFlick.atYEnd
    }

    // A tall card can reach the top bar: there it's the card, not a drag handle.
    CaptionHole { target: card }

    // Qt can move focus out of the card before Tab bubbles up to its parent.
    Shortcut {
        sequence: "Tab"
        enabled: sheet.topmost
        onActivated: sheet.traverse(true)
    }
    Shortcut {
        sequences: ["Shift+Tab", "Backtab"]
        enabled: sheet.topmost
        onActivated: sheet.traverse(false)
    }
    Keys.onTabPressed: if (topmost) traverse(true)
    Keys.onBacktabPressed: if (topmost) traverse(false)
    Keys.onEscapePressed: if (topmost && dismissable) { close(); dismissed() }
}
