// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Whether a window can be seen now, for Wayland, which doesn't tell a window
// that another one covers it. What shows is that nothing asks it for its next
// picture then, or once a second only: so a second counts when two pictures in
// a row are taken soon.
Item {
    id: root

    required property var window
    property bool active: false
    readonly property bool seen: active && taken

    property bool taken: false
    property int frames: 0
    onActiveChanged: {
        if (active)
            return
        judge.stop()
        taken = false
    }

    Timer {
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: root.active
        onTriggered: {
            root.frames = 0
            judge.restart()
            root.window.update()
        }
    }
    Timer {
        id: judge
        interval: 300
        onTriggered: root.taken = root.frames > 1
    }
    Connections {
        target: root.window
        enabled: judge.running
        function onFrameSwapped() {
            root.frames += 1
            if (root.frames === 1)
                root.window.update()
        }
    }
}
