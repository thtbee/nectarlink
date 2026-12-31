// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's larger controls: the transport row, and the volume and speaker rows.
Column {
    required property Item card

    property alias volMouse: volMouse
    objectName: "expandedMediaControls"
    width: parent.width
    spacing: 8
    visible: card.showExpandedControls
    Glides {}

    Row {
        objectName: "expandedTransportRow"
        // Media controls keep their order in a right-to-left language.
        layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: 10

        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            objectName: "rewindButton"
            iconPath: Icons.rewind10
            label: qsTranslate("NowPlaying", "Rewind %1 seconds").arg(Preferences.skipSeconds)
            enabled: card.canSeek && card.duration > 0
            onClicked: card.skipBy(-Preferences.skipSeconds * 1000)
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            iconPath: Icons.skipPrevious
            label: qsTranslate("NowPlaying", "Previous")
            enabled: card.canPrevious
            onClicked: card.send("previous")
        }
        IconButton {
            id: playPause
            anchors.verticalCenter: parent.verticalCenter
            width: 40; height: 40
            iconSize: Theme.iconLg
            iconFilled: true
            iconOpticalX: card.playing ? 0 : 1
            tonal: true
            iconPath: card.playing ? Icons.pause : Icons.play
            label: card.playing ? qsTranslate("NowPlaying", "Pause") : qsTranslate("NowPlaying", "Play")
            enabled: card.playing ? card.canPause : card.canPlay
            onClicked: card.send(card.playing ? "pause" : "play")
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            iconPath: Icons.skipNext
            label: qsTranslate("NowPlaying", "Next")
            enabled: card.canNext
            onClicked: card.send("next")
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            width: 36; height: 36
            iconSize: Theme.iconMd
            iconFilled: true
            objectName: "forwardButton"
            iconPath: Icons.forward10
            label: qsTranslate("NowPlaying", "Forward %1 seconds").arg(Preferences.skipSeconds)
            enabled: card.canSeek && card.duration > 0
            onClicked: card.skipBy(Preferences.skipSeconds * 1000)
        }
    }

    Row {
        objectName: "volumeSteps"
        visible: card.volumeSteps
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: 10
        IconButton {
            objectName: "volumeDown"
            anchors.verticalCenter: parent.verticalCenter
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconPath: Icons.volumeDown
            label: qsTranslate("NowPlaying", "Softer")
            onClicked: card.send("volume_down")
        }
        IconButton {
            objectName: "volumeUp"
            anchors.verticalCenter: parent.verticalCenter
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconPath: Icons.volumeUp
            label: qsTranslate("NowPlaying", "Louder")
            onClicked: card.send("volume_up")
        }
    }

    // Inline Volume slider + Phone Speaker audio routing pill
    Item {
        objectName: "mediaVolumeRow"
        visible: card.showVolumeBar
        width: parent.width
        height: 32

        IconButton {
            id: muteBtn
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            width: 32; height: 32
            iconSize: Theme.iconMd
            iconFilled: card.currentMuted
            iconPath: card.currentMuted ? Icons.soundOff : Icons.speaker
            label: card.currentMuted ? qsTranslate("NowPlaying", "Unmute") : qsTranslate("NowPlaying", "Mute")
            onClicked: card.send("mute", card.currentVolume)
        }

        Item {
            id: volBar
            anchors.left: muteBtn.right
            anchors.leftMargin: 6
            anchors.right: speakerRoutePill.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            height: 16
            activeFocusOnTab: true
            Accessible.role: Accessible.Slider
            Accessible.name: qsTranslate("NowPlaying", "Volume")
            Accessible.description: qsTranslate("HomePage", "%1%").arg(card.currentVolume)
            Accessible.onIncreaseAction: card.setVolume(card.currentVolume + 5)
            Accessible.onDecreaseAction: card.setVolume(card.currentVolume - 5)
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Left || event.key === Qt.Key_Down) {
                    card.setVolume(card.currentVolume - 5)
                    event.accepted = true
                } else if (event.key === Qt.Key_Right || event.key === Qt.Key_Up) {
                    card.setVolume(card.currentVolume + 5)
                    event.accepted = true
                }
            }
            readonly property real volFraction: card.currentMuted ? 0 : Math.max(0, Math.min(1, card.currentVolume / 100))

            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: volMouse.containsMouse || volMouse.pressed || Theme.focusVisible(volBar) ? 6 : 4
                radius: height / 2
                color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.16 : 0.12)
                Behavior on height { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }

                Rectangle {
                    width: parent.width * volBar.volFraction
                    height: parent.height
                    radius: parent.radius
                    color: Theme.primary
                }
            }

            Rectangle {
                anchors.fill: parent
                anchors.margins: -3
                radius: Theme.radiusXs + 3
                color: "transparent"
                border.width: 2
                border.color: Theme.primary
                visible: Theme.focusVisible(volBar)
            }

            // Heard while dragging, ten times a second.
            Timer {
                id: volSend
                interval: 100
                onTriggered: if (card.volume.dragging) card.send("volume", card.currentVolume)
            }

            MouseArea {
                id: volMouse
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Theme.controlCursor
                function levelAt(x) { return Math.round(Math.max(0, Math.min(1, x / volBar.width)) * 100) }
                onPressed: (mouse) => {
                    card.volume.drag(levelAt(mouse.x))
                    if (!volSend.running) volSend.start()
                }
                onPositionChanged: (mouse) => {
                    if (!pressed)
                        return
                    card.volume.drag(levelAt(mouse.x))
                    if (!volSend.running) volSend.start()
                }
                onReleased: (mouse) => {
                    volSend.stop()
                    card.setVolume(levelAt(mouse.x))
                }
                onCanceled: {
                    volSend.stop()
                    card.volume.drop()
                }
            }
        }

        Rectangle {
            id: speakerRoutePill
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            height: 22
            width: speakerRouteRow.implicitWidth + 12
            radius: 11
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: Preferences.streamPcAudioToPhone ? qsTranslate("NowPlaying", "Phone speaker") : qsTranslate("NowPlaying", "PC speaker")
            Accessible.checkable: true
            Accessible.checked: Preferences.streamPcAudioToPhone
            Accessible.onPressAction: Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone
            Keys.onPressed: (event) => {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                    Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone
                    event.accepted = true
                }
            }
            color: Preferences.streamPcAudioToPhone
                ? Theme.secondaryContainer
                : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.10 : 0.07)
            border.width: Theme.focusVisible(speakerRoutePill) ? 2 : (Preferences.streamPcAudioToPhone ? 1 : 0)
            border.color: Theme.primary

            Row {
                id: speakerRouteRow
                anchors.centerIn: parent
                spacing: 4
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 16
                    name: Preferences.streamPcAudioToPhone ? Icons.phone : Icons.speaker
                    color: Preferences.streamPcAudioToPhone ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    size: 10
                    weight: 600
                    color: Preferences.streamPcAudioToPhone ? Theme.secondaryContainerContent : Theme.surfaceContentVariant
                    text: Preferences.streamPcAudioToPhone ? qsTranslate("NowPlaying", "Phone speaker") : qsTranslate("NowPlaying", "PC speaker")
                }
            }
            HoverHandler { cursorShape: Theme.controlCursor }
            TapHandler { onTapped: Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone }
        }
    }
}
