// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Prompts in QML tests: nothing ringing or asking,
// this PC's screen not shared. As the app's, an answer clears its ask.
QtObject {
    property string ringingFrom: ""
    property list<string> ringingDevices
    property string remotePromptDeviceId: ""
    property string remotePromptDeviceName: ""
    property string pcMirrorPromptDeviceId: ""
    property string pcMirrorPromptDeviceName: ""
    property bool pcMirrorPromptCamera: false
    property bool pcMirrorPromptMonitor: false
    property bool pcMirrorPromptPc: false
    property string pcMirrorPromptControl: ""
    property string pcAudioPromptDeviceId: ""
    property string pcAudioPromptDeviceName: ""
    // A new number for each question, as the app gives.
    property int askId: 0
    property bool pcMirrorActive: false
    property string pcMirrorDeviceName: ""
    property bool pcMirrorCamera: false
    property bool screensAsked: false
    property bool screensChosen: false
    // What was asked, in order: "<call>" or "<call>|<device>".
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function ring(device, on) { record("ring|" + device + "|" + on) }
    function stopRinging() {
        record("stopRinging")
        ringingFrom = ""
    }
    function allowRemoteInput(device) {
        record("allowRemoteInput|" + device)
        remotePromptDeviceId = ""
        remotePromptDeviceName = ""
    }
    function dismissRemotePrompt() {
        record("dismissRemotePrompt")
        remotePromptDeviceId = ""
        remotePromptDeviceName = ""
    }
    function allowPcMirrorOnce(device, camera) {
        record("allowPcMirrorOnce|" + device + "|" + camera)
        pcMirrorPromptDeviceId = ""
    }
    function allowPcMirrorDevice(device, camera) {
        record("allowPcMirrorDevice|" + device + "|" + camera)
        pcMirrorPromptDeviceId = ""
    }
    function allowPcScreen(device, always, control) {
        record("allowPcScreen|" + device + "|" + always + "|" + control)
        pcMirrorPromptDeviceId = ""
    }
    function dismissPcMirrorPrompt() {
        record("dismissPcMirrorPrompt")
        pcMirrorPromptDeviceId = ""
    }
    function allowPcAudioOnce(device) {
        record("allowPcAudioOnce|" + device)
        pcAudioPromptDeviceId = ""
    }
    function allowPcAudioDevice(device) {
        record("allowPcAudioDevice|" + device)
        pcAudioPromptDeviceId = ""
    }
    function dismissPcAudioPrompt() {
        record("dismissPcAudioPrompt")
        pcAudioPromptDeviceId = ""
    }
    function stopPcMirror() {
        record("stopPcMirror")
        pcMirrorActive = false
    }
    function forgetScreens() {
        record("forgetScreens")
        screensChosen = false
    }
}
