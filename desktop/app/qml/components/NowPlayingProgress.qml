// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's seek bar and its times.
Column {
    id: progressRow
    required property Item card

    property alias seek: seek
    readonly property bool shown: card.duration > 0
    // The seek bar and its times run left to right in every language.
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    width: parent.width
    height: bar.height + spacing + timeRow.height
    spacing: 2

    Item {
        id: bar
        visible: progressRow.shown
        width: parent.width
        height: card.showExpandedControls ? 16 : 13
        activeFocusOnTab: card.canSeek || activeFocus
        Accessible.role: Accessible.Slider
        Accessible.name: qsTranslate("NowPlaying", "Playback position")
        Accessible.description: Format.clock(card.shownSeconds)
        Accessible.onIncreaseAction: card.skipBy(5000)
        Accessible.onDecreaseAction: card.skipBy(-5000)
        Keys.onPressed: (event) => {
            if (!card.canSeek || card.duration <= 0) return
            if (event.key === Qt.Key_Left) {
                card.skipBy(-5000)
                event.accepted = true
            } else if (event.key === Qt.Key_Right) {
                card.skipBy(5000)
                event.accepted = true
            }
        }
        readonly property real fraction: card.duration > 0 ? Math.max(0, Math.min(1, card.shown / card.duration)) : 0
        readonly property bool activeHover: card.canSeek && (seek.containsMouse || seek.pressed || Theme.focusVisible(bar))

        Rectangle {
            id: track
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: bar.activeHover ? 7 : 4.5
            radius: height / 2
            color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.16 : 0.12)
            Behavior on height {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }

            Rectangle {
                id: progressFill
                width: Math.max(parent.height, parent.width * bar.fraction)
                visible: bar.fraction > 0
                height: parent.height
                radius: parent.radius
                color: Theme.primary
            }
        }

        Rectangle {
            id: seekThumb
            visible: card.canSeek
            scale: bar.activeHover ? (seek.pressed ? 1.22 : 1.0) : (card.playing ? 0.65 : 0.0)
            opacity: bar.activeHover ? 1.0 : (card.playing ? 0.85 : 0.0)
            x: Math.max(0, Math.min(bar.width - width, (bar.width * bar.fraction) - width / 2))
            anchors.verticalCenter: parent.verticalCenter
            width: 12; height: 12; radius: 6
            color: Theme.primary
            border.width: 2
            border.color: Theme.surface
            Behavior on scale {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
            }
            Behavior on opacity {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 120 }
            }
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            radius: Theme.radiusXs + 3
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(bar)
        }

        MouseArea {
            id: seek
            anchors.fill: parent
            anchors.margins: -4
            enabled: card.canSeek
            hoverEnabled: true
            cursorShape: card.canSeek ? Theme.controlCursor : Qt.ArrowCursor
            function at(x) { return Math.max(0, Math.min(1, (x - 4) / bar.width)) * card.duration }
            onPressed: (mouse) => card.seekPlace.drag(at(mouse.x))
            onPositionChanged: (mouse) => { if (pressed) card.seekPlace.drag(at(mouse.x)) }
            onReleased: (mouse) => {
                const target = Math.round(at(mouse.x))
                card.seekPlace.set(target)
                card.send("seek", target)
            }
            onCanceled: card.seekPlace.drop()
        }
    }

    Item {
        id: timeRow
        visible: progressRow.shown
        width: parent.width
        height: elapsedText.height
        Txt { id: elapsedText; role: "caption"; size: 10; muted: true; text: Format.clock(card.shownSeconds) }
        // Remaining, the whole length, or both (#658); a click goes to the next.
        Txt {
            id: timeText
            readonly property string mode: ["remaining", "total", "both"].indexOf(Preferences.mediaTime) >= 0
                ? Preferences.mediaTime : "remaining"
            readonly property string remaining: "-" + Format.clock(card.remainingSeconds)
            readonly property string total: Format.clock(card.duration / 1000)
            anchors.right: parent.right
            role: "caption"
            size: 10
            muted: !timeMouse.containsMouse
            text: mode === "total" ? total : mode === "both" ? remaining + " / " + total : remaining
            Accessible.role: Accessible.Button
            Accessible.name: qsTranslate("NowPlaying", "Time shown: %1. Click to switch").arg(text)
            Accessible.onPressAction: timeText.next()
            activeFocusOnTab: true
            Keys.onPressed: (event) => {
                if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
                    return
                event.accepted = true
                if (!event.isAutoRepeat)
                    timeText.next()
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: -3
                radius: Theme.radiusXs + 3
                color: "transparent"
                border.width: 2
                border.color: Theme.primary
                visible: Theme.focusVisible(timeText)
            }
            function next() {
                Preferences.mediaTime = mode === "remaining" ? "total" : mode === "total" ? "both" : "remaining"
            }
            MouseArea {
                id: timeMouse
                anchors.fill: parent
                anchors.margins: -4
                hoverEnabled: true
                cursorShape: Theme.controlCursor
                onClicked: timeText.next()
            }
        }
    }
}
