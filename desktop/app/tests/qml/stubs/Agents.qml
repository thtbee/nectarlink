// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Agents in QML tests.
QtObject {
    property string activity: "[]"
    function addAgent(label, name, kind, preset) { return "" }
    function clearActivity() {}
    property string clients: "[]"
    property string confirmation: ""
    property var answers: []
    function answer(id, decision) {
        answers = answers.concat([[id, decision]])
        confirmation = ""
    }
    function prompt(label) { return "" }
    function remove(id) {}
    function setAccess(id, scope, level) {}
    function setPaused(id, paused) {}
    function snippet(label, channel) { return "" }
}
