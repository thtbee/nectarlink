// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing's list of the other players, to switch to one or play and pause it.
Column {
    required property Item card
    required property Item activeSection
    required property Item contentCol
    required property ListModel otherModel

    objectName: "otherPlayersSection"
    visible: card.listView && otherModel.count > 0
    width: parent.width
    y: card.activeAtBottom ? 0 : (activeSection.implicitHeight + contentCol.spacing)
    spacing: 6

    Rectangle {
        visible: !card.activeAtBottom
        width: parent.width
        height: 1
        color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.10)
    }

    Item {
        width: parent.width
        height: otherList.height

        ListView {
            id: otherList
            objectName: "otherPlayersList"
            readonly property int rowHeight: 48
            width: parent.width
            height: Math.min(count, card.listMaxRows) * rowHeight
            model: otherModel
            interactive: count > card.listMaxRows
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            Accessible.role: Accessible.List
            Accessible.name: qsTranslate("NowPlaying", "Other players")

            delegate: Rectangle {
                id: otherRow
                required property string device
                required property string playerId
                required property string app
                required property string title
                required property string deviceName
                required property string art
                required property bool playing
                required property bool canPlay
                required property bool canPause
                readonly property bool rowPlaying: playing
                readonly property string appName: app.length > 0 ? app : qsTranslate("NowPlaying", "Now playing")
                readonly property string name: title.length > 0 ? title : appName
                readonly property string where: device === "local"
                    ? qsTranslate("NowPlaying", "This PC")
                    : (deviceName.length > 0 ? deviceName : qsTranslate("NowPlaying", "Phone"))
                function pick() { card.listPlayerPicked(device, playerId) }

                width: ListView.view.width
                height: otherList.rowHeight
                radius: Theme.radiusSm
                color: rowMouse.containsMouse
                    ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.08 : 0.06)
                    : "transparent"
                border.width: Theme.focusVisible(otherRow) ? 2 : 0
                border.color: Theme.primary
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: [otherRow.name, qsTranslate("NowPlaying", "%1 on %2").arg(otherRow.appName).arg(otherRow.where),
                    otherRow.rowPlaying ? qsTranslate("NowPlaying", "Playing") : qsTranslate("NowPlaying", "Paused")].join(", ")
                Accessible.onPressAction: otherRow.pick()
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        otherRow.pick()
                        event.accepted = true
                    }
                }

                // Under the content, so the row's play button keeps its own clicks.
                MouseArea {
                    id: rowMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Theme.controlCursor
                    onClicked: otherRow.pick()
                }

                Rectangle {
                    id: rowCover
                    anchors.left: parent.left
                    anchors.leftMargin: 6
                    anchors.verticalCenter: parent.verticalCenter
                    width: 36
                    height: 36
                    radius: Theme.radiusSm
                    color: rowArt.status === Image.Ready ? "transparent" : Theme.secondaryContainer
                    Icon {
                        anchors.centerIn: parent
                        size: 18
                        visible: rowArt.status !== Image.Ready
                        name: Icons.music
                        color: Theme.secondaryContainerContent
                    }
                    RoundedImage {
                        id: rowArt
                        anchors.fill: parent
                        radius: rowCover.radius
                        source: otherRow.art
                        sourceSize: Qt.size(72, 72)
                    }
                }

                Column {
                    anchors.left: rowCover.right
                    anchors.leftMargin: 10
                    anchors.right: rowPlayBtn.left
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1

                    Row {
                        width: parent.width
                        spacing: 6
                        // Static bars on a playing row: the highlight, without motion.
                        Row {
                            id: rowBars
                            visible: otherRow.rowPlaying
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2
                            height: 10
                            Repeater {
                                model: [6, 10, 8]
                                delegate: Rectangle {
                                    required property int modelData
                                    anchors.bottom: parent.bottom
                                    width: 2.5
                                    height: modelData
                                    radius: 1.25
                                    color: Theme.primary
                                }
                            }
                        }
                        Txt {
                            width: parent.width - (rowBars.visible ? rowBars.width + parent.spacing : 0)
                            role: "title"
                            size: 12
                            color: otherRow.rowPlaying ? Theme.primary : Theme.surfaceContent
                            text: otherRow.name
                            elide: Text.ElideRight
                        }
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        size: 11
                        muted: true
                        text: qsTranslate("NowPlaying", "%1 · %2").arg(otherRow.appName).arg(otherRow.where)
                        elide: Text.ElideRight
                    }
                }

                IconButton {
                    id: rowPlayBtn
                    objectName: "rowPlayButton"
                    anchors.right: parent.right
                    anchors.rightMargin: 4
                    anchors.verticalCenter: parent.verticalCenter
                    width: 32; height: 32
                    iconSize: Theme.iconMd
                    iconFilled: true
                    iconOpticalX: otherRow.rowPlaying ? 0 : 1
                    tonal: true
                    iconPath: otherRow.rowPlaying ? Icons.pause : Icons.play
                    label: otherRow.rowPlaying ? qsTranslate("NowPlaying", "Pause %1").arg(otherRow.name) : qsTranslate("NowPlaying", "Play %1").arg(otherRow.name)
                    enabled: otherRow.rowPlaying ? otherRow.canPause : otherRow.canPlay
                    onClicked: MediaList.command(otherRow.device, otherRow.playerId,
                        otherRow.rowPlaying ? "pause" : "play", 0)
                }
            }
        }

        ScrollRail {
            flick: otherList
            inset: 0
        }
    }

    Rectangle {
        visible: card.activeAtBottom
        width: parent.width
        height: 1
        color: Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.12 : 0.10)
    }
}
