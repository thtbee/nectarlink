// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust DeckController in QML tests.
QtObject {
    property int volume: 50
    property bool muted: false
    property int micState: 0
    property bool playing: false
    property string pagesJson: "[]"
    property string tileStatesJson: "{}"
    property bool screenOffSupported: false
    function canScreenOff() { return screenOffSupported }
    signal imageChosen(string id, string url, string error)
    function setPageActive(active) {}
    // What Rust calls a kind to begin with, in English.
    function defaultLabelFor(kind) { return kind === "media_play_pause" ? "Play / pause" : kind }
    function defaultIconFor(kind) { return "play" }
    function defaultColorFor(kind) { return "amber" }
    // What the page asked for, as [what, ...].
    property var calls: []
    // The same by kind: "page|from|to", removed pages and tiles, and the last tile saved.
    property var moves: []
    property var removed: []
    property var savedTile: null
    function testTile(id) { calls = calls.concat([["test", id]]) }
    function moveTile(page, from, to) {
        calls = calls.concat([["move", from, to]])
        moves = moves.concat([[page, from, to].join("|")])
    }
    function removePage(id) { removed = removed.concat([id]) }
    function removeTile(page, id) {
        calls = calls.concat([["remove", id]])
        removed = removed.concat([page + "/" + id])
    }
    function saveTile(page, id, label, icon, color, kind, param, ctrl, alt, shift, win, image) {
        calls = calls.concat([["save", id, label, kind, param, ctrl, alt, shift, win]])
        savedTile = { id: id, label: label, kind: kind, param: param }
        return ""
    }
    function addPage(name) {}
    function renamePage(id, name) {}
    function resetDefault() {}
    function chooseImage(url) {}
    function urlToLocalPath(url) { return url }
}
