// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A short message at the bottom of the window that hides itself, with an
// optional context action chip (e.g. "Open", "Call", "Track").
Rectangle {
    id: toast
    property int timeout: 4000
    property int actionTimeout: 6500
    // A long message stays longer: this much for each character over 60. One
    // of Chinese, Japanese or Korean says about as much as two others.
    readonly property int msPerCharacter: 50
    function readingTime(message) {
        return Math.max(0, message.length * (Theme.cjk ? 2 : 1) - 60) * msPerCharacter
    }
    property string actionText: ""
    signal actionTriggered()

    // A plain message that comes while one with something to press shows
    // waits for it: the newest, as older ones have been overtaken.
    property string next

    function show(message) { showWithAction(message, "") }

    function showWithAction(message, actionLabel) {
        if (shown && hasAction && !actionLabel) {
            next = message
            return
        }
        label.text = message
        actionText = actionLabel || ""
        shown = true
        timer.interval = (hasAction ? toast.actionTimeout : toast.timeout) + readingTime(message)
        timer.restart()
        if (typeof toast.Accessible.announce === "function")
            toast.Accessible.announce(hasAction ? message + " " + actionText : message)
    }

    onShownChanged: {
        if (shown || next.length === 0)
            return
        const waiting = next
        next = ""
        // A frame later: this one is on its way out.
        Qt.callLater(() => toast.show(waiting))
    }

    property bool shown: false
    visible: opacity > 0
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.bottom: parent.bottom
    anchors.bottomMargin: rise.value
    MotionSpring {
        id: rise
        target: toast.shown || Theme.reduceMotion ? 24 : -toast.height
        feel: Theme.springMove
        restDistance: 0.1
        restSpeed: 5
        enabled: !Theme.reduceMotion
    }
    // One picture on its way: its text would tick from pixel to pixel.
    layer.enabled: rise.running
    layer.smooth: true
    opacity: shown ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    z: 200

    readonly property bool hasAction: actionText.length > 0
    width: Math.min(contentRow.implicitWidth + (hasAction ? 28 : 40), parent.width - 48)
    height: Math.max(44, label.linesHeight + 22)
    // More than one line isn't a pill any more.
    radius: Math.min(22, Theme.pill(height))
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
            objectName: "toastText"
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, toast.parent.width - (toast.hasAction ? actionChip.width + 100 : 88))
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 3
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

            HoverHandler { id: chipHover; cursorShape: Theme.controlCursor }
            TapHandler { onTapped: actionChip.trigger() }
        }
    }

    // Stays while the pointer is on it or the keyboard on its action, so
    // that can be reached.
    HoverHandler { id: over }
    readonly property bool inUse: over.hovered || actionChip.activeFocus
    onInUseChanged: if (inUse) timer.stop(); else if (shown) timer.restart()
    Timer { id: timer; interval: toast.timeout; onTriggered: if (!toast.inUse) toast.shown = false }
}

