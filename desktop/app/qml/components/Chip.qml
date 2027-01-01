// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A small pill with optional icon. `selected` uses the indicator colors and
// the filled glyph.
Rectangle {
    id: chip
    property string text
    property string iconPath
    // Said by screen readers after the text, when the text alone is too short.
    property string description
    property bool selected: false
    property bool interactive: false
    // Straight on the page, not on a card or a sheet: the card's tone there.
    property bool raised: false
    // 28 high with a smaller icon, for the title bar.
    property bool compact: false
    // Its fill while it isn't selected, in the looks that give it one.
    property color restColor: Theme.bloomLight ? (raised ? Theme.surface : Theme.secondaryContainer)
        : Theme.surfaceContainerHigh
    // Under a Marker that's drawn for the selected one: what the chips' own
    // fills go into, an item behind the marker that fills their row's place.
    property Item plates: null
    // A name someone chose (a device, a folder): never set in capitals.
    property alias verbatim: label.verbatim
    signal clicked()

    implicitHeight: compact ? 28 : 32
    // From the label's full width, not the Row's, so a chip given less
    // room than this elides its label instead of growing past it.
    implicitWidth: glyphRoom + label.implicitWidth + 24
    // Not from the icon's `visible`, which is also off while the chip is hidden.
    readonly property real glyphRoom: iconPath.length > 0 ? glyph.width + row.spacing : 0
    radius: Theme.pill(height)
    readonly property color selectedFill: Theme.graphite ? Theme.surfaceContent
        : (Theme.glass
            ? Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.16 : 0.78), Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.28 : 0.16))
            : Theme.primaryContainer)
    readonly property color restFill: Theme.graphite ? "transparent"
        : (Theme.fluent ? Theme.controlFill
            : (Theme.glass ? Qt.rgba(1, 1, 1, Theme.dark ? 0.10 : 0.54) : restColor))
    readonly property color selectedEdge: Theme.graphite ? Theme.surfaceContent : Theme.primary
    readonly property color restEdge: Theme.fluent ? Theme.controlStroke : Theme.outlineVariant
    color: plates ? "transparent" : selected ? selectedFill : restFill
    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
    border.width: plates ? 0 : Theme.graphite || Theme.fluent ? 1 : (!Theme.glass && selected ? 1 : 0)
    border.color: selected ? selectedEdge : restEdge
    Rectangle {
        parent: chip.plates || chip
        visible: chip.plates !== null && chip.visible
        x: chip.x
        y: chip.y
        width: chip.width
        height: chip.height
        radius: chip.radius
        color: chip.restFill
        border.width: Theme.graphite || Theme.fluent ? 1 : 0
        border.color: chip.restEdge
    }
    scale: chip.interactive && mouse.pressed && !Theme.reduceMotion ? Theme.pressScale : 1.0
    Lively on scale {}

    GlassRim {
        radius: chip.radius
        elevated: chip.selected
        sheen: chip.selected ? 1.05 : 0.75
        strength: chip.interactive && mouse.pressed ? 1.4 : (chip.interactive && mouse.containsMouse ? 1.25 : (chip.selected ? 1.1 : 0.85))
        Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    }

    activeFocusOnTab: interactive && visible && enabled
    Accessible.role: interactive ? Accessible.Button : Accessible.StaticText
    Accessible.name: chip.text
    Accessible.description: chip.description
    Accessible.selectable: chip.interactive
    Accessible.selected: chip.selected
    Accessible.onPressAction: if (chip.interactive) chip.clicked()
    // For a chip used as a checkbox, whose readers toggle rather than press.
    Accessible.onToggleAction: if (chip.interactive) chip.clicked()
    Keys.onPressed: (event) => {
        if (chip.interactive && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space)) {
            if (!event.isAutoRepeat)
                chip.clicked()
            event.accepted = true
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: chip.radius
        color: label.color
        opacity: !chip.interactive ? 0 : (mouse.pressed ? 0.14 : (mouse.containsMouse ? 0.07 : 0))
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -3
        radius: chip.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: chip.interactive && Theme.focusVisible(chip)
    }

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 6
        Icon {
            id: glyph
            visible: chip.iconPath.length > 0
            anchors.verticalCenter: parent.verticalCenter
            // Graphite's mono chips are denser.
            size: Theme.graphite || chip.compact ? Theme.iconXs : Theme.iconSm
            name: chip.iconPath
            filled: chip.selected
            color: label.color
        }
        Txt {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            width: Math.max(0, Math.min(implicitWidth, chip.width - 24 - chip.glyphRoom))
            elide: Text.ElideRight
            text: chip.text
            role: "label"
            color: Theme.graphite ? (chip.selected ? Theme.surface : Theme.surfaceContent)
                                  : (Theme.glass ? Theme.surfaceContent
                                      : (chip.selected ? Theme.primaryContainerContent : Theme.surfaceContent))
            // With the fill, or the mark, that goes under it.
            Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        }
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        enabled: chip.interactive
        hoverEnabled: chip.interactive
        cursorShape: chip.interactive ? Theme.controlCursor : Qt.ArrowCursor
        onClicked: chip.clicked()
    }
}
