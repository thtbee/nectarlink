// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A sheet or file dialog built the first time it's used rather than with its
// page: most visits to Settings open none of its sheets. It's kept once
// built. open() builds and opens it; load() builds it and returns it, to
// set it up first or call its own functions.
Loader {
    // What to build: one Sheet, FolderDialog or FileDialog, declared inside.
    default property Component part

    anchors.fill: parent
    z: 100
    active: false
    sourceComponent: part

    function load() {
        active = true
        return item
    }
    function open() {
        load().open()
    }
}
