// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window

// Stands in for the C++ NativeWindow, and for what MainWindow adds to it, in
// tests of the title bar: keeps what it's given.
QtObject {
    property string page: "home"
    property Item currentPage: null
    property string currentDeviceName: ""
    property bool visible: true
    property bool active: true
    property bool systemTitleBar: false
    property int visibility: Window.Windowed
    property bool maximizeHovered: false
    property bool maximizePressed: false
    property Item maximizeButton: null
    property var holes: []
    function addCaptionHole(item) { holes = holes.concat([item]) }
    function removeCaptionHole(item) { holes = holes.filter(hole => hole !== item) }
    function toggleMaximized() {}
    function showMinimized() {}
    function close() {}
}
