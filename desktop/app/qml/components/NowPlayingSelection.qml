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

    function parsePlayers(device) {
        if (MediaList.revision < 0)
            return []
        try {
            return JSON.parse(MediaList.playersFor(device))
        } catch (e) {
            return []
        }
    }

    // The phones' players, and the one picked in the list (#869) as
    // "deviceId|playerId": kept until it closes or another phone player
    // starts playing, as for this PC's.
    readonly property var phonePlayers: MediaList.revision >= 0 ? parsePlayers(sel.phoneDevice) : []
    property string pickedPhone: ""
    readonly property string playingPhonePlayer: {
        const playing = phonePlayers.find(p => p.playing)
        return playing ? playing.device + "|" + playing.id : ""
    }
    onPlayingPhonePlayerChanged: {
        if (playingPhonePlayer !== "" && playingPhonePlayer !== pickedPhone)
            pickedPhone = ""
    }
    readonly property int phoneMediaRow: {
        if (MediaList.revision < 0)
            return -1
        const cut = pickedPhone.indexOf("|")
        if (cut > 0) {
            const device = pickedPhone.slice(0, cut)
            if (sel.phoneDevice === "phone" || sel.phoneDevice === device) {
                const row = MediaList.rowOf(device, pickedPhone.slice(cut + 1))
                if (row >= 0)
                    return row
            }
        }
        return MediaList.firstFor(sel.phoneDevice)
    }
    // This PC's players, and the one picked on the card (#665): kept until it
    // closes or another player starts playing, which the card then follows.
    readonly property var pcPlayers: MediaList.revision >= 0 ? parsePlayers("local") : []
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
    // Every player this selection can show, the phones' first (#869).
    readonly property var allPlayers: phonePlayers.concat(pcPlayers)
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

    // Makes a player the one the card shows: one of this PC's ("local") or a phone's.
    function pick(device, playerId) {
        if (device === "local") {
            pickedLocalPlayer = playerId
            preferredMediaSource = "local"
        } else {
            pickedPhone = device + "|" + playerId
            preferredMediaSource = "phone"
        }
    }
}
