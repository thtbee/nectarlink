// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Agents in QML tests.
QtObject {
    property string activity: "[]"
    function addAgent(label, name, kind, preset) { return "" }
    function clearActivity() {}
    property string clients: "[]"
    property string devices: "[]"
    property string sendFolders: "[]"
    function addSendFolder(path) { called(["addSendFolder", path]) }
    function removeSendFolder(path) { called(["removeSendFolder", path]) }
    property string islandPrograms: "[]"
    property string islandStatuses: "[]"
    function allowIslandProgram(name, allowed) { called(["allowIslandProgram", name, allowed]) }
    function removeIslandProgram(name) { called(["removeIslandProgram", name]) }
    property string confirmation: ""
    property var answers: []
    // What the page asked for, each as [function, arguments...].
    property var calls: []
    function called(what) { calls = calls.concat([what]) }
    function answer(id, decision) {
        answers = answers.concat([[id, decision]])
        confirmation = ""
    }
    function prompt(label) { return "" }
    function remove(id) {}
    function setAccess(id, scope, level) { called(["setAccess", id, scope, level]) }
    function setPaused(id, paused) { called(["setPaused", id, paused]) }
    function snippet(label, channel) { return "" }
    function showPage(shown) { called(["showPage", shown]) }
    function showActivity(id, count) { called(["showActivity", id, count]) }
    function askAgain(id, action) { called(["askAgain", id, action]) }
    function limitDevices(id, limited) { called(["limitDevices", id, limited]) }
    function allowDevice(id, device, allowed) { called(["allowDevice", id, device, allowed]) }
}
