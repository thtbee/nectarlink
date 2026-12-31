// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A navigation rail destination: an icon in a pill indicator above a label.
// The selected one shows in the pill and the icon's colour; a stroke icon
// also grows a touch, a glyph fills instead.
FocusScope {
    id: item
    property string iconPath
    property string text
    property bool selected: false
    // Something new here (a count): shown as a badge on the icon, 0 for none.
    property int badge: 0
    // Missed calls: the one badge in red.
    property bool badgeUrgent: false
    // Something of it goes on in the background: a small dot on the icon.
    property bool busy: false
    // Tighter height for short windows so the rail stays clear of the pair button.
    property bool compact: false
    // Shorter still: the icon alone, its name in a tip.
    property bool iconOnly: false
    // Drag, press-and-hold, and Alt+Up/Down move it (all pages except pinned ones).
    property bool movable: false
    onMovableChanged: if (!movable && mouse) mouse.cancelDrag()
    // Lifted while being dragged to a new position.
    property bool lifted: false
    // Whoever holds the items draws the mark of the selected one (a Marker),
    // which goes from one to the other. Off: the item has its own.
    property bool marked: false
    // Where that mark goes, in this item.
    readonly property rect markAt: Theme.fluent
        ? Qt.rect(LayoutMirroring.enabled ? width - 5 : 2, (height - 16) / 2, 3, 16)
        : Qt.rect(pill.x, pill.y, pill.width, pill.height)
    // Its context menu is open.
    property bool menuActive: false
    // Whether right-click, Shift+F10 and Menu open a context menu on this button.
    property bool contextMenuEnabled: false
    // How long to press-and-hold before lifting for a drag.
    property int holdDelayMs: 280
    readonly property alias hovered: mouse.containsMouse
    property bool activeHover: mouse.containsMouse
    signal clicked
    // A right click, Shift+F10 or the Menu key, at a point in this item.
    signal menuRequested(real x, real y, bool byKeyboard)
    signal moveRequested(int by)
    // A drag, in scene coordinates: started by press-and-hold or past 8 px.
    signal dragStarted(point scenePos)
    signal dragMoved(point scenePos)
    signal dragFinished(point scenePos)
    signal dragCancelled

    implicitWidth: 84
    implicitHeight: iconOnly ? 40 : compact ? (Theme.fluent ? 46 : 48) : (Theme.fluent ? 52 : 54)
    activeFocusOnTab: true

    Accessible.role: Accessible.PageTab
    Accessible.name: badge > 0 ? qsTr("%1, %n new", "", badge).arg(text)
        : busy ? qsTr("%1, running").arg(text) : text
    Accessible.description: !movable ? ""
        : (Qt.platform.os === "osx"
            ? qsTr("Option+Up or Option+Down moves it.")
            : qsTr("Alt+Up or Alt+Down moves it."))
    Accessible.selected: selected
    Accessible.onPressAction: item.clicked()
    Keys.onPressed: (event) => {
        const altReorder = (event.modifiers & Qt.AltModifier)
            && !(event.modifiers & (Qt.ControlModifier | Qt.ShiftModifier | Qt.MetaModifier))
        const ctrlShiftReorder = (event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier)
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            item.clicked()
            event.accepted = true
        } else if ((altReorder || ctrlShiftReorder) && (event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
            if (item.movable)
                item.moveRequested(event.key === Qt.Key_Up ? -1 : 1)
            event.accepted = true
        } else if (event.key === Qt.Key_Escape && mouse.dragging) {
            mouse.cancelDrag()
            event.accepted = true
        } else if ((item.contextMenuEnabled || item.movable)
                && (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)))) {
            item.menuRequested(pill.x + pill.width / 2, pill.y + pill.height / 2, true)
            event.accepted = true
        }
    }

    // Lifted card backdrop while dragging to a new position (#1062).
    Rectangle {
        id: liftFrame
        objectName: "navLiftFrame"
        anchors.fill: parent
        anchors.leftMargin: 2
        anchors.rightMargin: 2
        radius: Theme.fluent ? 4 : Theme.radiusMd
        visible: item.lifted
        color: Theme.glass
            ? Qt.rgba(Theme.surfaceContainerHighest.r, Theme.surfaceContainerHighest.g, Theme.surfaceContainerHighest.b, Theme.dark ? 0.78 : 0.88)
            : (Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest)
        border.width: 1
        border.color: Theme.primary
        opacity: item.lifted ? 0.96 : 0
    }

    // Fluent: the whole item gets a subtle fill on hover and when selected, and
    // the selected one an accent pill at its left edge, as Windows 11's own
    // apps draw their navigation.
    Rectangle {
        visible: Theme.fluent && !item.lifted
        anchors.fill: parent
        anchors.leftMargin: 2
        anchors.rightMargin: 2
        radius: 4
        color: item.selected
            ? (mouse.pressed ? Theme.subtleFillTertiary : Theme.subtleFillSecondary)
            : (mouse.pressed ? Theme.subtleFillTertiary : (item.activeHover || item.menuActive ? Theme.subtleFillSecondary : "transparent"))
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 83 } }
        Rectangle {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            width: 3
            height: mouse.pressed ? 10 : 16
            radius: 1.5
            color: Theme.primary
            opacity: item.selected && !item.marked ? 1 : 0
            Behavior on height { enabled: !Theme.reduceMotion; NumberAnimation { duration: 167; easing.type: Easing.OutCubic } }
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 167 } }
        }
    }

    Rectangle {
        id: pill
        anchors.horizontalCenter: parent.horizontalCenter
        y: item.iconOnly ? (item.height - height) / 2 : item.compact ? (Theme.fluent ? 3 : 1) : (Theme.fluent ? 6 : 2)
        width: 52; height: item.iconOnly ? (Theme.fluent ? 24 : 32) : item.compact ? (Theme.fluent ? 24 : 28) : (Theme.fluent ? 24 : 32)
        radius: Theme.pill(height)
        color: "transparent"
        scale: item.lifted ? 1.04 : (mouse.pressed ? Theme.pressScale : 1.0)
        Lively on scale {}

        Rectangle {
            id: pillFill
            anchors.centerIn: parent
            height: parent.height
            readonly property bool chosen: item.selected && !item.marked
            width: chosen ? parent.width : (item.activeHover || item.menuActive ? 42 : 24)
            radius: parent.radius
            visible: !Theme.fluent
            color: chosen
                ? Theme.railMark
                : (Theme.glass ? Qt.rgba(1, 1, 1, Theme.dark ? 0.12 : 0.42) : Theme.surfaceContent)
            opacity: chosen ? 1.0 : item.selected ? 0 : (item.activeHover || item.menuActive ? (Theme.glass ? 0.85 : 0.08) : 0.0)
            border.width: 0
            Behavior on width {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 180; easing.type: Easing.OutCubic }
            }
            Behavior on opacity {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }
            Behavior on color {
                enabled: !Theme.reduceMotion
                ColorAnimation { duration: Theme.fadeFast }
            }

            GlassRim {
                visible: Theme.glass && pillFill.chosen && width > 0 && height > 0
                radius: pillFill.radius
                strength: item.activeHover ? 1.35 : 1.1
                sheen: 1.05
                Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
            }
        }

        Icon {
            id: navIcon
            objectName: "navIcon"
            anchors.centerIn: parent
            size: Theme.iconLg
            name: item.iconPath
            filled: item.selected
            color: Theme.fluent
                ? (item.selected ? Theme.primary : Theme.surfaceContent)
                : (item.selected ? Theme.indicatorContent : (item.activeHover ? Theme.surfaceContent : Theme.surfaceContentVariant))
            // A stroke drawing grows a little when selected or hovered, as
            // the rail always did; a glyph fills instead and never grows, so
            // it's never resampled.
            scale: Theme.fluent || !navIcon.stroked ? 1.0
                : (item.selected ? 1.05 : (item.activeHover ? 1.02 : 1.0))
            Behavior on scale {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 160; easing.type: Easing.OutCubic }
            }
            Behavior on color {
                enabled: !Theme.reduceMotion
                ColorAnimation { duration: Theme.fadeFast }
            }
        }
    }
    Badge {
        objectName: "navBadge"
        // On the icon's top right corner (top left when mirrored).
        readonly property real ltrX: pill.x + pill.width / 2 + 6
        x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
        y: pill.y - (Theme.fluent ? 2 : 1)
        count: item.badge
        urgent: item.badgeUrgent
    }
    Rectangle {
        objectName: "navBusy"
        visible: item.busy && item.badge === 0
        readonly property real ltrX: pill.x + pill.width / 2 + 7
        x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
        y: pill.y + (Theme.fluent ? 0 : 3)
        width: 8
        height: 8
        radius: 4
        color: Theme.graphite ? Theme.surfaceContent : Theme.primary
    }
    Txt {
        objectName: "navLabel"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: pill.bottom
        anchors.topMargin: item.compact ? 2 : 4
        visible: !item.iconOnly
        width: item.width - 8
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideRight
        // With larger text a long name gets a little smaller before it's cut.
        fontSizeMode: Text.HorizontalFit
        minimumPixelSize: 10
        text: item.text
        role: "caption"
        // Small enough for "Notifications" in one line, in every theme.
        size: Theme.graphite ? 11 : Math.round(spec.size)
        weight: Theme.graphite || Theme.fluent ? 400 : (item.selected ? 600 : 500)
        // Full strength on Glass too: over a see-through rail the softer colour
        // turned faint, small CJK labels most of all (#733).
        color: Theme.fluent || Theme.glass ? Theme.surfaceContent
            : (item.selected || item.activeHover ? Theme.surfaceContent : Theme.surfaceContentVariant)
        Behavior on color {
            enabled: !Theme.reduceMotion
            ColorAnimation { duration: Theme.fadeFast }
        }
    }
    Rectangle {
        anchors.fill: Theme.fluent ? item : pill
        anchors.margins: Theme.fluent ? 0 : -3
        radius: Theme.fluent ? 6 : pill.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(item)
    }
    RailTip {
        owner: item
        text: item.iconOnly ? item.text : ""
        wanted: item.iconOnly && mouse.containsMouse && !mouse.pressed && !item.lifted && !item.menuActive
    }
    Timer {
        id: holdTimer
        interval: item.holdDelayMs
        onTriggered: {
            if (mouse.pressed && (mouse.pressedButtons & Qt.LeftButton) && item.movable && !mouse.dragging)
                mouse.beginDrag(mouse.pressAt)
        }
    }
    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: item.contextMenuEnabled || item.movable ? (Qt.LeftButton | Qt.RightButton) : Qt.LeftButton
        cursorShape: item.lifted ? Qt.ClosedHandCursor : Theme.controlCursor
        property point pressAt: Qt.point(0, 0)
        property bool dragging: false
        // The release that ends a drag is also a click (the item moved with
        // the pointer); this skips that one.
        property bool dragged: false

        function beginDrag(scenePos) {
            dragging = true
            preventStealing = true
            item.dragStarted(scenePos)
        }
        function cancelDrag() {
            holdTimer.stop()
            preventStealing = false
            if (dragging) {
                dragging = false
                dragged = true
                item.dragCancelled()
            }
        }

        onPressed: (event) => {
            holdTimer.stop()
            dragging = false
            dragged = false
            pressAt = mapToItem(null, event.x, event.y)
            if (item.movable && event.button === Qt.LeftButton) {
                // Keep an enclosing scrolling Flickable from stealing a reorder
                // drag before the 8 px threshold or press-and-hold timer fires.
                preventStealing = true
                holdTimer.restart()
            } else {
                preventStealing = false
            }
        }
        onPositionChanged: (event) => {
            if (!pressed || !(pressedButtons & Qt.LeftButton) || !item.movable)
                return
            const at = mapToItem(null, event.x, event.y)
            if (!dragging && Math.abs(at.y - pressAt.y) > 8) {
                holdTimer.stop()
                beginDrag(pressAt)
            }
            if (dragging)
                item.dragMoved(at)
        }
        onReleased: (event) => {
            holdTimer.stop()
            preventStealing = false
            if (dragging) {
                dragging = false
                dragged = true
                item.dragFinished(mapToItem(null, event.x, event.y))
            }
        }
        onCanceled: {
            holdTimer.stop()
            preventStealing = false
            if (dragging) {
                dragging = false
                item.dragCancelled()
            }
        }
        Component.onDestruction: cancelDrag()
        onClicked: (event) => {
            if (dragged) {
                dragged = false
                return
            }
            if (event.button === Qt.RightButton) {
                if (item.contextMenuEnabled || item.movable)
                    item.menuRequested(event.x, event.y, false)
            } else {
                item.clicked()
            }
        }
    }
}
