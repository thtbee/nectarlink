// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Stands in for the C++ VideoView in QML tests: a phone-shaped picture that
// fills the item, no video.
Item {
    property string stream
    property bool keepShape: false
    property bool shapeTurned: false
    property bool fillsNearShape: false
    property string windowIcon
    property string windowAppId
    property string windowRelaunch
    property bool acceptsText: false
    // Tests set it to stand for an input method composing.
    property string preedit: ""
    property bool frosted: false
    property bool frozen: false
    property bool watchChanges: false
    property bool changedSinceFrozen: false
    property bool sizing: false
    // New pictures so far.
    property int frames: 0
    property size frameSize: Qt.size(1080, 2400)
    signal textCommitted(string text)

    function pictureRect() { return Qt.rect(0, 0, width, height) }
    // No keyboard in tests: every key press is made up (see Keymap.keyName).
    function nativeKey() { return -1 }
    function setWindowFullscreen(on) {}
    // Tests set it to stand for a compositor that tiled the window.
    property bool tiled: false
    function windowTiled() { return tiled }
}
