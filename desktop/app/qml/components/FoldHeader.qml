// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A section's header in the one-page Settings (#813): its icon, title and
// subtitle, the New pill, a count and its problem chip, and a chevron. It
// opens and folds the section under it. No card of its own (Bloom,
// Graphite, Fluent), so the page isn't boxes in boxes; over Hive's comb
// and Glass' backdrop it gets the card surface, so text never sits on them.
Item {
    id: header
    // A StrokeIcons path or an Icons glyph (SettingsIcon), with the glyph's
    // size, weight and optical size (0: the ramp rule). lightIcon draws it
    // in Settings › Appearance's lighter set: wght 300 at opsz 24.
    property string iconPath
    property bool lightIcon: false
    property real iconSize: 20
    property real iconWeight: lightIcon ? Theme.iconLightWeight : Theme.iconWeight
    property real iconOpticalSize: lightIcon ? Theme.iconLightOpticalSize : 0
    property string title
    property string subtitle
    property bool open: false
    property bool isNew: false
    // A count on the right (Devices), or "".
    property string badgeText
    // A problem chip: kind "need" or "limited", and its text; "" for none.
    property string chipKind
    property string chipText
    signal toggled()

    // Below this the chips go under the subtitle.
    readonly property bool narrow: width < 560
    readonly property bool framed: Theme.hive || Theme.glass
    readonly property bool hasChips: isNew || badgeText.length > 0 || chipText.length > 0
    readonly property bool hovered: mouse.containsMouse

    implicitHeight: Math.max(58, texts.implicitHeight + (narrow && hasChips ? chips.implicitHeight + 6 : 0) + 20)
    activeFocusOnTab: true

    Accessible.role: Accessible.Button
    Accessible.name: title
    Accessible.description: chipText.length > 0 ? subtitle + ". " + chipText : subtitle
    Accessible.expandable: true
    Accessible.expanded: open
    Accessible.onPressAction: header.toggled()

    Keys.onPressed: (event) => {
        // The arrow towards the text opens, as in a tree: Left in a
        // right-to-left language.
        const openKey = LayoutMirroring.enabled ? Qt.Key_Left : Qt.Key_Right
        const closeKey = LayoutMirroring.enabled ? Qt.Key_Right : Qt.Key_Left
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            header.toggled()
            event.accepted = true
        } else if (event.key === openKey && !header.open) {
            header.toggled()
            event.accepted = true
        } else if (event.key === closeKey && header.open) {
            header.toggled()
            event.accepted = true
        }
    }

    Rectangle {
        id: surface
        anchors.fill: parent
        radius: Theme.radiusLg
        color: Theme.fluent
            ? (mouse.pressed ? Theme.subtleFillTertiary : (header.hovered ? Theme.subtleFillSecondary : (header.framed ? Theme.cardColor : "transparent")))
            : (header.hovered || mouse.pressed
                ? (header.framed ? Qt.tint(Theme.cardColor, Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.05))
                                 : Theme.surfaceContainer)
                : (header.framed ? Theme.cardColor : "transparent"))
        border.width: Theme.focusVisible(header) ? 2 : (header.framed && !Theme.glass ? 1 : 0)
        border.color: Theme.focusVisible(header) ? Theme.primary : Theme.cardBorder
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

        GlassRim {
            visible: Theme.glass && !Theme.focusVisible(header) && width > 0 && height > 0
            radius: surface.radius
            strength: mouse.pressed ? 1.35 : (header.hovered ? 1.2 : 0.95)
            Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        }
    }

    Rectangle {
        id: tile
        objectName: "foldTile"
        anchors.left: parent.left
        anchors.leftMargin: 12
        y: Math.round(header.narrow && header.hasChips ? (texts.y + Math.min(texts.implicitHeight, 36) / 2 - height / 2) : (header.height - height) / 2)
        width: 36
        height: 36
        radius: Theme.graphite ? Theme.radiusSm : 12
        color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
        border.width: Theme.graphite || Theme.glass ? 1 : 0
        border.color: Theme.glass ? Theme.cardBorder : Theme.outlineVariant
        SettingsIcon {
            anchors.centerIn: parent
            width: header.iconSize
            height: header.iconSize
            source: header.iconPath
            weight: header.iconWeight
            opticalSize: header.iconOpticalSize
            color: Theme.surfaceContentVariant
        }
    }

    Column {
        id: texts
        objectName: "foldTexts"
        // Between the tile and the chevron, mirrored in a right-to-left language.
        readonly property bool rtl: LayoutMirroring.enabled
        x: rtl ? tile.x - 14 - width : tile.x + tile.width + 14
        width: header.width - 12 - tile.width - 14 - 14 - chevron.width - 12
            - (header.narrow || !header.hasChips ? 0 : chips.implicitWidth + 14)
        y: header.narrow && header.hasChips ? 10 : Math.round((header.height - implicitHeight) / 2)
        spacing: 1
        Txt {
            width: parent.width
            text: header.title
            role: "title"
            size: 15
            weight: 600
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
        }
        Txt {
            visible: header.subtitle.length > 0
            width: parent.width
            text: header.subtitle
            role: "bodySmall"
            size: 12.5
            muted: true
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
        }
    }

    Row {
        id: chips
        visible: header.hasChips
        spacing: 6
        x: header.narrow ? (texts.rtl ? texts.x + texts.width - implicitWidth : texts.x)
            : (texts.rtl ? chevron.x + chevron.width + 14 : chevron.x - 14 - implicitWidth)
        y: header.narrow ? texts.y + texts.implicitHeight + 6 : Math.round((header.height - height) / 2)
        NewPill {
            visible: header.isNew
            anchors.verticalCenter: parent.verticalCenter
        }
        Rectangle {
            visible: header.badgeText.length > 0
            anchors.verticalCenter: parent.verticalCenter
            height: 20
            width: Math.max(20, badgeLabel.implicitWidth + 10)
            radius: Theme.graphite ? Theme.radiusSm : 10
            color: Theme.surfaceContainerHighest
            Txt {
                id: badgeLabel
                anchors.centerIn: parent
                role: "caption"
                text: header.badgeText
                color: Theme.surfaceContentVariant
            }
        }
        StatusChip {
            visible: header.chipText.length > 0
            anchors.verticalCenter: parent.verticalCenter
            kind: header.chipKind
            text: header.chipText
        }
    }

    StrokeIcon {
        id: chevron
        objectName: "foldChevron"
        x: texts.rtl ? 12 : header.width - width - 12
        y: Math.round((header.height - height) / 2)
        width: 20
        height: 20
        path: StrokeIcons.chevronDown
        color: Theme.surfaceContentVariant
        rotation: header.open ? 180 : 0
        Behavior on rotation { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
    }

    // A line under a folded header; an open one has its cards under it.
    Rectangle {
        visible: !header.open && !header.framed
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 1
        color: Theme.outlineVariant
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Theme.controlCursor
        onClicked: header.toggled()
    }
}
