// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A small square toggle in Home's Phone controls: an icon with a short name
// under it, lit while on. The phone's own settings (Do Not Disturb, Torch,
// Wi-Fi, Bluetooth, Location, Instant Hotspot) pass their `feature`; one the
// phone doesn't allow shows a lock and asks for `lockedClicked`. This PC's
// toggles (Phone as speaker, Play on phone, Phone sound on this PC) have no
// feature and pass `reason` while they can't be used: dimmed, no lock, the
// reason on hover and for screen readers.
FocusScope {
    id: qbtn
    property string iconPath
    property string shortTitle
    property string label
    property bool active: false
    property var feature: ({ state: "available" })
    // Why it can't be used now ("Play a video on this PC first"), or empty.
    property string reason: ""
    // What it's doing ("Watching on Pixel"), on hover and for screen readers.
    property string detail: ""
    readonly property bool locked: feature.state !== "available"
    readonly property bool available: !locked && reason.length === 0
    readonly property string tip: reason.length > 0 ? reason : detail
    readonly property alias hovered: qhover.hovered
    signal clicked
    signal lockedClicked

    function press() {
        if (available)
            clicked()
        else if (locked)
            lockedClicked()
    }

    // A name on two lines makes the toggle taller; the strip gives every
    // toggle the tallest one's height, so the row stays even.
    implicitHeight: Math.max(52, toggleBody.implicitHeight + 14)
    height: implicitHeight
    // Out of the Tab order once it can't be used, but only after focus has
    // left it: Qt won't take the focused item out (and keeps it in for good).
    activeFocusOnTab: available || activeFocus

    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.description: tip
    Accessible.checked: active
    Accessible.onPressAction: qbtn.press()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            qbtn.press()
            event.accepted = true
        }
    }

    // The tip on hover, drawn here: the app doesn't ship Qt Quick Controls'
    // styles, so their ToolTip would leave the whole card unloaded.
    Timer {
        id: tipDelay
        interval: 450
        running: qhover.hovered && qbtn.tip.length > 0
    }
    Rectangle {
        objectName: "toggleTip"
        visible: qhover.hovered && qbtn.tip.length > 0 && !tipDelay.running
        z: 20
        width: Math.min(tipText.implicitWidth + 16, 260)
        height: tipText.implicitHeight + 10
        x: Math.round((qbtn.width - width) / 2)
        y: -height - 6
        radius: Theme.radiusSm
        color: Theme.menuSurface
        border.width: 1
        border.color: Theme.outlineVariant
        Txt {
            id: tipText
            x: 8
            y: 5
            width: parent.width - 16
            role: "bodySmall"
            wrapMode: Text.Wrap
            text: qbtn.tip
        }
    }

    readonly property color fillColor: {
        if (active && available)
            return Theme.graphite ? Theme.surfaceContent : Theme.primary
        if (active && !available)
            return Theme.graphite ? Theme.surfaceContainerHigh : Theme.secondaryContainer
        return Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
    }
    readonly property color contentColor: {
        if (active && available)
            return Theme.graphite ? Theme.surface : Theme.primaryContent
        if (active && !available)
            return Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
        return available ? Theme.surfaceContent : Theme.surfaceContentVariant
    }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: qbtn.fillColor
        border.width: Theme.focusVisible(qbtn) ? 2 : (Theme.graphite || Theme.glass || (qbtn.active && !qbtn.available) ? 1 : 0)
        border.color: Theme.focusVisible(qbtn) ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
        opacity: qbtn.available || qbtn.active ? 1 : 0.55
        scale: qtap.pressed && qbtn.available ? Theme.pressScale : 1
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 170; easing.type: Easing.OutBack } }

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: qbtn.contentColor
            opacity: qtap.pressed && (qbtn.available || qbtn.locked) ? 0.09 : 0
        }

        Column {
            id: toggleBody
            anchors.centerIn: parent
            width: parent.width - 4
            spacing: 3
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: Theme.iconMd
                name: qbtn.iconPath
                filled: qbtn.active
                color: qbtn.contentColor
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "caption"
                size: Theme.graphite ? 9 : 11
                font.letterSpacing: Theme.graphite || Theme.cjk || Theme.arabic ? 0 : (graphiteLabel ? Theme.labelStyle.tracking : spec.tracking) * size
                color: qbtn.contentColor
                text: qbtn.shortTitle
                // "Phone sound" fits on two lines rather than ending in "…".
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }

        Icon {
            visible: qbtn.locked
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 4
            size: 12
            name: Icons.lock
            color: qbtn.contentColor
            opacity: 0.7
        }
    }

    HoverHandler { id: qhover; cursorShape: qbtn.available || qbtn.locked ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { id: qtap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: qbtn.press() }
}
