// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A pill button. Variants: "fill" (primary action), "tonal", "outline",
// "text". Sizes: "md" (40 px) and "sm" (32 px). Works with mouse, touch and
// keyboard (Tab to focus, Enter or Space to press). A held key presses once.
FocusScope {
    id: button
    property string text
    property string iconPath
    // The filled glyph (transport, or a toggle that's on).
    property bool iconFilled: false
    property string variant: "fill"
    property string size: "md"
    property bool busy: false
    // The tonal variant's fill, for a surface the usual one doesn't show on.
    property color tonalColor: Theme.secondaryContainer
    // Takes no press for this long (ms) after it appears, is enabled, gets
    // this set, or arm() is called, so a click or a key meant for what was
    // there a moment ago can't answer a question. 0: ready at once.
    property int armAfterMs: 0
    // Given less room than its words need, goes on on a second line instead
    // of ending in "…": for a sentence that has to be read whole.
    property bool wraps: false
    signal clicked

    readonly property bool small: size === "sm"
    readonly property bool arming: armTimer.running
    readonly property bool interactive: enabled && !busy && !arming

    // Starts the wait again: the button stayed, but asks something new.
    function arm() {
        if (armAfterMs > 0 && visible && enabled)
            armTimer.restart()
        else
            armTimer.stop()
    }
    function pressKey(event) {
        if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
            return
        if (!interactive && !arming)
            return
        event.accepted = true
        if (interactive && !event.isAutoRepeat)
            clicked()
    }
    onArmAfterMsChanged: arm()
    onVisibleChanged: arm()
    onEnabledChanged: arm()
    Component.onCompleted: arm()
    Timer { id: armTimer; interval: button.armAfterMs }
    readonly property color background: {
        // A destructive choice: filled in the error color, in every look.
        if (variant === "danger")
            return mouse.pressed ? Qt.darker(Theme.error, 1.25) : (mouse.containsMouse ? Qt.darker(Theme.error, 1.1) : Theme.error)
        if (Theme.fluent) {
            if (variant === "fill")
                return mouse.pressed ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.80)
                    : (mouse.containsMouse ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.90) : Theme.primary)
            if (variant === "text")
                return mouse.pressed ? Theme.subtleFillTertiary : (mouse.containsMouse ? Theme.subtleFillSecondary : "transparent")
            return mouse.pressed ? Theme.controlFillPressed : (mouse.containsMouse ? Theme.controlFillHover : Theme.controlFill)
        }
        if (variant === "fill")
            return Theme.graphite ? Theme.surfaceContent : Theme.primary
        if (variant === "tonal") {
            if (Theme.glass)
                return Qt.tint(
                    Qt.rgba(1, 1, 1, Theme.dark ? 0.12 : 0.64),
                    Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.20 : 0.12)
                )
            return button.tonalColor
        }
        if (variant === "outline" && Theme.glass)
            return Theme.dark ? Qt.rgba(1, 1, 1, 0.06) : Qt.rgba(1, 1, 1, 0.48)
        return "transparent"
    }
    readonly property color foreground: {
        if (variant === "danger")
            return Theme.errorContent
        if (Theme.fluent) {
            if (variant === "fill")
                return mouse.pressed ? Qt.rgba(Theme.primaryContent.r, Theme.primaryContent.g, Theme.primaryContent.b, 0.70) : Theme.primaryContent
            return mouse.pressed ? Theme.surfaceContentVariant : Theme.surfaceContent
        }
        if (variant === "fill")
            return Theme.graphite ? Theme.surface : Theme.primaryContent
        if (variant === "tonal")
            return Theme.glass ? Theme.surfaceContent : Theme.secondaryContainerContent
        if (variant === "text")
            return Theme.graphite ? Theme.surfaceContent : Theme.primary
        return Theme.surfaceContent
    }

    readonly property real lineHeight: Theme.fluent ? (small ? 28 : 32) : (small ? 32 : 40)
    implicitHeight: wraps ? Math.max(lineHeight, label.contentHeight + 12) : lineHeight
    // Around the label, inside the pill.
    readonly property real padding: variant === "text" ? 20 : (Theme.fluent ? 24 : (small ? 26 : 36))
    // The spinner or the icon before the label, with the gap after it. The
    // same while the button is hidden, so what makes room for it can ask.
    readonly property real lead: busy ? 16 + row.spacing
        : (iconPath.length > 0 ? glyph.width + row.spacing : 0)
    // From the label's full width, not the Row's, so a button given less
    // room than this ends its label in "…" instead of growing past it.
    implicitWidth: lead + label.implicitWidth + padding
    activeFocusOnTab: true
    opacity: enabled && !arming ? 1 : 0.38

    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.onPressAction: if (interactive) button.clicked()
    Keys.onPressed: (event) => button.pressKey(event)

    // Hive: a soft honey halo around a filled button under the pointer.
    Rectangle {
        visible: Theme.hive && button.variant === "fill"
        x: -4; y: -4
        width: parent.width + 8; height: parent.height + 8
        radius: body.radius + 4
        color: Theme.glow
        opacity: button.interactive && (mouse.containsMouse || Theme.focusVisible(button)) ? 1 : 0
        scale: body.scale
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
    }

    // Graphite's flat offset shadow under filled buttons.
    Rectangle {
        visible: Theme.graphite && button.variant === "fill"
        x: 3; y: 3
        width: parent.width; height: parent.height
        radius: body.radius
        color: Theme.buttonShadow
    }

    Rectangle {
        id: body
        width: parent.width
        height: parent.height
        radius: Theme.pill(height)
        color: button.background
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        border.width: Theme.fluent ? (button.variant === "text" ? 0 : 1)
            : (button.variant === "outline" && !Theme.glass ? 1 : 0)
        border.color: Theme.fluent
            ? (button.variant === "fill" ? Qt.rgba(1, 1, 1, 0.08) : Theme.controlStroke)
            : (Theme.hive ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.42 : 0.38) : Theme.outline)
        scale: mouse.pressed && button.interactive ? Theme.pressScale : 1
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }

        // Glass: optical specular rim + overhead sheen that catches more light on hover/press.
        GlassRim {
            visible: Theme.glass && button.variant !== "text" && width > 0 && height > 0
            radius: body.radius
            sheen: button.variant === "outline" ? 0.65 : (button.variant === "fill" || button.variant === "danger" ? 0.85 : 1.05)
            elevated: true
            strength: !button.interactive ? 0.6 : (mouse.pressed ? 1.45 : (mouse.containsMouse ? 1.30 : 0.95))
            Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        }

        // Hive: honey catches the light along the top of a filled button.
        Rectangle {
            visible: Theme.hive && button.variant === "fill"
            anchors.fill: parent
            radius: parent.radius
            gradient: Gradient {
                GradientStop { position: 0.0; color: Qt.rgba(1, 1, 1, Theme.dark ? 0.22 : 0.16) }
                GradientStop { position: 0.55; color: Qt.rgba(1, 1, 1, 0) }
            }
        }

        // Fluent: the darker hairline along the bottom that makes a control look raised.
        Rectangle {
            visible: Theme.fluent && button.variant !== "text" && !mouse.pressed
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.leftMargin: parent.radius
            anchors.rightMargin: parent.radius
            height: 1
            color: button.variant === "fill" ? Qt.rgba(0, 0, 0, Theme.dark ? 0.14 : 0.40) : Theme.controlStrokeBottom
        }

        // Hover & Press state layer (Fluent changes the fill itself).
        Rectangle {
            visible: !Theme.fluent
            anchors.fill: parent
            radius: parent.radius
            color: button.foreground
            opacity: !button.interactive ? 0 : (mouse.pressed ? 0.14 : (mouse.containsMouse ? 0.07 : 0))
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        }

        Row {
            id: row
            anchors.centerIn: parent
            spacing: 8
            // Built only while busy: most buttons never spin, and a ring is
            // a Shape with two animations.
            Loader {
                active: button.busy
                visible: active
                anchors.verticalCenter: parent.verticalCenter
                width: 16; height: 16
                sourceComponent: Spinner { color: button.foreground }
            }
            Icon {
                id: glyph
                visible: button.iconPath.length > 0 && !button.busy
                anchors.verticalCenter: parent.verticalCenter
                size: button.small ? Theme.iconXs : Theme.iconSm
                name: button.iconPath
                filled: button.iconFilled
                color: button.foreground
            }
            Txt {
                id: label
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, Math.min(implicitWidth, button.width - button.padding - button.lead))
                text: button.text
                role: "label"
                color: button.foreground
                size: label.overline ? 11 : (button.small ? 13 : 14)
                weight: Theme.fluent ? 400 : (label.overline ? Theme.labelStyle.weight : Theme.typography.label.weight)
                font.underline: Theme.graphite && button.variant === "text"
                maximumLineCount: button.wraps ? 2 : 1
                wrapMode: button.wraps ? Text.WordWrap : Text.NoWrap
                horizontalAlignment: button.wraps ? Text.AlignHCenter : Text.AlignLeft
                elide: Text.ElideRight
            }
        }
    }

    // Keyboard focus ring.
    Rectangle {
        anchors.fill: body
        anchors.margins: -3
        radius: body.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(button)
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        enabled: button.interactive
        hoverEnabled: true
        cursorShape: button.interactive ? Theme.controlCursor : Qt.ArrowCursor
        onClicked: button.clicked()
    }
}
