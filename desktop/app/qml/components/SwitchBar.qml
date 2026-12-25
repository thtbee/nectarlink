// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A full-width row with an icon, a title, an optional caption and a switch
// (Phone as speaker, Play on phone). A click anywhere on it flips the
// switch. It fills in as the switch turns on, at the switch's pace;
// `enabled: false` greys it out until it can be used.
Rectangle {
    id: bar
    property string iconPath
    property string title
    // Shown under the title when not empty.
    property string caption
    property bool checked: false
    signal toggled(bool on)

    // How far on it looks, 0..1: the switch's own color progress.
    readonly property real tone: barSwitch.tone
    readonly property color onFill: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainer
    readonly property color offFill: Theme.graphite
        ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0)
        : Theme.surfaceContainerHigh
    readonly property color ink: mix(Theme.surfaceContent,
        Theme.graphite ? Theme.surface : Theme.secondaryContainerContent, tone)

    function mix(a, b, t) {
        return Qt.rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
    }

    height: 44
    radius: Theme.radiusMd
    color: mix(offFill, onFill, tone)
    // Off, Graphite's outline (none elsewhere: it ends in the fill); on, the accent.
    border.width: 1
    border.color: mix(Theme.graphite ? Theme.outlineVariant : offFill, Theme.primary, tone)

    // Hover and press, as a wash of the row's ink.
    Rectangle {
        anchors.fill: parent
        anchors.margins: bar.border.width
        radius: bar.radius - bar.border.width
        color: bar.ink
        opacity: !bar.enabled ? 0 : rowTap.pressed ? 0.10 : rowHover.hovered ? 0.05 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    }

    Row {
        anchors.left: parent.left
        anchors.leftMargin: 12
        anchors.right: barSwitch.left
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        spacing: 10
        opacity: bar.enabled ? 1 : 0.38
        Icon {
            id: barIcon
            anchors.verticalCenter: parent.verticalCenter
            size: Theme.iconSm
            name: bar.iconPath
            filled: barSwitch.shownOn
            color: bar.ink
        }
        Column {
            width: parent.width - barIcon.width - parent.spacing
            anchors.verticalCenter: parent.verticalCenter
            spacing: 1
            Txt {
                width: parent.width
                role: "label"
                elide: Text.ElideRight
                color: bar.ink
                text: bar.title
            }
            Txt {
                visible: bar.caption.length > 0
                width: parent.width
                role: "caption"
                elide: Text.ElideRight
                color: bar.ink
                opacity: 0.85
                text: bar.caption
            }
        }
    }
    Toggle {
        id: barSwitch
        objectName: "switchBarToggle"
        anchors.right: parent.right
        anchors.rightMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        label: bar.title
        checked: bar.checked
        onToggled: (on) => bar.toggled(on)
    }

    // The switch takes its own clicks; this is the rest of the row.
    HoverHandler {
        id: rowHover
        cursorShape: Theme.controlCursor
    }
    TapHandler {
        id: rowTap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: barSwitch.flip()
    }
}
