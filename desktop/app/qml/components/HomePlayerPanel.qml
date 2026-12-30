// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Now playing on Home: the player `media` picks, with its controls, or a calm
// "Nothing playing" while nothing plays. It sits inside the phone card, or is
// a card of its own while the phone card is Small (#476). Both places share
// one NowPlayingSelection, so they and the tray flyout show the same player.
// In both places it paints no surface of its own, so it blends straight into
// the card it sits on (#1172).
Column {
    id: panel
    required property NowPlayingSelection media
    property int phoneVolume: 65
    property bool expanded: Preferences.mediaLayout === "full"
    property int listMaxRows: 4
    // Off where it doesn't show, so only one place makes the players.
    property bool active: true
    // The Now playing card of its own, not a panel inside the phone card.
    property bool ownCard: false
    readonly property bool nothingPlays: media.activeMediaRow < 0
    spacing: 8
    // Another player shows: it comes in where the one before was.
    Connections {
        target: panel.media
        function onActiveMediaRowChanged() { Qt.callLater(panel.turn) }
    }
    function turn() {
        const shown = players.count > media.activeMediaRow && media.activeMediaRow >= 0
            ? players.itemAt(media.activeMediaRow) : null
        if (shown && turnedTo !== "" && turnedTo !== shown.deviceId + "|" + shown.playerId)
            shown.comeIn()
        turnedTo = shown ? shown.deviceId + "|" + shown.playerId : "none"
    }
    property string turnedTo: ""
    Component.onCompleted: Qt.callLater(turn)

    Repeater {
        id: players
        model: panel.active ? MediaList : 0
        delegate: NowPlaying {
            required property int index
            visible: MediaList.revision >= 0 && index === panel.media.activeMediaRow
            width: visible ? panel.width : 0
            embeddedInHero: false
            bare: true
            expanded: panel.expanded
            listMaxRows: panel.listMaxRows
            hasMultipleSources: panel.media.hasBothMedia
            phoneVolume: panel.phoneVolume
            onSourceSelected: (src) => panel.media.preferredMediaSource = src
            pcPlayers: panel.media.pcPlayers
            onPlayerSelected: (id) => panel.media.pickedLocalPlayer = id
            allPlayers: panel.media.allPlayers
            onListPlayerPicked: (device, id) => panel.media.pick(device, id)
            onPlayerMoved: (id, to) => panel.media.moveLocalPlayer(id, to)
        }
    }

    // Standby when neither the phone nor this PC plays anything, matching the
    // card it sits on (#1172).
    Rectangle {
        objectName: "playerIdle"
        width: parent.width
        height: idleMediaCol.implicitHeight
        visible: panel.nothingPlays
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 0

        Column {
            id: idleMediaCol
            x: 0
            y: 0
            width: parent.width
            spacing: 8

            Row {
                width: parent.width
                spacing: 10
                Rectangle {
                    width: 40; height: 40
                    radius: Theme.radiusMd
                    color: Theme.secondaryContainer
                    anchors.verticalCenter: parent.verticalCenter
                    Icon {
                        anchors.centerIn: parent
                        size: 20
                        name: Icons.music
                        color: Theme.secondaryContainerContent
                    }
                }
                Column {
                    width: parent.width - 50
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    // Home's words, so the translations it has carry over.
                    Txt {
                        width: parent.width
                        role: "title"
                        size: 13
                        text: qsTranslate("HomePage", "Media player")
                        elide: Text.ElideRight
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        text: qsTranslate("HomePage", "Nothing playing")
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }
}
