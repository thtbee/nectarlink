// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as Controls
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

    height: 52
    activeFocusOnTab: available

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

    Controls.ToolTip.visible: qhover.hovered && tip.length > 0
    Controls.ToolTip.delay: 450
    Controls.ToolTip.text: tip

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
                font.letterSpacing: Theme.graphite ? 0 : (graphiteLabel ? Theme.labelStyle.tracking : spec.tracking) * size
                color: qbtn.contentColor
                text: qbtn.shortTitle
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
