// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Asked once, ever: whether Enter should send, the first time it left the text
// beside an app's Send button. It never takes the keyboard, so typing goes on
// to the phone, and it's at the top, off the text box.
Rectangle {
    id: question
    required property Window win
    required property Item video
    // Room for a toolbar laid over the picture's top edge.
    property real topRoom: 0
    property bool open: false

    // The phone says so a moment after the Enter. One pressed with Shift or
    // Ctrl was meant as a new line, and one typed elsewhere isn't this window's.
    property double enterAt: 0
    readonly property int answersWithin: 5000
    function entered(modifiers) {
        enterAt = modifiers & (Qt.ShiftModifier | Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier) ? 0 : Date.now()
    }
    function ask() {
        if (Preferences.enterSends || Preferences.enterSendsAsked || win.phase !== "showing"
                || Date.now() - enterAt > answersWithin)
            return
        // Now, so a window closed with it open counts as a dismissal.
        Preferences.enterSendsAsked = true
        open = true
    }
    function close() {
        open = false
        video.forceActiveFocus()
    }

    objectName: "mirrorEnterQuestion"
    readonly property bool wanted: open && win.phase === "showing" && !win.editingKeys
    visible: wanted || opacity > 0
    enabled: wanted
    opacity: wanted ? 1 : 0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    z: 30
    x: video.x + (video.width - width) / 2
    y: video.y + 12 + topRoom
    width: Math.min(video.width - 24, 360)
    height: column.implicitHeight + 28
    radius: Theme.radiusMd
    color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
    border.width: 1
    border.color: Qt.rgba(1, 1, 1, 0.12)
    Accessible.role: Accessible.AlertMessage
    Accessible.name: title.text + " " + where.text

    Connections {
        target: Mirror
        function onEnterBySend(key) {
            if (key === question.win.mirrorKey)
                question.ask()
        }
    }
    // Clicks and scrolls on the card aren't for the phone behind it.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onWheel: (wheel) => wheel.accepted = true
    }
    Column {
        id: column
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 14
        spacing: 10
        Item {
            width: parent.width
            height: Math.max(title.implicitHeight, 28)
            Txt {
                id: title
                anchors.left: parent.left
                anchors.right: hide.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                wrapMode: Text.WordWrap
                role: "title"
                color: "white"
                text: qsTranslate("MirrorWindow", "Should Enter send messages?")
            }
            IconButton {
                id: hide
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                width: 28
                height: 28
                iconSize: Theme.iconXs
                iconPath: Icons.close
                iconColor: "white"
                label: qsTranslate("MirrorWindow", "Hide")
                onClicked: question.close()
            }
        }
        Txt {
            id: where
            width: parent.width
            wrapMode: Text.WordWrap
            role: "bodySmall"
            color: Qt.rgba(1, 1, 1, 0.78)
            text: qsTranslate("MirrorWindow", "You can change this in Settings › Screen.")
        }
        Flow {
            width: parent.width
            spacing: 8
            Button {
                objectName: "mirrorEnterSends"
                size: "sm"
                text: qsTranslate("MirrorWindow", "Yes, send")
                onClicked: {
                    Preferences.enterSends = true
                    question.close()
                }
            }
            Button {
                objectName: "mirrorEnterNewLine"
                size: "sm"
                variant: "tonal"
                text: qsTranslate("MirrorWindow", "No, new line")
                onClicked: question.close()
            }
        }
    }
}
