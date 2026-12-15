// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// What this PC's three toggles in Home's Phone controls show and do. Each
// is a QuickToggleButton beside the phone's own toggles:
// - speaker: Phone as speaker, this PC's sound on the phone.
// - playOnPhone: the video playing on this PC, on the phone. Dimmed until a
//   video plays.
// - phoneSound: the phone's sound out of this PC's speakers, without a
//   mirror window. Shows while it's on, or while the phone can send it.
QtObject {
    id: handoff
    property string deviceId
    property string deviceName
    property bool online: false
    // The phone's "mirroring.sound" feature state.
    property string soundFeatureState: ""

    readonly property var ids: ["speaker", "playOnPhone", "phoneSound"]
    readonly property string watch: MediaList.playOnPhoneState
    readonly property string sound: MediaList.revision >= 0 ? MediaList.phoneSoundState(deviceId) : "off"
    // A bool of its own, so the toggles' list is made again only when
    // Phone sound comes or goes, not as it goes from asking to playing
    // (that would drop the keyboard focus).
    readonly property bool phoneSoundShown: sound !== "off" || (online && soundFeatureState === "available")
    // What waits on the person, shown under the toggles: a prompt can't
    // hide in a tooltip.
    readonly property string prompt: watch === "asking" ? qsTr("Tap the notification on %1").arg(MediaList.playOnPhoneName)
        : sound === "asking" ? qsTr("Allow it on %1").arg(deviceName)
        : ""

    function owns(t) {
        return ids.indexOf(t) >= 0
    }
    function shows(t) {
        return t === "phoneSound" ? phoneSoundShown : owns(t)
    }
    function icon(t) {
        return t === "speaker" ? Icons.speaker : t === "playOnPhone" ? Icons.video : Icons.music
    }
    function shortTitle(t) {
        return t === "speaker" ? qsTr("Speaker") : t === "playOnPhone" ? qsTr("Video") : qsTr("Phone sound")
    }
    function label(t) {
        return t === "speaker" ? qsTr("Phone as speaker") : t === "playOnPhone" ? qsTr("Play on phone") : qsTr("Phone sound on this PC")
    }
    function on(t) {
        return t === "speaker" ? Preferences.streamPcAudioToPhone
            : t === "playOnPhone" ? watch !== "off"
            : sound !== "off"
    }
    // Why it can't be turned on now, or empty. Play on phone can always be
    // turned off.
    function reason(t) {
        if (t === "playOnPhone" && watch === "off" && !MediaList.canPlayOnPhone)
            return qsTr("Play a video on this PC first")
        return ""
    }
    // What it's doing, on hover and for screen readers.
    function detail(t) {
        if (t === "speaker")
            return Preferences.streamPcAudioToPhone ? qsTr("Streaming PC audio") : ""
        if (t === "playOnPhone")
            return watch === "watching" ? qsTr("Watching on %1").arg(MediaList.playOnPhoneName)
                : watch === "asking" ? qsTr("Tap the notification on %1").arg(MediaList.playOnPhoneName)
                : ""
        return sound === "playing" ? qsTr("Playing %1's sound").arg(deviceName)
            : sound === "asking" ? qsTr("Allow it on %1").arg(deviceName)
            : ""
    }
    // Turns `t` on or off.
    function set(t, next) {
        if (t === "speaker")
            Preferences.streamPcAudioToPhone = next
        else if (t === "playOnPhone")
            MediaList.setPlayOnPhone(next)
        else if (t === "phoneSound")
            MediaList.setPhoneSound(deviceId, next)
    }
}
