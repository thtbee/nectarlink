// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhoneCall in QML tests: no call.
QtObject {
    property bool active: false
    property bool ringing: false
    property bool silenced: false
    property bool held: false
    property bool muted: false
    property bool canEnd: false
    property bool controls: false
    property bool callAudio: false
    property bool callAudioAvailable: false
    property bool callAudioKept: false
    property real since: 0
    property string app: ""
    property string caller: ""
    property string number: ""
    // The call audio test: what the PC last described, and what was asked of it.
    property string callAudioTest: "{}"
    property int testStarts: 0
    property int testStops: 0
    property int testPolls: 0
    function startCallAudioTest() { testStarts++ }
    function stopCallAudioTest() { testStops++ }
    function pollCallAudioTest() { testPolls++ }
    property string contacts: "[]"
    // The lists the Calls page shows (tst_iphone, tst_mediamotion).
    property string callLog: "[]"
    property string logStatus: "ready"
    property string contactsStatus: "ready"
    property bool moreLog: false
    property bool loadingOlder: false
    property string sims: "[]"
    property string sim: ""
    function open(device) {}
    function refresh() {}
    function loadOlder() {}
    function chooseSim(id) { sim = id }
    property string copied: ""
    function copy(number) { copied = number }
    property bool canDial: false
    property bool dialing: false
    function ensureContacts(device) {}
    function dial(number) {}
    property int answers: 0
    property int ends: 0
    function answer() { answers++ }
    function end() { ends++ }
    // How often Silence was pressed (tst_islandwindow).
    property int silences: 0
    function silence() { silences++ }
    property var lastMuteSet: null
    property var lastCallAudioSet: null
    function setMute(on) { lastMuteSet = on; muted = on }

    // What SettingsPage and HomePage read (tst_settingspage, tst_homepage).
    property bool callAudioTestAvailable: false
    property string callMic: ""
    property string callMics: "[]"
    property string callSpeaker: ""
    property string callSpeakers: "[]"
    property bool callSpeakerMissing: false
    property string callsDevice: ""
    property bool callAudioWaiting: false
    property bool voiceChatWaiting: false
    property int playsHere: 0
    function playCallHere() { playsHere++ }
    function playVoiceChatHere() { playsHere++ }
    function chooseCallSpeaker(id) { callSpeaker = id }
    function refreshCallSpeakers() {}
    property string callerPhoto: ""
    property bool canHold: false
    property bool handsFree: false
    function chooseCallMic(id) {}
    function connectPcAudio() {}
    property string device: ""
    property bool hfpAvailable: false
    property bool hfpConnected: false
    property string hfpDetail: ""
    function moveCallAudio(here) { lastCallAudioSet = here; callAudio = here }
    function openBluetoothSettings() {}
    function press(key) {}
    function refreshCallMics() {}
    function setHold(on) { held = on }
    function setSpeakerOn(on) {}
    property bool speaker: false
    // The volume steps asked for (tst_callcard).
    property var volumeSteps: []
    function volume(up) { volumeSteps = volumeSteps.concat([up]) }

    // An app's voice chat (VoiceChatCard on CallsPage).
    property string voiceChatStatus: "off"
    property string voiceChats: "[]"
    property string voiceChat: ""
    property bool voiceChatStarting: false
    function findVoiceChats() {}
    function moveVoiceChat(pkg) {}
    function stopVoiceChat() {}
}
