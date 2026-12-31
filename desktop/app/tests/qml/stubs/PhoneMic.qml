// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhoneMic in QML tests.
QtObject {
    property bool cable: false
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
