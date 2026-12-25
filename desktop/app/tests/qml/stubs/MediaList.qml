// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust MediaList in QML tests: nothing playing.
ListModel {
    property int revision: 0
    property bool updating: false
    property string activeColors: ""
    property string playOnPhoneName: ""
    property bool canPlayOnPhone: false
    property bool canOpenApp: false
    property string playOnPhoneState: "off"
    // The player the tray acts on (#1083), "device|player"; remember() sets it
    // as the app does.
    property string remembered: ""
    property var lastCommands: []
    // Phone names by device ID, as the app takes them from its devices, not
    // from the rows. (Reading a role no row has makes bindings loop.)
    property var deviceNames: ({})

    function command(device, player, action, positionMs) {
        const next = lastCommands.slice()
        next.push({
            device: device,
            player: player,
            action: action,
            positionMs: positionMs === undefined ? 0 : positionMs
        })
        lastCommands = next
    }

    function matchesDevice(rowDev, device) {
        if (device === "local")
            return rowDev === "local"
        if (device === "phone")
            return rowDev !== "local"
        return rowDev !== "local" && rowDev === device
    }

    function firstFor(device) {
        for (let i = 0; i < count; i++) {
            if (matchesDevice(get(i).deviceId, device))
                return i
        }
        return -1
    }

    function playersFor(device) {
        const out = []
        for (let i = 0; i < count; i++) {
            const r = get(i)
            if (matchesDevice(r.deviceId, device))
                out.push({
                    id: r.playerId,
                    app: r.app,
                    playing: Boolean(r.playing),
                    device: r.deviceId,
                    deviceName: deviceNames[r.deviceId] || "",
                    title: r.title === undefined ? "" : r.title,
                    artist: r.artist === undefined ? "" : r.artist,
                    art: r.art === undefined ? "" : r.art,
                    canPlay: r.canPlay === undefined ? true : Boolean(r.canPlay),
                    canPause: r.canPause === undefined ? true : Boolean(r.canPause)
                })
        }
        return JSON.stringify(out)
    }

    function rowOf(device, player) {
        for (let i = 0; i < count; i++) {
            const r = get(i)
            if (matchesDevice(r.deviceId, device) && r.playerId === player)
                return i
        }
        return -1
    }

    function isPlaying(row) {
        return row >= 0 && row < count ? Boolean(get(row).playing) : false
    }

    function remember(device, player) {
        remembered = device + "|" + player
    }

    // Phone sound by device ID ("playing", "asking"); missing is "off".
    property var phoneSoundStates: ({})
    // What Play on phone and Phone sound were last asked, for tests to read.
    property var lastPlayOnPhone: null
    property var lastPhoneSound: null

    function phoneSoundState(device) { return phoneSoundStates[device] || "off" }
    function phoneSoundVolume() { return 100 }
    function setPlayOnPhone(on) { lastPlayOnPhone = on }
    function setPhoneSound(device, on) { lastPhoneSound = { device: device, on: on } }
    function setPhoneSoundVolume(level, done) {}
}
