// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Setup, behind the installer's window, in QML tests.
QtObject {
    property string mode: "install"
    property string phase: "welcome"
    property string kind: "fresh"
    property string version: "0.1.9"
    property string installedVersion: ""
    property bool dark: false
    property bool reduceMotion: true
    property double progress: 0
    property string step: ""
    property string message: ""
    property string iconUrl: ""
    property string qrUrl: ""
    property bool desktopShortcut: true
    property bool onlyMe: false
    property bool canChooseWho: true
    property bool otherCopyStays: false
    property bool canChooseDir: true
    property string installDir: "C:\\Program Files\\Nectarlink"
    property string dirNote: ""
    property bool dirRefused: false
    property string receivedFolder: "Downloads\\Nectarlink"
    property bool hasTextsBackup: false
    function chooseWho(only) { onlyMe = only }
    function chooseDir(url) {}
    function start() {}
    function openApp() {}
    function openAndroidPage() {}
    function finish() {}
}
