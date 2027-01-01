// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// The Island's compact pill content (340x40): the left slot, the title and
// the media controls. IslandWindow places it inside the pill.
Item {
    id: compactView
    required property Window islandWin

    property alias compactTitleClip: compactTitleClip
    property alias compactMediaControls: compactMediaControls
    objectName: "compactView"
    anchors.fill: parent
    anchors.leftMargin: islandWin.small ? 4 : 8
    anchors.rightMargin: islandWin.small ? 8 : 10
    visible: !islandWin.expanded || opacity > 0.01
    enabled: !islandWin.expanded
    opacity: islandWin.expanded ? 0.0 : 1.0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 140 } }

    // Left slot: Album Art / Progress Ring / Call Pulse / Brand Badge
    Item {
        id: compactLeftSlot
        objectName: "compactLeftSlot"
        width: islandWin.small ? 22 : 28
        height: width
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter

        // 1. Media album art squircle (round in small pill to stay concentric with its cap)
        Rectangle {
            anchors.fill: parent
            radius: islandWin.small ? Math.round(width / 2) : 8
            visible: islandWin.mode === "media"
            color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.24)
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: islandWin.small ? 13 : 16
                visible: !(islandWin.mediaArt.length > 0 && compactArtImg.status === Image.Ready)
                name: Icons.music
                color: islandWin.accent
            }
            RoundedImage {
                id: compactArtImg
                anchors.fill: parent
                radius: parent.radius
                source: islandWin.mode === "media" ? islandWin.mediaArt : ""
                sourceSize: Qt.size(64, 64)
            }
        }

        // 2. Live file transfer circular progress ring
        Item {
            anchors.fill: parent
            visible: islandWin.mode === "transfer"

            Shape {
                anchors.fill: parent
                preferredRendererType: Shape.CurveRenderer

                ShapePath {
                    strokeColor: islandWin.wash(0.16)
                    fillColor: "transparent"
                    strokeWidth: islandWin.small ? 2.2 : 2.6
                    capStyle: ShapePath.RoundCap
                    PathAngleArc {
                        centerX: compactLeftSlot.width / 2; centerY: compactLeftSlot.height / 2
                        radiusX: compactLeftSlot.width / 2 - 2.5; radiusY: compactLeftSlot.height / 2 - 2.5
                        startAngle: 0; sweepAngle: 360
                    }
                }
                ShapePath {
                    strokeColor: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                    fillColor: "transparent"
                    strokeWidth: islandWin.small ? 2.2 : 2.6
                    capStyle: ShapePath.RoundCap
                    PathAngleArc {
                        centerX: compactLeftSlot.width / 2; centerY: compactLeftSlot.height / 2
                        radiusX: compactLeftSlot.width / 2 - 2.5; radiusY: compactLeftSlot.height / 2 - 2.5
                        startAngle: -90
                        sweepAngle: 360 * (islandWin.transferJustFinished ? 1.0 : Math.max(0.06, islandWin.activeTransferProgress))
                    }
                }
            }

            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: islandWin.small ? 12 : 16
                name: !islandWin.transferJustFinished ? Icons.send
                    : (islandWin.transferFailed ? Icons.close : Icons.check)
                color: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.ink
            }
        }

        // A program's status: its icon, and its value as a ring
        IslandStatusMark {
            anchors.fill: parent
            visible: islandWin.mode === "status"
            islandWin: compactView.islandWin
            stroke: islandWin.small ? 2.2 : 2.6
            iconSize: islandWin.small ? 11 : 14
        }

        // 3. Call / Notification / Waiting / Ready badge
        Rectangle {
            anchors.fill: parent
            radius: Math.round(width / 2)
            visible: islandWin.mode === "call" || islandWin.mode === "notification" || islandWin.mode === "waiting" || islandWin.mode === "ready"
            color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.22)
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                visible: !(islandWin.mode === "notification" && appIcon14.status === Image.Ready)
                    && !(islandWin.mode === "call" && callPhoto14.status === Image.Ready)
                size: islandWin.small ? 13 : 16
                name: islandWin.mode === "call"
                    ? Icons.call
                    : (islandWin.mode === "notification"
                        ? Icons.bell
                        : (islandWin.mode === "waiting" ? Icons.send : Icons.phone))
                filled: islandWin.mode === "call"
                color: islandWin.accent
            }
            RoundedImage {
                id: callPhoto14
                anchors.fill: parent
                radius: parent.radius
                visible: islandWin.mode === "call" && status === Image.Ready
                source: islandWin.mode === "call" ? (PhoneCall.callerPhoto || "") : ""
                sourceSize: Qt.size(96, 96)
            }
            RoundedImage {
                id: appIcon14
                anchors.fill: parent
                radius: parent.radius
                visible: islandWin.mode === "notification" && status === Image.Ready
                source: islandWin.mode === "notification" ? NotificationList.latestIcon : ""
                sourceSize: Qt.size(96, 96)
            }
        }
    }

    // Right slot: Equalizer + inline quick transport controls (or % badge)
    Row {
        id: compactMediaControls
        anchors.right: parent.right
        // Media controls keep their order in a right-to-left language.
        layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
        anchors.verticalCenter: parent.verticalCenter
        spacing: 4

        // A call in progress: where its sound is, the microphone, and how long.
        Row {
            id: compactCallStatus
            anchors.verticalCenter: parent.verticalCenter
            spacing: 6
            visible: islandWin.mode === "call" && !PhoneCall.ringing
            Accessible.role: Accessible.StaticText
            Accessible.name: islandWin.secondaryLabel
            Icon {
                grade: islandWin.iconGrade
                anchors.verticalCenter: parent.verticalCenter
                size: 16
                name: PhoneCall.callAudio ? Icons.desktop : Icons.phone
                filled: PhoneCall.callAudio
                color: PhoneCall.callAudio ? islandWin.accent : islandWin.wash(0.7)
            }
            Icon {
                grade: islandWin.iconGrade
                visible: PhoneCall.controls
                anchors.verticalCenter: parent.verticalCenter
                size: 16
                name: PhoneCall.muted ? Icons.micOff : Icons.mic
                filled: PhoneCall.muted
                color: PhoneCall.muted ? islandWin.danger : islandWin.wash(0.7)
            }
            Txt {
                visible: text.length > 0
                anchors.verticalCenter: parent.verticalCenter
                role: "label"
                size: 12
                color: PhoneCall.held ? "#FBBF24" : islandWin.wash(0.85)
                text: islandWin.callClock
            }
        }

        // Animated 3-bar equalizer in media mode
        Row {
            anchors.verticalCenter: parent.verticalCenter
            spacing: 1.8
            height: 12
            visible: islandWin.mode === "media"
            Repeater {
                model: 3
                delegate: Rectangle {
                    id: cEqBar
                    required property int index
                    width: 2.2
                    radius: 1.1
                    anchors.bottom: parent.bottom
                    color: islandWin.accent
                    // Held where it was while the clock rests (the pill opening).
                    height: islandWin.mediaPlaying && !Theme.reduceMotion
                        ? islandWin.eqHeight(cEqBar.index, islandWin.eqTime)
                        : (islandWin.mediaPlaying ? 8 : 3)
                }
            }
        }

        // Quick Play/Pause button right in the compact pill
        Rectangle {
            objectName: "compactMediaPlayPauseButton"
            visible: islandWin.mode === "media" && !islandWin.small
            width: 28; height: 28
            radius: 14
            anchors.verticalCenter: parent.verticalCenter
            color: cPlayHover.hovered ? islandWin.wash(0.18) : islandWin.wash(0.08)
            Accessible.role: Accessible.Button
            Accessible.name: islandWin.mediaPlaying ? qsTranslate("IslandWindow", "Pause") : qsTranslate("IslandWindow", "Play")
            Accessible.onPressAction: {
                if (visible && !islandWin.expanded) {
                    MediaList.command(
                        islandWin.mediaDeviceId,
                        islandWin.mediaPlayerId,
                        islandWin.mediaPlaying ? "pause" : "play",
                        0
                    )
                }
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconXs
                name: islandWin.mediaPlaying ? Icons.pause : Icons.play
                filled: true
                color: islandWin.ink
            }
            HoverHandler { id: cPlayHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                onTapped: MediaList.command(
                    islandWin.mediaDeviceId,
                    islandWin.mediaPlayerId,
                    islandWin.mediaPlaying ? "pause" : "play",
                    0
                )
            }
        }

        // Quick Next Track button right in the compact pill
        Rectangle {
            objectName: "compactMediaNextButton"
            visible: islandWin.mode === "media" && islandWin.mediaCanNext && !islandWin.small
            width: 28; height: 28
            radius: 14
            anchors.verticalCenter: parent.verticalCenter
            color: cNextHover.hovered ? islandWin.wash(0.18) : "transparent"
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Next track")
            Accessible.onPressAction: {
                if (visible && !islandWin.expanded)
                    MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconXs
                name: Icons.skipNext
                filled: true
                color: islandWin.wash(0.85)
            }
            HoverHandler { id: cNextHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
            }
        }

        // Transfer percentage pill
        Txt {
            visible: islandWin.mode === "transfer" && !islandWin.transferJustFinished
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            size: 11
            weight: Font.Bold
            color: islandWin.accent
            text: Format.percent(Math.round(islandWin.activeTransferProgress * 100))
        }

        // A program's value. In the small pill the ring says it.
        Txt {
            objectName: "compactStatusValue"
            visible: islandWin.mode === "status" && !islandWin.small && islandWin.status.value !== null
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            size: 11
            weight: Font.Bold
            color: islandWin.accent
            text: visible ? Format.percent(islandWin.status.value) : ""
        }
    }

    // Center slot: Scrolling / crisp title + subtle artist/subtitle
    Item {
        id: compactTitleClip
        objectName: "compactTitleClip"
        anchors.left: compactLeftSlot.right
        anchors.leftMargin: islandWin.small ? 6 : 9
        anchors.right: compactMediaControls.left
        anchors.rightMargin: islandWin.small ? 6 : 8
        anchors.verticalCenter: parent.verticalCenter
        height: 24
        clip: true
        // In the small pill, keep a calm single-line label whenever there's room
        // (active calls use the space for their audio/mic/time status instead).
        opacity: !islandWin.small || width >= 24 ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }

        readonly property bool shouldMarquee: compactTitleMetrics.width > compactTitleClip.width
            && islandWin.visible && !islandWin.expanded && !islandWin.small
            && compactTitleClip.visible && !Theme.reduceMotion
            // A program's name stays in view while it says something.
            && islandWin.mode !== "status"
        // A long title goes past twice, then rests with its end cut off.
        property bool scrolled: false

        TextMetrics {
            id: compactTitleMetrics
            font: compactTitleTxt.font
            text: islandWin.small
                ? islandWin.primaryLabel
                : islandWin.primaryLabel + (islandWin.mediaArtist.length > 0 && islandWin.mode === "media" ? "  ·  " + islandWin.mediaArtist : "")
        }

        Txt {
            id: compactTitleTxt
            objectName: "compactTitleTxt"
            anchors.verticalCenter: parent.verticalCenter
            width: compactTitleClip.shouldMarquee && !compactTitleClip.scrolled ? compactTitleMetrics.width
                : islandWin.mode === "status" ? Math.min(Math.ceil(compactTitleMetrics.width) + 2, compactTitleClip.width) : compactTitleClip.width
            role: "label"
            verbatim: true
            size: islandWin.small ? 11 : 12
            weight: Font.DemiBold
            color: islandWin.ink
            elide: compactTitleClip.shouldMarquee && !compactTitleClip.scrolled ? Text.ElideNone : Text.ElideRight
            text: compactTitleMetrics.text

            property real travel: 0
            x: LayoutMirroring.enabled ? compactTitleClip.width - width + travel : -travel
            SequentialAnimation on travel {
                id: marquee
                running: compactTitleClip.shouldMarquee && !compactTitleClip.scrolled
                onRunningChanged: if (!running) compactTitleTxt.travel = 0
                onFinished: compactTitleClip.scrolled = true
                loops: 2
                PauseAnimation { duration: 1200 }
                NumberAnimation {
                    from: 0
                    to: Math.max(0, compactTitleMetrics.width - compactTitleClip.width + 12)
                    duration: Math.max(1800, (compactTitleMetrics.width - compactTitleClip.width) * 28)
                    easing.type: Easing.InOutSine
                }
                PauseAnimation { duration: 900 }
                NumberAnimation {
                    to: 0
                    duration: 900
                    easing.type: Easing.OutCubic
                }
            }
            onTextChanged: {
                travel = 0
                compactTitleClip.scrolled = false
                if (marquee.running)
                    marquee.restart()
            }
        }

        // What the program named before it says.
        Txt {
            objectName: "compactStatusText"
            visible: islandWin.mode === "status" && !islandWin.small && width > 24
            anchors { left: compactTitleTxt.right; leftMargin: 8; right: parent.right; verticalCenter: parent.verticalCenter }
            role: "label"
            verbatim: true
            size: 12
            weight: Font.Normal
            color: islandWin.wash(0.75)
            text: islandWin.mode === "status" ? islandWin.status.text : ""
        }
    }
}
