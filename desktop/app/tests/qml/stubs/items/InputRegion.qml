// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Stands in for the C++ InputRegion in QML tests: keeps what it's given.
QtObject {
    property var window
    property var rect
    property real radius
}
