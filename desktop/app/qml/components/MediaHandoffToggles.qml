// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// What this PC's four toggles in Home's Phone controls show and do. Each
// is a QuickToggleButton beside the phone's own toggles:
// - speaker: Phone as speaker, this PC's sound on the phone.
// - playOnPhone: the video playing on this PC, on the phone. Dimmed until a
//   video plays.
// - phoneSound: the phone's sound out of this PC's speakers, without a
//   mirror window. Shows while it's on, or while the phone can send it.
// - phoneMic: Phone as microphone (#1658), the same one as in Settings › Sound
//   and media and as the phone's own tile. Dimmed while the phone can't.
QtObject {
    id: handoff
    property string deviceId
    property string deviceName
    property bool online: false
    // The phone's "mirroring.sound" feature state.
    property string soundFeatureState: ""
    // The phone's "media.phone_mic" feature.
    property var micFeature: ({})

    readonly property var ids: ["speaker", "playOnPhone", "phoneSound", "phoneMic"]
    readonly property string watch: MediaList.playOnPhoneState
    readonly property string sound: MediaList.revision >= 0 ? MediaList.phoneSoundState(deviceId) : "off"
    // A bool of its own, so the toggles' list is made again only when
    // Phone sound comes or goes, not as it goes from asking to playing
    // (that would drop the keyboard focus).
    readonly property bool phoneSoundShown: sound !== "off" || (online && soundFeatureState === "available")
    // This phone's microphone: another phone's can be the one in use.
    readonly property string mic: PhoneMic.device === deviceId ? PhoneMic.phase : "off"
    // Apps can't hear any phone: the virtual cable it plays into is away.
    readonly property string micUnheard: PhoneMic.cableMissing ? qsTranslate("SettingsPage", "VB-CABLE isn't available, so apps can't hear the phone.") : ""
    // Why this phone's microphone can't be started, or empty.
    readonly property string micReason: {
        if (mic !== "off")
            return ""
        if (!online)
            return qsTr("Connect %1 to use its microphone.").arg(deviceName)
        const f = micFeature || {}
        if (f.state === undefined || f.state === "unknown" || f.state === "available")
            return micUnheard
        return f.action === "updateApp" ? qsTranslate("PhoneMic", "Update NectarLink on %1 to use its microphone.").arg(deviceName)
            : f.action === "allowOnPhone" ? qsTranslate("PhoneMic", "The microphone is turned off for this PC on %1.").arg(deviceName)
            : f.action === "enableToggle" ? qsTr("Phone as microphone is off for %1 in Settings › Sound and media.").arg(deviceName)
            : qsTr("%1's microphone can't be used on this PC.").arg(deviceName)
    }
    // What waits on the person, shown under the toggles: a prompt can't
    // hide in a tooltip.
    readonly property string prompt: watch === "asking" ? qsTr("Tap the notification on %1").arg(MediaList.playOnPhoneName)
        : sound === "asking" ? qsTr("Allow it on %1").arg(deviceName)
        : mic === "asking" ? qsTranslate("SettingsPage", "Tap Start on %1.").arg(deviceName)
        : mic === "live" ? micUnheard
        : ""

    function owns(t) {
        return ids.indexOf(t) >= 0
    }
    function shows(t) {
        return t === "phoneSound" ? phoneSoundShown : owns(t)
    }
    function icon(t) {
        return t === "speaker" ? Icons.speaker : t === "playOnPhone" ? Icons.video : t === "phoneMic" ? Icons.mic : Icons.music
    }
    function shortTitle(t) {
        return t === "speaker" ? qsTr("Speaker") : t === "playOnPhone" ? qsTr("Video")
            //: Phone as microphone, under a small icon: as short as it can be.
            : t === "phoneMic" ? qsTr("Mic") : qsTr("Phone sound")
    }
    function label(t) {
        return t === "speaker" ? qsTr("Phone as speaker") : t === "playOnPhone" ? qsTr("Play on phone")
            : t === "phoneMic" ? qsTranslate("SettingsPage", "Phone as microphone") : qsTr("Phone sound on this PC")
    }
    function on(t) {
        return t === "speaker" ? Preferences.streamPcAudioToPhone
            : t === "playOnPhone" ? watch !== "off"
            : t === "phoneMic" ? mic !== "off"
            : sound !== "off"
    }
    // Why it can't be turned on now, or empty. What's on can always be turned
    // off.
    function reason(t) {
        if (t === "playOnPhone" && watch === "off" && !MediaList.canPlayOnPhone)
            return qsTr("Play a video on this PC first")
        if (t === "phoneMic")
            return micReason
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
        if (t === "phoneMic")
            return mic === "live" && micUnheard.length > 0 ? micUnheard
                : mic === "live" ? qsTr("Using %1's microphone").arg(deviceName)
                : mic === "asking" ? qsTranslate("SettingsPage", "Tap Start on %1.").arg(deviceName)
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
        else if (t === "phoneMic" && next)
            PhoneMic.start(deviceId)
        else if (t === "phoneMic" && mic !== "off")
            PhoneMic.stop()
    }
}
