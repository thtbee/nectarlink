// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A round icon button (or compact icon+text pill) with a hover tooltip and accessible name.
// 36×36 with a 20 px icon; `compact` is 32×32 with 18, for tight spots such
// as a tile's side action. With text, the icon is 18.
FocusScope {
    id: button
    property string iconPath
    property bool compact: false
    property int iconSize: hasText || compact ? Theme.iconSm : Theme.iconMd
    // The filled glyph, for a toggle that's on.
    property bool iconFilled: false
    // Turns the icon, not the button (its focus ring and hover stay put):
    // set `spins` on a button whose icon turns, so it's drawn for motion
    // from the start, and animate iconRotation.
    property bool spins: false
    property real iconRotation: 0
    // Play's optical nudge (px right), passed to the icon.
    property int iconOpticalX: 0
    property string text: ""
    // Off: the icon alone, for a bar with no room for the text. It's still
    // the button's name.
    property bool showText: true
    property string label
    property bool tonal: false
    property bool filled: false
    // Asks before something that can't be undone easily: in the error color.
    property bool danger: false
    // A small dot at the top right: something new behind this button.
    property bool dot: false
    // A count badge at the top right: e.g. pending offline sends (#1300). Hidden at 0.
    property int badgeCount: 0
    // Working on what it was pressed for: takes no press, and keeps its size
    // without its text, for whoever shows the progress there.
    property bool busy: false
    // A held Enter or Space presses again and again: for steps, such as volume.
    property bool keyRepeats: false
    // On, in a bar over a picture or video: a patch of its own color behind
    // the icon, so it isn't told by color alone.
    property bool lit: false
    property color iconColor: danger ? Theme.errorContent : filled ? (Theme.graphite ? Theme.surface : Theme.primaryContent)
        : (tonal ? Theme.secondaryContainerContent : Theme.surfaceContentVariant)
    signal clicked

    readonly property bool hasText: showText && text.length > 0
    readonly property real textWidth: contentRow.implicitWidth + 24
    // How wide it is with its text, also while that isn't shown.
    readonly property real fullWidth: (iconPath.length > 0 ? glyph.width + 6 : 0) + buttonText.implicitWidth + 24
    readonly property string effectiveTip: label.length > 0 ? label : text
    property bool _tipShown: false
    // Clicked: no tip again until the pointer comes back.
    property bool _tipDone: false
    property bool _tipLoaded: false

    implicitWidth: hasText ? textWidth : (compact ? 32 : 36)
    implicitHeight: compact ? 32 : 36
    activeFocusOnTab: true
    opacity: enabled ? 1 : 0.38
    Component.onDestruction: _tipShown = false
    onVisibleChanged: if (!visible) { _tipShown = false }
    onEnabledChanged: if (!enabled) { _tipShown = false }

    Accessible.role: Accessible.Button
    Accessible.name: text.length > 0 ? text : label
    Accessible.description: badgeCount > 0 ? qsTr("%1 pending").arg(badgeCount)
        : (dot ? qsTr("New changes")
            : (text.length > 0 && label.length > 0 && label !== text ? label : ""))
    Accessible.onPressAction: if (enabled && !busy) button.clicked()
    function pressKey(event) {
        if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
            return
        event.accepted = true
        if (!busy && (!event.isAutoRepeat || keyRepeats))
            clicked()
    }
    Keys.onPressed: (event) => button.pressKey(event)

    Rectangle {
        id: body
        anchors.fill: parent
        radius: Theme.pill(height)
        color: button.danger ? Theme.error
            : button.filled ? (Theme.graphite ? Theme.surfaceContent : Theme.primary)
            : button.tonal ? (Theme.glass
                ? Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.12 : 0.64), Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.20 : 0.12))
                : Theme.secondaryContainer)
            : "transparent"
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        border.width: Theme.graphite && button.hasText ? 1 : 0
        border.color: button.tonal ? Theme.surfaceContent : Theme.outlineVariant
        scale: mouse.pressed ? Theme.pressScale : 1
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }

        Rectangle {
            anchors.fill: parent
            visible: button.lit
            radius: parent.radius
            color: Qt.rgba(button.iconColor.r, button.iconColor.g, button.iconColor.b, 0.22)
        }
        GlassRim {
            visible: Theme.glass && (button.tonal || button.filled) && width > 0 && height > 0
            radius: body.radius
            sheen: button.filled ? 0.85 : 1.0
            strength: mouse.pressed ? 1.4 : (mouse.containsMouse ? 1.25 : 0.95)
            Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        }

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: button.filled ? button.iconColor : Theme.surfaceContent
            opacity: mouse.pressed ? 0.14 : (mouse.containsMouse ? 0.08 : 0)
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        }
        Row {
            id: contentRow
            anchors.centerIn: parent
            opacity: button.busy ? 0 : 1
            spacing: button.hasText ? 6 : 0
            Icon {
                id: glyph
                visible: button.iconPath.length > 0
                anchors.verticalCenter: parent.verticalCenter
                size: button.iconSize
                name: button.iconPath
                filled: button.iconFilled
                curveRendered: button.spins
                rotation: button.iconRotation
                // The optical nudge is for a lone glyph; beside text it stays put.
                opticalX: button.hasText ? 0 : button.iconOpticalX
                color: button.iconColor
            }
            Txt {
                id: buttonText
                visible: button.hasText
                anchors.verticalCenter: parent.verticalCenter
                text: button.text
                role: "label"
                size: buttonText.overline ? 11 : 13
                color: button.filled || button.danger ? button.iconColor : (button.tonal ? Theme.secondaryContainerContent : Theme.surfaceContent)
            }
        }
    }
    Rectangle {
        width: 6
        height: 6
        radius: 3
        x: LayoutMirroring.enabled ? 5 : body.width - 11
        y: 7
        color: Theme.primary
        visible: opacity > 0
        opacity: button.dot && button.badgeCount <= 0 ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
    }
    Rectangle {
        id: countBadge
        objectName: "iconButtonBadge"
        visible: button.badgeCount > 0
        width: Math.max(16, countBadgeText.implicitWidth + 7)
        height: 16
        radius: 8
        x: LayoutMirroring.enabled ? 0 : body.width - width
        y: 0
        color: Theme.primary
        border.width: Theme.fluent || Theme.glass ? 0 : 1.5
        border.color: Theme.surface

        Txt {
            id: countBadgeText
            anchors.centerIn: parent
            text: button.badgeCount > 99 ? "99+" : String(button.badgeCount)
            role: "label"
            size: 10
            weight: 700
            color: Theme.primaryContent
        }
    }
    Rectangle {
        anchors.fill: body
        anchors.margins: -3
        radius: body.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(button)
    }

    Timer {
        id: tipTimer
        interval: 450
        repeat: false
        running: mouse.containsMouse && !mouse.pressed && button.enabled && button.visible && button.effectiveTip.length > 0 && !button._tipShown && !button._tipDone
        onTriggered: {
            if (mouse.containsMouse && button.visible) {
                button._tipLoaded = true
                if (tooltipLoader.item)
                    tooltipLoader.item.reposition()
                button._tipShown = true
            }
        }
    }

    Loader {
        id: tooltipLoader
        active: button._tipLoaded && button.effectiveTip.length > 0
        sourceComponent: Component {
            Rectangle {
                id: tooltipPill
                property bool shown: button._tipShown
                // Always in the window's top layer: its position is worked out there
                // before it shows (attached to the button until visible, it came out
                // at the window's top-left corner).
                parent: button.Window.contentItem ? button.Window.contentItem : button
                onParentChanged: if (shown) reposition()
                onShownChanged: if (shown) reposition()
                Component.onCompleted: if (shown) reposition()
                z: 1000
                visible: opacity > 0 && button.effectiveTip.length > 0
                opacity: shown && mouse.containsMouse && !mouse.pressed && button.visible && button.enabled ? 1 : 0
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
                width: Math.min(tipText.implicitWidth + 18, 300)
                height: tipText.implicitHeight + 10
                radius: Theme.graphite ? Theme.radiusXs : Theme.radiusSm
                color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
                border.width: 1
                border.color: Theme.outlineVariant
                onWidthChanged: if (shown) reposition()

                function reposition() {
                    const host = parent
                    if (!host || host.width <= 0 || host.height <= 0)
                        return
                    const w = width
                    const h = height
                    const below = button.mapToItem(host, button.width / 2, button.height + 6)
                    const above = button.mapToItem(host, button.width / 2, -h - 6)
                    const maxX = Math.max(8, host.width - w - 8)
                    x = Math.round(Math.max(8, Math.min(maxX, below.x - w / 2)))
                    y = Math.round((below.y + h + 8 <= host.height) ? below.y : Math.max(8, above.y))
                }

                Txt {
                    id: tipText
                    anchors.centerIn: parent
                    width: Math.min(implicitWidth, 282)
                    elide: Text.ElideRight
                    role: "caption"
                    color: Theme.surfaceContent
                    text: button.effectiveTip
                }
            }
        }
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        enabled: !button.busy
        hoverEnabled: true
        cursorShape: Theme.controlCursor
        onContainsMouseChanged: if (!containsMouse) { button._tipShown = false; button._tipDone = false }
        onClicked: {
            button._tipShown = false
            button._tipDone = true
            button.clicked()
        }
    }
}
