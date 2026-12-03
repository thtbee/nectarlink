// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Webcam in QML tests: the virtual camera add-on's state.
QtObject {
    property bool addonRegistered: false
    property bool addonBusy: false
    property int setupCalls: 0
    function setupAddon() { setupCalls++ }
    function removeAddon() { addonRegistered = false }
}
