// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A modal dialog over the window: a scrim and a card that springs in.
// Escape or a click on the scrim closes it (unless `dismissable` is false).
Item {
    id: sheet
    property bool opened: false
    property bool dismissable: true
    property real cardWidth: 460
    default property alias content: body.data
    signal dismissed

    function open() { opened = true }
    function close() { opened = false }

    Accessible.role: Accessible.Dialog
    Accessible.focusable: topmost
    Accessible.focused: topmost && activeFocus
    property Item previousFocus: null
    property Item previousSheet: null
    property Item childSheet: null
    readonly property bool topmost: opened && visible && !childSheet
    property bool registered: false

    function inside(item) {
        for (let p = item; p; p = p.parent)
            if (p === sheet)
                return true
        return false
    }

    function enter() {
        if (registered || !opened || !visible || !Window.window)
            return
        registered = true
        previousFocus = Window.window.activeFocusItem
        for (let p = previousFocus; p; p = p.parent) {
            if (p !== sheet && p instanceof Sheet && p.opened) {
                previousSheet = p
                p.childSheet = sheet
                break
            }
        }
        sheet.forceActiveFocus(Qt.OtherFocusReason)
    }

    function leave() {
        if (!registered)
            return
        registered = false
        if (previousSheet)
            previousSheet.childSheet = childSheet
        if (childSheet) {
            childSheet.previousSheet = previousSheet
            childSheet.previousFocus = previousFocus
        } else if (previousFocus && previousFocus.visible && previousFocus.enabled) {
            previousFocus.forceActiveFocus(Qt.OtherFocusReason)
        } else if (previousSheet && previousSheet.topmost) {
            previousSheet.forceActiveFocus(Qt.OtherFocusReason)
        }
        previousFocus = null
        previousSheet = null
        childSheet = null
    }

    onOpenedChanged: opened ? enter() : leave()
    onVisibleChanged: visible ? enter() : leave()
    Component.onCompleted: enter()
    Component.onDestruction: leave()

    Connections {
        target: sheet.topmost && sheet.registered ? sheet.Window.window : null
        function onActiveFocusItemChanged() {
            const item = sheet.Window.window.activeFocusItem
            if (item && !sheet.inside(item))
                sheet.forceActiveFocus(Qt.OtherFocusReason)
        }
    }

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
        const index = stops.indexOf(sheet.Window.window.activeFocusItem)
        const next = index < 0 ? (forward ? 0 : stops.length - 1)
                              : (index + (forward ? 1 : -1) + stops.length) % stops.length
        const target = stops[next] || sheet
        target.forceActiveFocus(forward ? Qt.TabFocusReason : Qt.BacktabFocusReason)
    }

    anchors.fill: parent
    visible: opened || fade.running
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
        opacity: sheet.opened ? 1 : 0
        Behavior on opacity { NumberAnimation { id: fade; duration: Theme.fadeNormal } }
        // Only taps outside the card: a tap on the card (or a button in it)
        // reaches this handler too.
        TapHandler {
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
        anchors.centerIn: card
        width: card.width + 2
        height: card.height + 2
        radius: card.radius + 1
        color: "transparent"
        border.width: 1
        border.color: Theme.dark ? Qt.rgba(0, 0, 0, 0.46) : Qt.rgba(0, 0, 0, 0.12)
        opacity: card.opacity
        scale: card.scale
    }

    Rectangle {
        id: card
        objectName: "sheetCard"
        readonly property real pad: 24
        // Keep room inside the Flickable's clip around `body` so a button's
        // Hive halo (4 px), Graphite shadow (3 px) or focus ring (3 px) on
        // the right or bottom edge isn't sliced off.
        readonly property real bleed: 8
        anchors.centerIn: parent
        width: Math.min(sheet.cardWidth, parent.width - 48)
        height: Math.min(body.childrenRect.height + pad * 2, parent.height - 48)
        radius: Theme.radiusXl
        color: Theme.glass
            ? Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, Theme.amoled ? 0.86 : (Theme.dark ? 0.82 : 0.90))
            : Theme.surface
        border.width: Theme.glass ? 0 : 1
        border.color: Theme.outlineVariant
        opacity: sheet.opened ? 1 : 0
        scale: sheet.opened || Theme.reduceMotion ? 1 : 0.95
        Behavior on opacity { NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic } }
        Behavior on scale { enabled: !Theme.reduceMotion; SpringAnimation { spring: Theme.springStandard; damping: Theme.dampingStandard } }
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
            anchors.fill: parent
            anchors.margins: card.pad - card.bleed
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

    // A tall card can reach the top bar: there it's the card, not a drag handle.
    CaptionHole { target: card }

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
    Keys.onTabPressed: traverse(true)
    Keys.onBacktabPressed: traverse(false)
    Keys.onEscapePressed: if (topmost && dismissable) { close(); dismissed() }
}
