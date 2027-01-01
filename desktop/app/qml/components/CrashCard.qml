// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// After a crash: a small card in the main window (not a dialog, and never
// on a minimized start) offering to send a crash report. Once per crash per
// version; "Don't ask about crashes" turns it off for good.
Rectangle {
    id: card

    property bool eligible: false
    readonly property bool sent: Report.crashState === "sent"
    // Another program's own crash inside NectarLink: nothing to send.
    readonly property bool elsewhere: Report.crashInside !== ""

    anchors.left: parent ? parent.left : undefined
    anchors.bottom: parent ? parent.bottom : undefined
    anchors.leftMargin: 20
    anchors.bottomMargin: 20
    width: Math.min(400, parent ? parent.width - 40 : 400)
    height: content.height + 32
    radius: Theme.radiusLg
    color: Theme.surfaceContainerHigh
    border.width: 1
    border.color: Theme.outlineVariant
    readonly property bool shown: eligible && Report.crash !== ""
    visible: opacity > 0
    opacity: shown ? 1 : 0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: card.shown ? Theme.fadeNormal : Theme.leaveTime; easing.type: Easing.OutCubic } }
    // Up from the window's edge, as one picture, and back down.
    transform: Translate { y: rise.value }
    layer.enabled: rise.running
    layer.smooth: true
    layer.textureSize: Qt.size(Math.round(width * Screen.devicePixelRatio), Math.round(height * Screen.devicePixelRatio))
    MotionSpring {
        id: rise
        target: card.shown || Theme.reduceMotion ? 0 : Theme.rowTravel
        feel: Theme.springMove
        restDistance: 0.2
        restSpeed: 12
        enabled: !Theme.reduceMotion
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: title.text

    // Asked once the app is up, so a crash from the last run is found.
    onEligibleChanged: if (eligible) Report.checkCrash()

    Timer {
        // "Thanks" shows a moment, then the card goes.
        running: card.sent
        interval: 2500
        onTriggered: Report.crashDone(false)
    }

    // Holds clicks, so they don't reach the page underneath.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        onWheel: (wheel) => wheel.accepted = true
    }
    TapHandler {
        acceptedButtons: Qt.AllButtons
        gesturePolicy: TapHandler.WithinBounds
    }

    Column {
        id: content
        anchors.left: parent.left
        anchors.leftMargin: 16
        y: 16
        width: card.width - 32
        spacing: 10

        Txt {
            id: title
            width: parent.width
            role: "title"
            wrapMode: Text.WordWrap
            text: card.sent ? qsTr("Thanks, the crash report is sent") : qsTr("NectarLink closed unexpectedly")
        }
        Txt {
            width: parent.width
            visible: !card.sent
            role: "bodySmall"
            muted: true
            wrapMode: Text.WordWrap
            text: card.elsewhere
                ? qsTr("The crash was in %1, not in NectarLink. If it happens again, update %1.").arg(Report.crashInside)
                : Report.crashFixedIn !== ""
                ? qsTr("Fixed in NectarLink %1.").arg(Report.crashFixedIn)
                : Report.crashState === "failed"
                ? qsTr("The crash report couldn't be sent. Use Look first to send it another way.")
                : qsTr("A report becomes a public issue on GitHub, with where in NectarLink it crashed, your devices' versions, systems and models, their checks and how features have been doing.")
        }
        Flow {
            width: parent.width
            spacing: 8
            visible: !card.sent
            Button {
                visible: Report.crashFixedIn !== ""
                text: qsTr("Update")
                onClicked: {
                    Updater.checkForUpdates()
                    Report.crashDone(false)
                }
            }
            Button {
                visible: Report.crashFixedIn === "" && !card.elsewhere
                text: qsTr("Send")
                enabled: Report.crashState === ""
                onClicked: Report.crashSend()
            }
            Button {
                visible: Report.crashFixedIn === ""
                variant: "tonal"
                text: qsTr("Look first")
                enabled: Report.crashState !== "sending"
                onClicked: Report.crashDone(true)
            }
            Button {
                variant: "text"
                text: qsTr("Not now")
                enabled: Report.crashState !== "sending"
                onClicked: Report.crashDone(false)
            }
        }
        Txt {
            visible: !card.sent
            role: "bodySmall"
            color: Theme.primary
            text: qsTr("Don't ask about crashes")
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: Report.crashOff()
            }
            Accessible.role: Accessible.Link
            Accessible.name: text
            Accessible.onPressAction: Report.crashOff()
            activeFocusOnTab: true
            Keys.onPressed: (event) => {
                if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                    return
                event.accepted = true
                if (!event.isAutoRepeat)
                    Report.crashOff()
            }
            FocusRing {}
        }
    }
}
