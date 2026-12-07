// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Now playing on Home: the player `media` picks, with its controls, or a calm
// "Nothing playing" while nothing plays. It sits inside the phone card, or is
// a card of its own while the phone card is Small (#476). Both places share
// one NowPlayingSelection, so they and the tray flyout show the same player.
// In the phone card it's a glass panel on the hero colours; as a card of its
// own (ownCard) it paints no surface, so it matches that card (#1172).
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

    Repeater {
        model: panel.active ? MediaList : 0
        delegate: NowPlaying {
            required property int index
            visible: MediaList.revision >= 0 && index === panel.media.activeMediaRow
            width: visible ? panel.width : 0
            embeddedInHero: !panel.ownCard
            bare: panel.ownCard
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

    // Calm glass standby when neither the phone nor this PC plays anything.
    Rectangle {
        objectName: "playerIdle"
        width: parent.width
        readonly property int inset: panel.ownCard ? 0 : 14
        height: idleMediaCol.implicitHeight + (panel.ownCard ? 0 : 24)
        visible: panel.nothingPlays
        radius: Theme.radiusLg
        color: panel.ownCard
            ? "transparent"
            : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.glass ? (Theme.dark ? 0.42 : 0.52) : (Theme.dark ? 0.44 : 0.58))
        border.width: panel.ownCard ? 0 : 1
        border.color: Qt.rgba(1, 1, 1, Theme.dark ? 0.12 : 0.40)

        Column {
            id: idleMediaCol
            x: parent.inset
            y: panel.ownCard ? 0 : 12
            width: parent.width - parent.inset * 2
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
