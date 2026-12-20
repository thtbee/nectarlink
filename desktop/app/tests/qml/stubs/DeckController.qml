// SPDX-License-Identifier: GPL-3.0-or-later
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
    function defaultLabelFor(kind) { return kind }
}
