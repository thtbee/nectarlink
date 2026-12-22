// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A short message at the bottom of the window that hides itself, with an
// optional context action chip (e.g. "Open", "Call", "Track").
Rectangle {
    id: toast
    property int timeout: 4000
    property int actionTimeout: 6500
    property string actionText: ""
    signal actionTriggered()

    function show(message) {
        label.text = message
        actionText = ""
        shown = true
        timer.interval = toast.timeout
        timer.restart()
    }

    function showWithAction(message, actionLabel) {
        label.text = message
        actionText = actionLabel || ""
        shown = true
        timer.interval = actionText.length > 0 ? toast.actionTimeout : toast.timeout
        timer.restart()
    }

    property bool shown: false
    visible: opacity > 0
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.bottom: parent.bottom
    anchors.bottomMargin: rise.value
    MotionSpring {
        id: rise
        target: toast.shown || Theme.reduceMotion ? 24 : -toast.height
        stiffness: Theme.springStandard.stiffness
        damping: Theme.springStandard.damping
        restDistance: 0.1
        restSpeed: 5
        enabled: !Theme.reduceMotion
    }
    opacity: shown ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    z: 200

    readonly property bool hasAction: actionText.length > 0
    width: Math.min(contentRow.implicitWidth + (hasAction ? 28 : 40), parent.width - 48)
    height: 44
    radius: Theme.pill(height)
    color: Theme.glass
        ? (Theme.dark ? Qt.rgba(0.08, 0.09, 0.11, 0.84) : Qt.rgba(0.98, 0.98, 1.0, 0.88))
        : Theme.surfaceContent

    GlassRim {
        radius: toast.radius
        strength: 1.2
        sheen: 1.0
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: hasAction ? (label.text + " " + actionText) : label.text

    Row {
        id: contentRow
        anchors.centerIn: parent
        spacing: 12

        Txt {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, toast.parent.width - (toast.hasAction ? actionChip.width + 100 : 88))
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            role: "body"
            color: Theme.glass ? Theme.surfaceContent : Theme.surface
        }

        Rectangle {
            id: actionChip
            visible: toast.hasAction
            anchors.verticalCenter: parent.verticalCenter
            width: chipLabel.implicitWidth + 24
            height: 30
            radius: Theme.pill(height)
            color: chipHover.hovered
                ? Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.92)
                : Theme.primaryContainer
            activeFocusOnTab: toast.shown && toast.hasAction

            Accessible.role: Accessible.Button
            Accessible.name: toast.actionText
            Accessible.onPressAction: trigger()

            function trigger() {
                toast.shown = false
                timer.stop()
                toast.actionTriggered()
            }

            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    if (!event.isAutoRepeat)
                        trigger()
                    event.accepted = true
                }
            }

            Rectangle {
                anchors.fill: parent
                anchors.margins: -3
                radius: parent.radius + 3
                color: "transparent"
                border.width: 2
                border.color: Theme.primary
                visible: Theme.focusVisible(actionChip)
            }

            Txt {
                id: chipLabel
                anchors.centerIn: parent
                text: toast.actionText
                role: "label"
                color: Theme.primaryContainerContent
            }

            HoverHandler { id: chipHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: actionChip.trigger() }
        }
    }

    // Stays while the pointer is on it, so its action can be reached.
    HoverHandler {
        onHoveredChanged: if (hovered) timer.stop(); else if (toast.shown) timer.restart()
    }
    Timer { id: timer; interval: toast.timeout; onTriggered: toast.shown = false }
}

