// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust VideoPlayer in QML tests: `plays` says whether this
// PC and the phone can, and what's asked of it is kept in `asked`.
QtObject {
    property string item: ""
    property string stream: ""
    property string phase: ""
    property string problem: ""
    property bool slow: false
    property real position: 0
    property real duration: 0
    property int turns: 0
    property bool hasSound: true
    property real volume: 1
    property bool muted: false

    property bool plays: true
    property var asked: []
    function reset() {
        item = ""
        stream = ""
        phase = ""
        problem = ""
        slow = false
        position = 0
        duration = 0
        turns = 0
        hasSound = true
        volume = 1
        muted = false
        plays = true
        asked = []
    }
    function note(what) { asked = asked.concat([what]) }

    function canPlay(id) { return plays && id.length > 0 }
    function open(id) {
        note("open " + id)
        stream = "video-" + id
        duration = 60000
        phase = "playing"
        item = id
    }
    function toggle() {
        note("toggle")
        phase = phase === "playing" ? "paused" : "playing"
    }
    function pause() {
        note("pause")
        if (phase === "playing")
            phase = "paused"
    }
    function seek(to) {
        note("seek " + Math.round(to))
        position = to
    }
    function changeVolume(to) {
        volume = to
        muted = muted && to === 0
    }
    function mute(on) { muted = on }
    function close() {
        note("close")
        item = ""
        phase = ""
        stream = ""
    }
}
