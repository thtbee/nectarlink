// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import QtQuick.Window
import app.nectarlink

// The Island's expanded pill content (380x88, on hover or an incoming call).
// IslandWindow places it inside the pill.
Item {
    id: expandedView
    required property Window islandWin

    property alias expandedControlsRow: expandedControlsRow
    objectName: "expandedView"
    anchors.fill: parent
    anchors.leftMargin: 14
    anchors.rightMargin: 14
    anchors.topMargin: 12
    anchors.bottomMargin: 12
    visible: islandWin.expanded || opacity > 0.01
    enabled: islandWin.expanded
    opacity: islandWin.expanded ? 1.0 : 0.0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 160 } }

    // Left cover / artwork / progress dial (48×48px)
    Item {
        id: expLeftSlot
        width: 48
        height: 48
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter

        Rectangle {
            anchors.fill: parent
            radius: 12
            visible: islandWin.mode === "media"
            color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.24)
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: 24
                visible: !(islandWin.mediaArt.length > 0 && expArtImg.status === Image.Ready)
                name: Icons.music
                color: islandWin.accent
            }
            RoundedImage {
                id: expArtImg
                anchors.fill: parent
                radius: 12
                source: islandWin.mode === "media" ? islandWin.mediaArt : ""
                sourceSize: Qt.size(112, 112)
            }
        }

        Item {
            anchors.fill: parent
            visible: islandWin.mode === "transfer"

            Shape {
                anchors.fill: parent
                preferredRendererType: Shape.CurveRenderer
                ShapePath {
                    strokeColor: islandWin.wash(0.16)
                    fillColor: "transparent"
                    strokeWidth: 3.4
                    capStyle: ShapePath.RoundCap
                    PathAngleArc {
                        centerX: 24; centerY: 24
                        radiusX: 19; radiusY: 19
                        startAngle: 0; sweepAngle: 360
                    }
                }
                ShapePath {
                    strokeColor: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                    fillColor: "transparent"
                    strokeWidth: 3.4
                    capStyle: ShapePath.RoundCap
                    PathAngleArc {
                        centerX: 24; centerY: 24
                        radiusX: 19; radiusY: 19
                        startAngle: -90
                        sweepAngle: 360 * (islandWin.transferJustFinished ? 1.0 : Math.max(0.06, islandWin.activeTransferProgress))
                    }
                }
            }

            Txt {
                anchors.centerIn: parent
                size: 10
                weight: Font.Bold
                color: islandWin.ink
                text: islandWin.transferJustFinished
                    ? (islandWin.transferFailed ? "!" : Format.percent(100))
                    : Format.percent(Math.round(islandWin.activeTransferProgress * 100))
            }
        }

        IslandStatusMark {
            anchors.fill: parent
            visible: islandWin.mode === "status"
            islandWin: expandedView.islandWin
            stroke: 3.4
            iconSize: 20
        }

        Rectangle {
            anchors.fill: parent
            radius: 24
            visible: islandWin.mode === "call" || islandWin.mode === "notification" || islandWin.mode === "waiting" || islandWin.mode === "ready"
            color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.22)
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                visible: !(islandWin.mode === "notification" && appIcon22.status === Image.Ready)
                    && !(islandWin.mode === "call" && callPhoto22.status === Image.Ready)
                size: 24
                name: islandWin.mode === "call"
                    ? Icons.call
                    : (islandWin.mode === "notification"
                        ? Icons.bell
                        : (islandWin.mode === "waiting" ? Icons.send : Icons.phone))
                filled: islandWin.mode === "call"
                color: islandWin.accent
            }
            RoundedImage {
                id: callPhoto22
                anchors.fill: parent
                radius: 24
                visible: islandWin.mode === "call" && status === Image.Ready
                source: islandWin.mode === "call" ? (PhoneCall.callerPhoto || "") : ""
                sourceSize: Qt.size(96, 96)
            }
            RoundedImage {
                id: appIcon22
                anchors.fill: parent
                radius: 24
                visible: islandWin.mode === "notification" && status === Image.Ready
                source: islandWin.mode === "notification" ? NotificationList.latestIcon : ""
                sourceSize: Qt.size(96, 96)
            }
        }
    }

    // What a program shows, in the place of the title and subtitle
    IslandStatusDetails {
        objectName: "islandStatusDetails"
        islandWin: expandedView.islandWin
        visible: islandWin.mode === "status"
        anchors.left: expLeftSlot.right
        anchors.leftMargin: 12
        anchors.right: expandedControlsRow.left
        anchors.rightMargin: 10
        anchors.verticalCenter: parent.verticalCenter
    }

    // Center title + subtitle + thin progress bar
    Column {
        visible: islandWin.mode !== "status"
        anchors.left: expLeftSlot.right
        anchors.leftMargin: 12
        anchors.right: expandedControlsRow.left
        anchors.rightMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        spacing: 3

        Txt {
            width: parent.width
            role: "title"
            size: 13
            weight: Font.DemiBold
            color: islandWin.ink
            elide: Text.ElideRight
            text: islandWin.primaryLabel
        }

        Txt {
            width: parent.width
            role: "caption"
            size: 11
            color: islandWin.wash(0.68)
            elide: Text.ElideRight
            text: islandWin.secondaryLabel
        }

        // Sleek progress bar for media or transfer
        Rectangle {
            visible: (islandWin.mode === "media" && islandWin.mediaDuration > 0) || islandWin.mode === "transfer"
            width: parent.width
            height: 3.5
            radius: 1.75
            color: islandWin.wash(0.16)

            Rectangle {
                height: parent.height
                radius: parent.radius
                color: islandWin.mode === "transfer" && islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                width: {
                    if (islandWin.mode === "transfer")
                        return parent.width * (islandWin.transferJustFinished ? 1.0 : Math.max(0.04, islandWin.activeTransferProgress))
                    if (islandWin.mediaDuration > 0)
                        return parent.width * Math.max(0, Math.min(1, islandWin.mediaPositionNow / islandWin.mediaDuration))
                    return 0
                }
                Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
            }
        }
    }

    // Right action buttons in expanded pill
    Row {
        id: expandedControlsRow
        anchors.right: parent.right
        // Media controls keep their order in a right-to-left language.
        layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
        anchors.verticalCenter: parent.verticalCenter
        spacing: 6

        // ---- Call controls: Answer (when ringing), Mute, Speaker, Hang up ----
        Rectangle {
            objectName: "islandAnswer"
            visible: islandWin.mode === "call" && PhoneCall.ringing && PhoneCall.canEnd
            width: 40; height: 40; radius: 20
            anchors.verticalCenter: parent.verticalCenter
            color: Theme.callAccept
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Answer call")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    PhoneCall.answer()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconLg
                name: Icons.call
                filled: true
                color: Theme.callAcceptContent
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: PhoneCall.answer() }
        }

        // Silence: the ring stops here and on the phone; the call still rings for the caller.
        Rectangle {
            objectName: "islandSilence"
            visible: islandWin.mode === "call" && PhoneCall.ringing && !PhoneCall.silenced && PhoneCall.app.length === 0
            width: 36; height: 36; radius: 18
            anchors.verticalCenter: parent.verticalCenter
            color: islandWin.wash(0.12)
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Silence")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    PhoneCall.silence()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: Icons.soundOff
                color: islandWin.ink
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: PhoneCall.silence() }
        }

        Rectangle {
            objectName: "islandMute"
            visible: islandWin.mode === "call" && !PhoneCall.ringing && PhoneCall.controls
            width: 36; height: 36; radius: 18
            anchors.verticalCenter: parent.verticalCenter
            color: PhoneCall.muted ? islandWin.wash(0.26) : islandWin.wash(0.12)
            Accessible.role: Accessible.Button
            Accessible.name: PhoneCall.muted ? qsTranslate("IslandWindow", "Unmute microphone") : qsTranslate("IslandWindow", "Mute microphone")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    PhoneCall.setMute(!PhoneCall.muted)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: PhoneCall.muted ? Icons.micOff : Icons.mic
                filled: PhoneCall.muted
                color: islandWin.ink
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: PhoneCall.setMute(!PhoneCall.muted) }
        }

        // The call's sound on this PC (call.audio), lit while it's here.
        Rectangle {
            objectName: "islandCallAudio"
            visible: islandWin.mode === "call" && !PhoneCall.ringing && PhoneCall.callAudioAvailable
            width: 36; height: 36; radius: 18
            anchors.verticalCenter: parent.verticalCenter
            color: PhoneCall.callAudio ? islandWin.wash(0.26) : islandWin.wash(0.12)
            Accessible.role: Accessible.Button
            Accessible.name: PhoneCall.callAudio ? qsTranslate("IslandWindow", "Back to phone") : qsTranslate("IslandWindow", "On PC")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    PhoneCall.moveCallAudio(!PhoneCall.callAudio)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: Icons.desktop
                filled: PhoneCall.callAudio
                color: islandWin.ink
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: PhoneCall.moveCallAudio(!PhoneCall.callAudio) }
        }

        Rectangle {
            objectName: "islandEndCall"
            visible: islandWin.mode === "call" && PhoneCall.canEnd
            width: 40; height: 40; radius: 20
            anchors.verticalCenter: parent.verticalCenter
            color: Theme.callEnd
            Accessible.role: Accessible.Button
            Accessible.name: PhoneCall.ringing ? qsTranslate("IslandWindow", "Decline call") : qsTranslate("IslandWindow", "End call")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    PhoneCall.end()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconLg
                name: Icons.callEnd
                filled: true
                color: Theme.callEndContent
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: PhoneCall.end() }
        }

        // ---- Media controls: Switch source, Previous, Play/Pause, Next ----
        Rectangle {
            objectName: "islandSwitchSource"
            visible: islandWin.mode === "media" && islandWin.mediaSources > 1
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expSwitchHover.hovered ? islandWin.wash(0.20) : "transparent"
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Switch to the next player")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    islandWin.nextMediaSource()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: islandWin.mediaDeviceId === "local" ? Icons.phone : Icons.desktop
                color: islandWin.wash(0.85)
            }
            HoverHandler { id: expSwitchHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: islandWin.nextMediaSource() }
        }

        Rectangle {
            objectName: "expandedMediaPrevButton"
            visible: islandWin.mode === "media" && islandWin.mediaCanPrev
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expPrevHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.08)
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Previous track")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "previous", 0)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: Icons.skipPrevious
                filled: true
                color: islandWin.ink
            }
            HoverHandler { id: expPrevHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "previous", 0)
            }
        }

        Rectangle {
            objectName: "expandedMediaPlayPauseButton"
            visible: islandWin.mode === "media"
            width: 40; height: 40; radius: 20
            anchors.verticalCenter: parent.verticalCenter
            color: islandWin.accent
            Accessible.role: Accessible.Button
            Accessible.name: islandWin.mediaPlaying ? qsTranslate("IslandWindow", "Pause") : qsTranslate("IslandWindow", "Play")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded) {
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
                size: Theme.iconLg
                name: islandWin.mediaPlaying ? Icons.pause : Icons.play
                filled: true
                // Play's weight sits left of its box: nudge it to look centred.
                opticalX: islandWin.mediaPlaying ? 0 : 1
                color: islandWin.accentContent
            }
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler {
                onTapped: MediaList.command(
                    islandWin.mediaDeviceId,
                    islandWin.mediaPlayerId,
                    islandWin.mediaPlaying ? "pause" : "play",
                    0
                )
            }
        }

        Rectangle {
            objectName: "expandedMediaNextButton"
            visible: islandWin.mode === "media" && islandWin.mediaCanNext
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expNextHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.08)
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Next track")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: Icons.skipNext
                filled: true
                color: islandWin.ink
            }
            HoverHandler { id: expNextHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
            }
        }

        Rectangle {
            objectName: "mediaDismissButton"
            visible: islandWin.mode === "media"
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expDismissHover.hovered ? islandWin.wash(0.20) : "transparent"
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Hide media")
            Accessible.onPressAction: islandWin.dismissMedia()
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconSm
                name: Icons.close
                color: expDismissHover.hovered ? islandWin.ink : islandWin.wash(0.68)
            }
            HoverHandler { id: expDismissHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: islandWin.dismissMedia()
            }
        }

        // ---- A program's status: the next program's, and hide this one ----
        Rectangle {
            objectName: "statusNextButton"
            visible: islandWin.mode === "status" && islandWin.visibleStatuses.length > 1
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expStatusNextHover.hovered ? islandWin.wash(0.20) : "transparent"
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Show the next program")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    islandWin.nextStatus()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconMd
                name: Icons.chevronRight
                color: islandWin.wash(0.85)
            }
            HoverHandler { id: expStatusNextHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: islandWin.nextStatus()
            }
        }

        Rectangle {
            objectName: "statusHideButton"
            visible: islandWin.mode === "status"
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expStatusHideHover.hovered ? islandWin.wash(0.20) : "transparent"
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Hide")
            Accessible.onPressAction: {
                if (visible && islandWin.expanded)
                    islandWin.dismissStatus()
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconSm
                name: Icons.close
                color: expStatusHideHover.hovered ? islandWin.ink : islandWin.wash(0.68)
            }
            HoverHandler { id: expStatusHideHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: islandWin.dismissStatus()
            }
        }

        // ---- Transfer close button (hide from Island or cancel transfer) ----
        Rectangle {
            id: transferCloseButton
            objectName: "transferCloseButton"
            visible: islandWin.mode === "transfer" && !islandWin.transferJustFinished && islandWin.activeTransferId.length > 0
            width: 32; height: 32; radius: 16
            anchors.verticalCenter: parent.verticalCenter
            color: expCancelHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.10)
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("IslandWindow", "Transfer options")
            Accessible.onPressAction: {
                const pt = transferCloseButton.mapToItem(null, transferCloseButton.width / 2, transferCloseButton.height / 2)
                islandWin.openTransferCloseMenu(pt.x, pt.y)
            }
            Icon {
                grade: islandWin.iconGrade
                anchors.centerIn: parent
                size: Theme.iconSm
                name: Icons.close
                color: islandWin.ink
            }
            HoverHandler { id: expCancelHover; cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: (eventPoint) => islandWin.openTransferCloseMenu(
                    eventPoint.scenePosition.x, eventPoint.scenePosition.y)
            }
        }
    }
}
