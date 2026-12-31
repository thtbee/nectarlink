// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Appearance in QML tests: still, light, no phone or
// wallpaper colors, and notifications showing.
QtObject {
    property bool systemDark: false
    property bool reduceMotion: true
    property bool powerSaver: false
    property bool remoteSession: false
    property string phoneColors: ""
    property string wallpaperColors: ""
    property string systemAccent: ""
    property string contrastColors: ""
    property bool toastsEnabled: true
    property bool withoutCard: false
    // How many times the system was asked again.
    property int refreshToastsEnabledCalls: 0
    function refreshToastsEnabled() { refreshToastsEnabledCalls++ }
    function tintTitleBars(surface, text) {}
}
