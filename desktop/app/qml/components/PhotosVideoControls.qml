// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The bar over a video playing in Photos: play, the time bar, sound and full
// screen. Time runs left to right in every language, and so do the arrow keys.
Item {
    id: bar
    property bool fullscreen: false
    signal fullscreenToggled

    readonly property bool ended: VideoPlayer.phase === "ended"
    readonly property bool playing: VideoPlayer.phase === "playing" || VideoPlayer.phase === "waiting"
        || VideoPlayer.phase === "opening"
    // A pointer or the keyboard is on something here: the bar stays.
    readonly property bool inUse: hover.hovered || place.dragging || Theme.focusVisible(timeBar)
        || Theme.focusVisible(playButton) || Theme.focusVisible(muteButton)
        || Theme.focusVisible(volumeSlider) || Theme.focusVisible(sizeButton)

    // Where the time bar is put holds until the video is there.
    readonly property HeldValue place: HeldValue {
        actual: VideoPlayer.position
        tolerance: 750
    }
    readonly property real duration: VideoPlayer.duration
    readonly property real shown: Math.max(0, Math.min(duration, place.shown))

    function seekBy(ms) {
        const to = Math.max(0, Math.min(duration, shown + ms))
        place.set(to)
        VideoPlayer.seek(to)
    }

    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    implicitWidth: 640
    implicitHeight: 52

    HoverHandler { id: hover }
    // Clicks between the buttons don't reach the picture.
    MouseArea { anchors.fill: parent }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: Theme.surfaceContainerHigh
        border.width: Theme.graphite ? 1 : 0
        border.color: Theme.outlineVariant
    }

    IconButton {
        id: playButton
        objectName: "videoPlay"
        anchors.left: parent.left
        anchors.leftMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        iconPath: bar.playing ? Icons.pause : Icons.play
        iconFilled: true
        iconOpticalX: bar.playing ? 0 : 1
        label: bar.playing ? qsTranslate("NowPlaying", "Pause") : qsTranslate("NowPlaying", "Play")
        onClicked: VideoPlayer.toggle()
    }

    Txt {
        id: elapsed
        objectName: "videoElapsed"
        anchors.left: playButton.right
        anchors.leftMargin: 6
        anchors.verticalCenter: parent.verticalCenter
        role: "caption"
        text: Format.clock(bar.shown / 1000)
    }

    Item {
        id: timeBar
        objectName: "videoTimeBar"
        anchors.left: elapsed.right
        anchors.leftMargin: 12
        anchors.right: total.left
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        height: 20
        activeFocusOnTab: bar.duration > 0
        readonly property real fraction: bar.duration > 0 ? bar.shown / bar.duration : 0
        readonly property bool lively: seek.containsMouse || seek.pressed || Theme.focusVisible(timeBar)

        Accessible.role: Accessible.Slider
        Accessible.name: qsTranslate("NowPlaying", "Playback position")
        Accessible.description: Format.clock(bar.shown / 1000)
        Accessible.onIncreaseAction: bar.seekBy(5000)
        Accessible.onDecreaseAction: bar.seekBy(-5000)

        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: timeBar.lively ? 7 : 5
            radius: height / 2
            color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.2 : 0.14)
            Behavior on height {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }
            Rectangle {
                width: parent.width * timeBar.fraction
                height: parent.height
                radius: parent.radius
                color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            }
        }
        Rectangle {
            x: Math.max(0, Math.min(timeBar.width - width, timeBar.width * timeBar.fraction - width / 2))
            anchors.verticalCenter: parent.verticalCenter
            width: 14; height: 14; radius: 7
            color: Theme.graphite ? Theme.surfaceContent : Theme.primary
            scale: timeBar.lively ? 1 : 0
            Behavior on scale {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: Theme.radiusXs + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(timeBar)
        }
        MouseArea {
            id: seek
            objectName: "videoSeek"
            anchors.fill: parent
            anchors.margins: -4
            enabled: bar.duration > 0
            hoverEnabled: true
            cursorShape: Theme.controlCursor
            function at(x) { return Math.max(0, Math.min(1, (x - 4) / timeBar.width)) * bar.duration }
            onPressed: (mouse) => bar.place.drag(at(mouse.x))
            onPositionChanged: (mouse) => { if (pressed) bar.place.drag(at(mouse.x)) }
            onReleased: (mouse) => {
                bar.place.set(at(mouse.x))
                VideoPlayer.seek(at(mouse.x))
            }
            onCanceled: bar.place.drop()
        }
    }

    Txt {
        id: total
        anchors.right: muteButton.left
        anchors.rightMargin: 6
        anchors.verticalCenter: parent.verticalCenter
        role: "caption"
        muted: true
        text: Format.clock(bar.duration / 1000)
    }

    IconButton {
        id: muteButton
        objectName: "videoMute"
        anchors.right: volumeSlider.visible ? volumeSlider.left : sizeButton.left
        anchors.rightMargin: 2
        anchors.verticalCenter: parent.verticalCenter
        enabled: VideoPlayer.hasSound
        readonly property bool silent: VideoPlayer.muted || VideoPlayer.volume <= 0
        iconPath: silent ? Icons.soundOff : VideoPlayer.volume < 0.5 ? Icons.volumeDown : Icons.volumeUp
        label: silent ? qsTranslate("NowPlaying", "Unmute") : qsTranslate("NowPlaying", "Mute")
        onClicked: {
            if (silent && VideoPlayer.volume <= 0)
                VideoPlayer.changeVolume(0.5)
            else
                VideoPlayer.mute(!VideoPlayer.muted)
        }
    }

    ValueSlider {
        id: volumeSlider
        objectName: "videoVolume"
        anchors.right: sizeButton.left
        anchors.rightMargin: 10
        anchors.verticalCenter: parent.verticalCenter
        width: 88
        visible: bar.width >= 480
        enabled: VideoPlayer.hasSound
        value: VideoPlayer.muted ? 0 : Math.round(VideoPlayer.volume * 100)
        label: qsTranslate("NowPlaying", "Volume")
        valueText: value + "%"
        onMoved: (value) => VideoPlayer.changeVolume(value / 100)
        // Its own arrow keys, not the video's.
        Keys.onShortcutOverride: (event) => event.accepted = event.key === Qt.Key_Left || event.key === Qt.Key_Right
    }

    IconButton {
        id: sizeButton
        objectName: "videoFullscreen"
        anchors.right: parent.right
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        iconPath: Icons.resize
        label: bar.fullscreen ? qsTranslate("MirrorWindow", "Exit fullscreen (F11)")
                              : qsTranslate("MirrorWindow", "Enter fullscreen (F11)")
        onClicked: bar.fullscreenToggled()
    }
}
