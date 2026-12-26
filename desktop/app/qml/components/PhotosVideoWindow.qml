// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// A video from Photos over the whole screen, in a window of its own, so the
// app's window keeps its size and place. Opens on the screen `over` is on.
Window {
    id: win
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    property var over: null
    property string deviceName
    // Back to the viewer.
    signal left
    signal openElsewhere

    readonly property alias video: video

    title: "NectarLink"
    color: "black"
    flags: Qt.Window
    onClosing: win.left()
    Component.onCompleted: {
        if (over) {
            x = over.x + 40
            y = over.y + 40
        }
        showFullScreen()
        requestActivate()
        video.forceActiveFocus()
    }

    PhotosVideo {
        id: video
        anchors.fill: parent
        fullscreen: true
        deviceName: win.deviceName
        onFullscreenToggled: win.left()
        onOpenElsewhere: win.openElsewhere()
    }

    Shortcut { sequences: ["Escape", "F11"]; autoRepeat: false; onActivated: win.left() }
    Shortcut { sequence: "Left"; onActivated: video.seekBy(-5000) }
    Shortcut { sequence: "Right"; onActivated: video.seekBy(5000) }
}
