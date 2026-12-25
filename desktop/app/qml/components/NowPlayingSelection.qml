// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // The custom order of this PC's players (#910): player IDs, first first.
    readonly property var customOrder: {
        try {
            const ids = JSON.parse(Preferences.mediaPlayerCustomOrder || "[]")
            return Array.isArray(ids) ? ids.filter(id => typeof id === "string") : []
        } catch (e) {
            return []
        }
    }

    // `players` in the chosen order (#910): "auto" keeps the system's order,
    // "alphabetical" sorts by app name (case aside), "custom" puts the
    // arranged ones first, in their order, and the rest after, as they came.
    function ordered(players, mode, custom) {
        const indexed = players.map((p, i) => ({ p: p, i: i }))
        if (mode === "alphabetical") {
            const name = (p) => String(p.app && p.app.length > 0 ? p.app : p.id).toLocaleLowerCase()
            indexed.sort((a, b) => name(a.p).localeCompare(name(b.p)) || (a.p.id < b.p.id ? -1 : a.p.id > b.p.id ? 1 : a.i - b.i))
        } else if (mode === "custom" && custom.length > 0) {
            const rank = (p) => {
                const at = custom.indexOf(p.id)
                return at < 0 ? custom.length : at
            }
            indexed.sort((a, b) => rank(a.p) - rank(b.p) || a.i - b.i)
        }
        return indexed.map(x => x.p)
    }

    // Moves one of this PC's players to `toIndex` among them, in the custom
    // order: what shows now, then the arranged players that aren't open, so
    // they keep their place after the open ones.
    function moveLocalPlayer(playerId, toIndex) {
        const ids = pcPlayers.map(p => p.id)
        const from = ids.indexOf(playerId)
        if (from < 0)
            return
        ids.splice(from, 1)
        ids.splice(Math.max(0, Math.min(ids.length, toIndex)), 0, playerId)
        const closed = customOrder.filter(id => ids.indexOf(id) < 0)
        Preferences.mediaPlayerCustomOrder = JSON.stringify(ids.concat(closed).slice(0, 32))
    }

    // This PC's players, and the one picked on the card (#665): kept until it
    // closes or another player starts playing, which the card then follows.
    readonly property var rawPcPlayers: MediaList.revision >= 0 ? parsePlayers("local") : []
    readonly property var pcPlayers: ordered(rawPcPlayers, Preferences.mediaPlayerOrder, customOrder)
    property string pickedLocalPlayer: ""
    // From the system's order, so arranging the buttons never moves the pick.
    readonly property string playingLocalPlayer: {
        const playing = rawPcPlayers.find(p => p.playing)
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

    // The player the tray acts on when nothing plays (#1083): the one last
    // played, paused, skipped or picked in NectarLink, or that last started
    // playing. The card follows it, and tells the app what's picked here, so
    // the card, the tray and the flyout all act on the same player.
    readonly property string remembered: MediaList.remembered
    onRememberedChanged: followRemembered()
    Component.onCompleted: followRemembered()
    onPickedLocalPlayerChanged: {
        if (pickedLocalPlayer !== "")
            MediaList.remember("local", pickedLocalPlayer)
    }
    onPickedPhoneChanged: {
        const cut = pickedPhone.indexOf("|")
        if (cut > 0)
            MediaList.remember(pickedPhone.slice(0, cut), pickedPhone.slice(cut + 1))
    }

    function followRemembered() {
        const cut = remembered.indexOf("|")
        if (cut <= 0)
            return
        const device = remembered.slice(0, cut)
        if (device === "local") {
            pickedLocalPlayer = remembered.slice(cut + 1)
            preferredMediaSource = "local"
        } else if (sel.phoneDevice === "phone" || sel.phoneDevice === device) {
            pickedPhone = remembered
            preferredMediaSource = "phone"
        }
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
