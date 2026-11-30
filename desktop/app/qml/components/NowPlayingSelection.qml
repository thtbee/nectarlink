// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Which MediaList row a Now playing card shows: the phone's player or this PC's,
// following whichever started playing last unless the user picked a source.
// Shared by Home's hero card and the tray flyout so both show the same player.
QtObject {
    id: sel

    // A device ID, or "phone" for any paired phone.
    property string phoneDevice: "phone"

    readonly property int phoneMediaRow: MediaList.revision >= 0 ? MediaList.firstFor(sel.phoneDevice) : -1
    // This PC's players, and the one picked on the card (#665): kept until it
    // closes or another player starts playing, which the card then follows.
    readonly property var pcPlayers: {
        if (MediaList.revision < 0)
            return []
        try {
            return JSON.parse(MediaList.playersFor("local"))
        } catch (e) {
            return []
        }
    }
    property string pickedLocalPlayer: ""
    readonly property string playingLocalPlayer: {
        const playing = pcPlayers.find(p => p.playing)
        return playing ? playing.id : ""
    }
    onPlayingLocalPlayerChanged: {
        if (playingLocalPlayer !== "" && playingLocalPlayer !== pickedLocalPlayer)
            pickedLocalPlayer = ""
    }
    readonly property int localMediaRow: {
        if (MediaList.revision < 0)
            return -1
        const picked = pickedLocalPlayer !== "" ? MediaList.rowOf("local", pickedLocalPlayer) : -1
        return picked >= 0 ? picked : MediaList.firstFor("local")
    }
    readonly property bool hasBothMedia: phoneMediaRow >= 0 && localMediaRow >= 0
    readonly property bool phoneMediaPlaying: phoneMediaRow >= 0 && MediaList.revision >= 0 && MediaList.isPlaying(phoneMediaRow)
    readonly property bool localMediaPlaying: localMediaRow >= 0 && MediaList.revision >= 0 && MediaList.isPlaying(localMediaRow)
    property string preferredMediaSource: ""
    onPhoneMediaPlayingChanged: {
        if (phoneMediaPlaying && !localMediaPlaying && preferredMediaSource !== "phone")
            Qt.callLater(() => {
                if (phoneMediaPlaying && !localMediaPlaying)
                    preferredMediaSource = "phone"
            })
    }
    onLocalMediaPlayingChanged: {
        if (localMediaPlaying && !phoneMediaPlaying && preferredMediaSource !== "local")
            Qt.callLater(() => {
                if (localMediaPlaying && !phoneMediaPlaying)
                    preferredMediaSource = "local"
            })
    }
    readonly property int activeMediaRow: {
        if (preferredMediaSource === "local" && localMediaRow >= 0)
            return localMediaRow
        if (preferredMediaSource === "phone" && phoneMediaRow >= 0)
            return phoneMediaRow
        if (localMediaPlaying && !phoneMediaPlaying && localMediaRow >= 0)
            return localMediaRow
        if (phoneMediaPlaying && !localMediaPlaying && phoneMediaRow >= 0)
            return phoneMediaRow
        if (phoneMediaRow >= 0)
            return phoneMediaRow
        return localMediaRow
    }
}
