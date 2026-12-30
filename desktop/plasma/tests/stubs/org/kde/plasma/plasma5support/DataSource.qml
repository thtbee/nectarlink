// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQml

// Plasma's, as far as Agent.qml uses it. It runs nothing: a test answers.
QtObject {
    id: source

    property string engine: ""
    // Plasma's keeps every name it was ever given, for as long as it's there.
    property var names: []
    property var connected: []

    signal newData(string sourceName, var data)

    function connectSource(name) {
        names.push(name)
        connected.push(name)
    }
    function disconnectSource(name) {
        connected = connected.filter(other => other !== name)
    }

    Component.onCompleted: Sources.all.push(source)
    Component.onDestruction: Sources.all = Sources.all.filter(other => other !== source)
}
