// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Effects
import app.nectarlink

// One file transfer: direction, name, progress, speed and time left, and
// what can be done with it (cancel while it runs; open or show what arrived).
Item {
    id: item
    required property string transferId
    required property string deviceName
    required property bool incoming
    required property bool recording
    required property string title
    required property real total
    required property real done
    required property real progress
    required property real rate
    required property string status
    required property string reason
    required property string savedPath

    readonly property bool active: status === "requested" || status === "waiting" || status === "preparing" || status === "running" || status === "paused"
    readonly property bool showBar: status === "waiting" || status === "preparing" || status === "running" || status === "paused"
    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    readonly property bool motion: !Theme.reduceMotion && item.visible && item.windowShown
    // Progress as drawn. Updates arrive a few times a second; easing each one
    // over about the same time keeps the bar gliding instead of stepping.
    property real shown: status === "done" ? 1 : Math.max(0, Math.min(1, progress))
    Behavior on shown { enabled: item.motion; NumberAnimation { duration: 260 } }

    onShowBarChanged: {
        if (!showBar && motion) {
            filled.restart()
        } else {
            filled.stop()
            barSlot.open = showBar
        }
    }
    Component.onCompleted: barSlot.open = showBar

    implicitHeight: column.height + 20

    // What's coming, by its ending; a name without one is a folder.
    function kindIcon() {
        if (item.recording)
            return Icons.mic
        const dot = item.title.lastIndexOf(".")
        const ending = dot > 0 ? item.title.slice(dot + 1).toLowerCase() : ""
        if (ending.length === 0 || ending.length > 5 || ending.indexOf(" ") >= 0)
            return Icons.folder
        if (/^(jpe?g|png|gif|webp|heic|heif|avif|bmp|tiff?|dng|svg)$/.test(ending))
            return Icons.photo
        if (/^(mp4|m4v|mov|mkv|webm|avi|3gp|wmv)$/.test(ending))
            return Icons.video
        if (/^(mp3|m4a|flac|ogg|opus|wav|aac|wma)$/.test(ending))
            return Icons.music
        if (/^(zip|7z|rar|tar|gz|xz|zst|bz2)$/.test(ending))
            return Icons.archive
        return Icons.file
    }

    // Rounded so it doesn't flicker with every speed sample.
    function timeLeft() {
        if (status !== "running" || rate <= 0 || total <= done) return ""
        const seconds = (total - done) / rate
        if (seconds < 10) return qsTr("A few seconds left")
        if (seconds < 60) return qsTr("%1 s left").arg(Math.ceil(seconds / 5) * 5)
        if (seconds < 3600) return qsTr("%1 min left").arg(Math.ceil(seconds / 60))
        return qsTr("%1 h %2 min left").arg(Math.floor(seconds / 3600)).arg(Math.floor((seconds % 3600) / 60))
    }

    function detail() {
        switch (status) {
        case "requested":
            // Only LocalSend devices ask: the name is what the sender calls itself.
            return qsTr("Someone nearby called %1 wants to send this · %2. Not a paired device.")
                .arg(Format.name(item.deviceName.length > 0 ? item.deviceName : qsTr("Nearby device")))
                .arg(Format.bytes(total))
        case "waiting":
            return item.incoming ? qsTr("Paused; continues when %1 is back").arg(Format.name(item.deviceName))
                                 : qsTr("Waiting for %1").arg(Format.name(item.deviceName))
        case "preparing":
            // Every file is read once before the first byte goes.
            return qsTr("Preparing · %1 of %2").arg(Format.bytes(done)).arg(Format.bytes(total))
        case "running": {
            const left = timeLeft()
            const parts = [qsTr("%1 of %2").arg(Format.bytes(done)).arg(Format.bytes(total))]
            // Whose file it is comes first: two phones can send at once.
            if (item.deviceName.length > 0)
                parts.unshift(item.incoming ? qsTr("From %1").arg(Format.name(item.deviceName)) : qsTr("To %1").arg(Format.name(item.deviceName)))
            if (left.length > 0)
                parts.push(left)
            if (rate > 0)
                parts.push(qsTr("%1/s", "a transfer's speed, such as 12 MB/s").arg(Format.bytes(rate)))
            return parts.join(" · ")
        }
        case "paused":
            return qsTr("Paused · %1 of %2").arg(Format.bytes(done)).arg(Format.bytes(total))
        case "done":
            return item.incoming ? qsTr("From %1 · %2").arg(Format.name(item.deviceName)).arg(Format.bytes(total))
                                 : qsTr("Sent to %1 · %2").arg(Format.name(item.deviceName)).arg(Format.bytes(total))
        case "cancelled":
            return qsTr("Cancelled")
        default:
            switch (reason) {
            case "denied": return qsTr("%1 doesn't accept files from this PC").arg(Format.name(item.deviceName))
            case "unreachable": return qsTr("Couldn't reach %1").arg(Format.name(item.deviceName))
            case "noSpace": return qsTr("Not enough space on %1").arg(Format.name(item.deviceName))
            case "integrity": return qsTr("The file arrived damaged. Send it again.")
            default: return qsTr("Didn't go through")
            }
        }
    }

    Row {
        id: row
        anchors.left: parent.left
        anchors.leftMargin: 4
        y: 10
        width: parent.width - 8
        spacing: 12

        Rectangle {
            width: 32; height: 32
            radius: Theme.graphite ? Theme.radiusSm : 16
            color: Theme.graphite ? "transparent" : Theme.secondaryContainer
            border.width: Theme.graphite ? 1 : 0
            border.color: Theme.outlineVariant
            Icon {
                anchors.centerIn: parent
                size: 20
                name: item.incoming ? item.kindIcon() : Icons.send
                color: Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
            }
        }

        Column {
            id: column
            width: row.width - 32 - actions.width - row.spacing * 2
            Glides {}
            Item {
                width: parent.width
                height: titleText.height
                Txt {
                    id: titleText
                    anchors.left: parent.left
                    width: parent.width - (percent.visible ? percent.width + 8 : 0)
                    role: "title"
                    size: 14
                    text: item.title
                }
                Txt {
                    id: percent
                    anchors.right: parent.right
                    anchors.verticalCenter: titleText.verticalCenter
                    visible: item.showBar && item.total > 0
                    role: "bodySmall"
                    weight: 600
                    color: item.status === "running" ? Theme.primary : Theme.surfaceContentVariant
                    text: qsTr("%1%").arg(Math.floor(item.shown * 100))
                }
            }
            // One bar for the whole transfer. A highlight sweeps along what's
            // been sent while it moves, waiting breathes, paused holds still,
            // and when it's done the bar fills up, then folds away.
            Grow {
                id: barSlot
                width: parent.width
                Accessible.ignored: !open
                Accessible.role: Accessible.ProgressBar
                Accessible.name: item.title
                Accessible.description: percent.text
                // Seen full for a moment before it folds away.
                Timer {
                    id: filled
                    interval: 360
                    onTriggered: barSlot.open = item.showBar
                }

                Item {
                    id: bar
                    width: barSlot.width
                    height: 16
                    Rectangle {
                        id: track
                        width: parent.width
                        height: 6
                        radius: 3
                        anchors.verticalCenter: parent.verticalCenter
                        color: Theme.surfaceContainerHighest
                    }
                    // The filled part and its highlight, cut to the fill's rounded
                    // shape (a plain clip only cuts rectangles).
                    Item {
                        id: fill
                        anchors.fill: track
                        // Fills from where reading starts, highlight included.
                        transform: Scale { origin.x: fill.width / 2; xScale: fill.LayoutMirroring.enabled ? -1 : 1 }
                        readonly property real reach: item.shown <= 0 ? 0 : Math.max(track.height, track.width * item.shown)
                        readonly property real breath: breathClock.running ? 0.4 + 0.4 * breathClock.wave : 0.55
                        opacity: item.status === "waiting" ? breath : item.status === "paused" ? 0.45 : 1
                        LoopClock { id: breathClock; running: item.status === "waiting" && item.motion; period: 1800 }
                        layer.enabled: Theme.shaders && (barSlot.open || barSlot.moving) && width > 0 && height > 0 && fill.reach > 0
                        layer.smooth: true
                        layer.effect: MultiEffect {
                            maskEnabled: true
                            maskSource: fillMask
                            maskThresholdMin: 0.5
                            maskSpreadAtMin: 1.0
                        }
                        Rectangle {
                            width: fill.reach
                            height: parent.height
                            radius: Theme.shaders ? 0 : height / 2
                            color: Theme.primary
                        }
                        Rectangle {
                            id: sheen
                            readonly property real span: Math.min(72, Math.max(24, fill.reach * 0.6))
                            readonly property real at: sheenClock.swing
                            visible: item.status === "running" && item.motion && Theme.shaders && fill.reach > span
                            x: -span + (fill.reach + span) * at
                            width: span
                            height: parent.height
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0; color: "transparent" }
                                GradientStop { position: 0.5; color: Qt.rgba(1, 1, 1, Theme.dark ? 0.55 : 0.45) }
                                GradientStop { position: 1; color: "transparent" }
                            }
                            LoopClock { id: sheenClock; running: sheen.visible; period: 1500 }
                        }
                    }
                    Item {
                        id: fillMask
                        anchors.fill: track
                        visible: false
                        layer.enabled: fill.layer.enabled
                        layer.smooth: true
                        Rectangle {
                            width: fill.reach
                            height: parent.height
                            radius: height / 2
                        }
                    }
                }
            }
            Txt {
                width: parent.width
                role: "bodySmall"
                muted: true
                color: item.status === "failed" ? Theme.error : Theme.surfaceContentVariant
                text: item.detail()
            }
        }

        Row {
            id: actions
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Button {
                visible: item.status === "requested"
                variant: "fill"
                size: "sm"
                text: qsTr("Accept")
                onClicked: TransferList.accept(item.transferId)
            }
            Button {
                visible: item.status === "requested"
                variant: "outline"
                size: "sm"
                text: qsTr("Decline")
                onClicked: TransferList.cancel(item.transferId)
            }
            Button {
                visible: item.status === "done" && item.incoming && item.savedPath.length > 0
                variant: "text"
                size: "sm"
                text: qsTr("Open")
                onClicked: TransferList.open(item.transferId)
            }
            IconButton {
                visible: item.status === "done" && item.incoming && item.savedPath.length > 0
                iconPath: Icons.folder
                label: qsTr("Show in folder")
                onClicked: TransferList.showInFolder(item.transferId)
            }
            IconButton {
                visible: item.status === "waiting" || item.status === "preparing" || item.status === "running"
                iconPath: Icons.pause
                iconFilled: true
                label: qsTr("Pause")
                onClicked: TransferList.pause(item.transferId)
            }
            IconButton {
                visible: item.status === "paused"
                iconPath: Icons.play
                iconFilled: true
                label: qsTr("Resume")
                onClicked: TransferList.resume(item.transferId)
            }
            IconButton {
                visible: item.status === "waiting" || item.status === "preparing" || item.status === "running" || item.status === "paused"
                iconPath: Icons.close
                label: qsTr("Cancel")
                onClicked: TransferList.cancel(item.transferId)
            }
        }
    }
}
