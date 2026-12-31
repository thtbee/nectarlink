// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhoneMic in QML tests.
QtObject {
    property bool cable: false
    property string micSetup: "missing"
    property string micInput: ""
    property string micRender: ""
    property string setupResult: ""
    property bool setupBusy: false
    property bool cableMissing: false
    property bool micRemovable: false
    property bool micByHand: false
    function takePeak() { return 16384 }
    function micAction(action) { asked = asked.concat([action]) }
    function choosePhone(id) { device = id }
    function chooseOutput(id) {}
    property string device: ""
    property string deviceName: ""
    property int gain: 100
    property int maxGain: 200
    property int minGain: 50
    property string output: ""
    property string outputName: ""
    property string outputs: "[]"
    property string phase: "off"
    property bool autoStart: false
    property bool autoStartSupported: true
    function setStartWithApps(on) { autoStart = on }
    function refresh() {}
    function setLoudness(percent) {}
    // What was asked, for tests that look.
    property var asked: []
    function start(device) { asked = asked.concat(["start " + device]) }
    function stop() { asked = asked.concat(["stop"]) }
}
