// SPDX-License-Identifier: GPL-3.0-or-later
import QtQml

// Stands in for Quickshell's Process: a test starts nothing, it ends it with `exited`.
QtObject {
    property bool running: false
    property list<string> command
    property QtObject stdout: null

    signal exited(int code)
}
