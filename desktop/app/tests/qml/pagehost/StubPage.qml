// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A page for tst_pagehost.qml: shaped like the app's pages (an `active`
// flag that hides it), and counting what happens to it. It scrolls, keeps a
// note through an unload, and can ask to stay loaded or hold a sheet open.
Item {
    id: page
    property bool active: true
    // Whether it was active when it finished building.
    property bool builtActive: false
    property int activations: 0
    property int deactivations: 0
    property string note: ""
    property bool busy: false
    property var restoredWith: null
    readonly property alias flick: flick
    readonly property alias sheet: sheet
    readonly property var scrollViews: [flick]
    visible: active
    onActiveChanged: active ? activations++ : deactivations++
    Component.onCompleted: builtActive = active

    function keepLoaded() { return busy }
    function saveState() { return { note: note } }
    function restoreState(state) {
        restoredWith = state
        note = state.note
    }

    Flickable {
        id: flick
        anchors.fill: parent
        contentHeight: 4000
        Rectangle { width: parent.width; height: 4000; color: "transparent" }
    }
    Sheet { id: sheet }
}
