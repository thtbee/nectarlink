// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust ChatModel in QML tests.
QtObject {
    function latest(device) { return "" }
    function recent(device, count) { return "[]" }
    property int revision: 0
}
