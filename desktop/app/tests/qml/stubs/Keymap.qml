// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Keymap (#739) in QML tests: one window's state as
// set by the test, and what was asked of it. `nextKey` is the physical key
// the next key press stands for, as the tests have no keyboard.
QtObject {
    property int revision: 0
    property bool moving: false
    property string stateJson: "{}"
    property string nextKey: ""
    property var calls: []
    property var saved: []

    function reset() {
        stateJson = "{}"
        nextKey = ""
        calls = []
        saved = []
        revision += 1
    }
    function note(call) { calls = calls.concat([call]) }

    function open(key, app) { note("open " + app) }
    function close(key) { note("close") }
    function state(key) { return stateJson }
    function setOn(key, on, aspect) {
        note(on ? "on" : "off")
        const s = JSON.parse(stateJson)
        s.on = on && (s.file || "").length > 0
        stateJson = JSON.stringify(s)
        revision += 1
        return s.on
    }
    function lift(key) { note("lift") }
    function keyName(native) { return nextKey }
    function buttonName(button) {
        return button === Qt.RightButton ? "MouseRight" : button === Qt.MiddleButton ? "MouseMiddle" : ""
    }
    function label(name) {
        return name.startsWith("Key") ? name.slice(3) : name.startsWith("Digit") ? name.slice(5) : name
    }
    function learnKeyCap(name, text) {}
    function keyDown(key, name, repeat) { note("down " + name); return false }
    function keyUp(key, name, repeat) { note("up " + name); return false }
    function tick(key) {}
    function select(key, file) { note("select " + file); return true }
    function create(key, name, landscape) { note("create " + name); return "new.json" }
    function save(key, json) { saved = saved.concat([json]); return true }
    function remove(key) { note("remove"); return true }
    function importFile(key, url) { return true }
    function exportFile(key, url) { return true }
    function setWarned() { note("warned") }
}
