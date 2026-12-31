// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust OwnPopups (NectarLink's own pop-ups for phone
// notifications) in QML tests.
QtObject {
    property string items: "[]"
    property bool held: false
    property int asked: 0
    property string whyNot: ""
    property bool atTop: true
    property bool tellsFullScreen: true
    // What was asked of it: ["open", id] and so on.
    property var calls: []
    function note(what) { calls = calls.concat([what]) }

    function reset() {
        items = "[]"
        held = false
        whyNot = ""
        atTop = true
        tellsFullScreen = true
        calls = []
        replies = true
    }
    function drop(id) { items = JSON.stringify(JSON.parse(items).filter(p => p.id !== id)) }
    function open(id) { note(["open", id]); drop(id) }
    function act(id, action) { note(["act", id, action]); drop(id) }
    // Answered with: false when its notification has just gone.
    property bool replies: true
    function reply(id, text) {
        if (!replies)
            return false
        note(["reply", id, text])
        drop(id)
        return true
    }
    function dismiss(id) { note(["dismiss", id]); drop(id) }
    function clearAll() { note(["clearAll"]); items = "[]" }
    function timeUp(id) { note(["timeUp", id]); drop(id) }
    function refresh() {}
}
