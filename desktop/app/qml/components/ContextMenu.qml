// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A small menu over its parent (declare it last, filling the page), opened at
// a point with `openAt(source, x, y, entries)`. Entries are
// `{ key, label, icon, danger }`, and optionally `checked` (a check mark),
// `enabled: false` (shown, not picked), `hint` (a shortcut on the right), or
// `{ separator: true }` for a line between groups. Picking one closes the
// menu and sends `chosen(key)`. Escape, a click outside or picking one
// closes it. Opened from the keyboard (`fromKeyboard`), the first entry has
// focus; Up and Down move between entries.
//
// It grows out of the point it was opened at, and takes keys and clicks from
// the start. Closed, `opened` is false at once and clicks go to what's under
// it; `shown` stays true until it has faded. A layer around it follows `shown`.
Item {
    id: menu
    property var entries: []
    property bool opened: false
    readonly property bool shown: opened || fade.running
    // Where it was opened, in this item's own coordinates.
    property point origin: Qt.point(0, 0)
    // Where focus goes back to when it closes without a pick.
    property Item returnFocus: null
    property int edgeMargin: 8
    readonly property real cardWidth: card.width
    readonly property real cardHeight: card.height
    readonly property Item cardItem: picture
    signal chosen(string key)

    function focusCard(fromKeyboard) {
        card.forceActiveFocus(Qt.PopupFocusReason)
        if (fromKeyboard)
            Qt.callLater(() => menu.focusEntry(0, 1))
    }

    function openAt(source, x, y, list, fromKeyboard) {
        entries = list
        origin = source.mapToItem(menu, x, y)
        returnFocus = fromKeyboard ? source : null
        opened = true
        focusCard(fromKeyboard)
    }
    function close() {
        opened = false
    }
    // Focus the first pickable entry from `from`, going `step` (1 or -1).
    function focusEntry(from, step) {
        for (let i = from; i >= 0 && i < entryRepeater.count; i += step) {
            const item = entryRepeater.itemAt(i)
            if (item && item.pickable) {
                item.forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }
    }

    // How far it's open, 0 to 1, and how much of it is there.
    property real _seen: 0
    MotionSpring {
        id: grown
        feel: Theme.springMove
        prompt: true
        enabled: !Theme.reduceMotion
        restDistance: 0.002
        restSpeed: 0.05
    }
    NumberAnimation {
        id: fade
        target: menu
        property: "_seen"
    }
    onOpenedChanged: {
        if (opened && _seen === 0)
            grown.jump(0)
        // It fades where it is.
        if (opened)
            grown.target = 1
        grown.kick()
        fade.stop()
        fade.to = opened ? 1 : 0
        fade.duration = Theme.fadeFast
        fade.easing.type = opened ? Easing.OutCubic : Easing.InQuad
        fade.start()
    }

    anchors.fill: parent
    z: 70
    visible: shown
    enabled: opened

    readonly property QtObject topModal: ModalStack.top(menu.Window.window)

    // Not while its page is hidden (pages are kept alive), or behind a modal overlay.
    Shortcut {
        sequence: "Esc"
        enabled: menu.opened && menu.visible && (!menu.topModal || menu.topModal.inside(menu))
        onActivated: {
            menu.close()
            if (menu.returnFocus)
                menu.returnFocus.forceActiveFocus(Qt.TabFocusReason)
        }
    }
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPressed: menu.close()
        onWheel: (wheel) => wheel.accepted = false
    }
    // A press goes through a MouseArea to the pointer handlers of the items below, so a click
    // on an entry was also a click on, say, the picture under it, whose own handler opened it.
    // Taking the press for the menu cancels theirs.
    TapHandler {
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }

    // A tall card can reach the top bar: there it's the card, not a drag handle.
    CaptionHole { target: card }

    Picture {
        id: picture
        // Below and right of the point (left in a right-to-left language),
        // moved back inside the page where there's no room.
        x: Math.max(menu.edgeMargin, Math.min(LayoutMirroring.enabled ? menu.origin.x - width : menu.origin.x, menu.width - width - menu.edgeMargin))
        y: Math.max(menu.edgeMargin, Math.min(menu.origin.y, menu.height - height - menu.edgeMargin))
        width: card.width
        height: card.height
        on: (grown.running || fade.running) && !Theme.reduceMotion
        opacity: menu._seen
        transform: Scale {
            // The point it was opened at, or the edge nearest to it.
            origin.x: Math.max(0, Math.min(picture.width, menu.origin.x - picture.x))
            origin.y: Math.max(0, Math.min(picture.height, menu.origin.y - picture.y))
            xScale: Theme.menuScale + (1 - Theme.menuScale) * grown.value
            yScale: xScale
        }
    }
    Rectangle {
        id: card
        objectName: "contextMenuCard"
        parent: picture.place
        width: 280
        height: column.height + 10
        radius: Theme.radiusMd
        color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
        border.width: 1
        border.color: Theme.outlineVariant
        Accessible.role: Accessible.PopupMenu
        Accessible.name: qsTr("Actions")
        Keys.onDownPressed: (event) => {
            menu.focusEntry(0, 1)
            event.accepted = true
        }
        Keys.onUpPressed: (event) => {
            menu.focusEntry(entryRepeater.count - 1, -1)
            event.accepted = true
        }
        Keys.onEscapePressed: (event) => {
            if (!menu.topModal || menu.topModal.inside(menu)) {
                menu.close()
                if (menu.returnFocus)
                    menu.returnFocus.forceActiveFocus(Qt.TabFocusReason)
                event.accepted = true
            }
        }
        // Clicks on the card are its own.
        MouseArea { anchors.fill: parent }

        Column {
            id: column
            anchors.left: parent.left
            anchors.leftMargin: 5
            y: 5
            width: parent.width - 10
            spacing: 2
            Repeater {
                id: entryRepeater
                model: menu.entries
                delegate: Rectangle {
                    id: entry
                    required property var modelData
                    required property int index
                    readonly property bool separator: modelData.separator === true
                    readonly property bool pickable: !separator && modelData.enabled !== false
                    readonly property bool hasCheck: modelData.checked !== undefined
                    function choose() {
                        if (!entry.pickable)
                            return
                        menu.close()
                        menu.chosen(modelData.key)
                    }
                    width: column.width
                    height: separator ? 9 : 34
                    radius: Theme.radiusSm
                    activeFocusOnTab: pickable
                    color: pickable && hover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    border.width: Theme.focusVisible(entry) ? 2 : 0
                    border.color: Theme.primary
                    Accessible.role: separator ? Accessible.Separator : (hasCheck ? Accessible.CheckBox : Accessible.MenuItem)
                    Accessible.name: separator ? "" : modelData.label
                    Accessible.checkable: hasCheck
                    Accessible.checked: modelData.checked === true
                    Accessible.description: modelData.hint || ""
                    Accessible.onPressAction: entry.choose()
                    Keys.onPressed: (event) => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            entry.choose()
                            event.accepted = true
                        } else if (event.key === Qt.Key_Down) {
                            menu.focusEntry(entry.index + 1, 1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Up) {
                            menu.focusEntry(entry.index - 1, -1)
                            event.accepted = true
                        }
                    }
                    Rectangle {
                        visible: entry.separator
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.leftMargin: 6
                        width: parent.width - 12
                        height: 1
                        color: Theme.outlineVariant
                    }
                    Row {
                        visible: !entry.separator
                        anchors.left: parent.left
                        anchors.leftMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 10
                        opacity: entry.pickable ? 1 : 0.45
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 18
                            name: entry.modelData.checked === true ? Icons.check : (entry.modelData.icon || "")
                            color: entry.modelData.danger ? Theme.error
                                : entry.modelData.checked === true ? Theme.primary : Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, column.width - 46 - hintText.width)
                            role: "bodySmall"
                            elide: Text.ElideRight
                            color: entry.modelData.danger ? Theme.error : Theme.surfaceContent
                            text: entry.separator ? "" : entry.modelData.label
                        }
                    }
                    Txt {
                        id: hintText
                        visible: !entry.separator && text.length > 0
                        anchors.right: parent.right
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        role: "caption"
                        muted: true
                        opacity: entry.pickable ? 1 : 0.45
                        text: entry.separator ? "" : (entry.modelData.hint || "")
                    }
                    HoverHandler { id: hover; enabled: entry.pickable; cursorShape: Theme.controlCursor }
                    TapHandler { enabled: entry.pickable; onTapped: entry.choose() }
                }
            }
        }
    }
}
