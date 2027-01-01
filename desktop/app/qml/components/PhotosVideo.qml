// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The video VideoPlayer plays: its picture, the bar under it, and what to say
// when it waits or can't go on. In the Photos viewer and in full screen.
FocusScope {
    id: video
    property string deviceName
    property bool fullscreen: false
    signal fullscreenToggled
    // Asked to open it in the default player instead.
    signal openElsewhere

    readonly property bool failed: VideoPlayer.phase === "failed"
    readonly property bool waiting: VideoPlayer.phase === "opening" || VideoPlayer.phase === "waiting"
    readonly property bool controlsShown: !failed
        && (!idle || controls.inUse || VideoPlayer.phase === "paused" || VideoPlayer.phase === "ended")

    // Nothing moved for a while: the bar goes out of the picture.
    property bool idle: false
    property int idleAfterMs: 3000
    function wake() {
        idle = false
        idleTimer.restart()
    }
    function seekBy(ms) {
        if (failed)
            return
        controls.seekBy(ms)
        wake()
    }
    Timer {
        id: idleTimer
        interval: video.idleAfterMs
        onTriggered: video.idle = true
    }
    Component.onCompleted: wake()

    Keys.onPressed: (event) => {
        if (event.key !== Qt.Key_Space)
            return
        event.accepted = true
        if (!event.isAutoRepeat) {
            VideoPlayer.toggle()
            video.wake()
        }
    }

    // What was behind (the thumbnail) goes once there's a picture.
    Rectangle {
        anchors.fill: parent
        color: video.fullscreen ? "black" : Theme.surface
        visible: video.fullscreen || view.frameSize.width > 0
    }
    // Phones film sideways and note the turn in the file.
    VideoView {
        id: view
        objectName: "videoPicture"
        readonly property bool onItsSide: VideoPlayer.turns % 2 !== 0
        anchors.centerIn: parent
        width: onItsSide ? parent.height : parent.width
        height: onItsSide ? parent.width : parent.height
        rotation: VideoPlayer.turns * 90
        stream: VideoPlayer.stream
    }

    HoverHandler {
        property point last
        cursorShape: video.fullscreen && !video.controlsShown && !video.failed ? Qt.BlankCursor : Qt.ArrowCursor
        // Only a pointer that moves: one that lies still is told again and
        // again as the picture changes.
        onPointChanged: {
            const at = point.scenePosition
            if (Math.abs(at.x - last.x) + Math.abs(at.y - last.y) > 2) {
                last = Qt.point(at.x, at.y)
                video.wake()
            }
        }
    }
    TapHandler {
        enabled: !video.failed
        onTapped: {
            video.forceActiveFocus(Qt.MouseFocusReason)
            VideoPlayer.toggle()
            video.wake()
        }
        // The two clicks before it cancel each other out.
        onDoubleTapped: video.fullscreenToggled()
    }

    // Shown only when it takes a while, so a jump doesn't flash it.
    Item {
        objectName: "videoSpinner"
        anchors.centerIn: parent
        width: 56; height: 56
        visible: video.waiting && waitedLong
        property bool waitedLong: false
        Timer {
            interval: 300
            running: video.waiting
            onTriggered: parent.waitedLong = true
            onRunningChanged: if (!running) parent.waitedLong = false
        }
        Rectangle {
            anchors.fill: parent
            radius: 28
            color: Qt.rgba(0, 0, 0, 0.6)
        }
        Spinner {
            anchors.centerIn: parent
            width: 26; height: 26
            color: "#ffffff"
        }
    }

    Rectangle {
        objectName: "videoSlow"
        anchors.top: parent.top
        anchors.topMargin: 16
        anchors.horizontalCenter: parent.horizontalCenter
        visible: VideoPlayer.slow && !video.failed
        width: Math.min(parent.width - 48, slowText.implicitWidth + 28)
        height: slowText.implicitHeight + 16
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        Txt {
            id: slowText
            anchors.centerIn: parent
            width: Math.min(implicitWidth, parent.width - 28)
            role: "bodySmall"
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("The connection is too slow to play this video without breaks.")
        }
    }

    Rectangle {
        objectName: "videoProblem"
        anchors.centerIn: parent
        visible: video.failed
        width: Math.min(parent.width - 48, 440)
        height: problem.height + 40
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        border.width: Theme.graphite ? 1 : 0
        border.color: Theme.outlineVariant
        Accessible.role: Accessible.AlertMessage
        Accessible.name: problemText.text
        Column {
            id: problem
            anchors.centerIn: parent
            width: parent.width - 40
            spacing: 16
            Txt {
                id: problemText
                objectName: "videoProblemText"
                width: parent.width
                role: "body"
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
                text: {
                    const phone = Format.name(video.deviceName)
                    switch (VideoPlayer.problem) {
                    case "offline": return qsTr("%1 isn't connected any more.").arg(phone)
                    case "network": return qsTranslate("Errors", "That needs Wi-Fi or a cable, not just Bluetooth.")
                    case "away": return qsTr("%1 is away from this PC. Its videos play again when it's near.").arg(phone)
                    case "denied": return qsTr("%1 doesn't share its photos and files with this PC now.").arg(phone)
                    case "busy": return qsTr("%1 is busy right now. Try again in a moment.").arg(phone)
                    case "missing": return qsTr("This video isn't on the phone any more.")
                    case "changed": return qsTr("This video changed on the phone while it played.")
                    case "unread": return qsTr("%1 couldn't open this video. If it's kept in the cloud, the phone needs the internet to fetch it.").arg(phone)
                    case "card": return qsTr("The graphics card was reset while this video played.")
                    case "hevc": return qsTr("Windows needs the HEVC Video Extensions from the Microsoft Store to play this video here.")
                    case "decoder": return qsTr("This PC can't decode this video's format. Another player may.")
                    default: return qsTr("This video can't be played here. Another player may play it.")
                    }
                }
            }
            // One or the other, or neither.
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                Button {
                    objectName: "videoRetry"
                    visible: ["offline", "network", "away", "denied", "busy", "changed", "unread", "card"].indexOf(VideoPlayer.problem) >= 0
                    size: "sm"
                    text: qsTranslate("PhotosPage", "Try again")
                    onClicked: VideoPlayer.toggle()
                }
                Button {
                    objectName: "videoElsewhere"
                    visible: ["hevc", "decoder", "format"].indexOf(VideoPlayer.problem) >= 0
                    size: "sm"
                    text: qsTranslate("PhotosPage", "Open in the default player")
                    onClicked: video.openElsewhere()
                }
            }
        }
    }

    PhotosVideoControls {
        id: controls
        objectName: "videoControls"
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 20
        anchors.horizontalCenter: parent.horizontalCenter
        width: Math.min(parent.width - 48, 760)
        fullscreen: video.fullscreen
        enabled: video.controlsShown
        opacity: video.controlsShown ? 1 : 0
        visible: opacity > 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
        }
        onFullscreenToggled: video.fullscreenToggled()
    }
}
