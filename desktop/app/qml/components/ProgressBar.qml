// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// How far something is: a thin bar that fills from where reading starts (the
// right in Arabic), eases to each new value, and sweeps while there's no
// telling. Holds still with reduced motion.
Rectangle {
    id: bar
    // 0 to 1.
    property real value: 0
    property bool indeterminate: false
    property color fill: Theme.primary
    // What is on its way, for screen readers.
    property string label

    property real shown: Math.max(0, Math.min(1, value))
    Behavior on shown { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeNormal; easing.type: Easing.OutCubic } }

    implicitWidth: 120
    implicitHeight: 4
    radius: height / 2
    color: Theme.surfaceContainerHighest
    clip: indeterminate
    Accessible.role: Accessible.ProgressBar
    Accessible.name: label
    Accessible.description: indeterminate ? "" : qsTranslate("PhotosPage", "%1%").arg(Math.round(Math.max(0, Math.min(1, value)) * 100))

    Rectangle {
        objectName: "progressFill"
        readonly property real start: bar.indeterminate ? sweep.at * (bar.width + width) - width : 0
        x: LayoutMirroring.enabled ? bar.width - start - width : start
        width: bar.indeterminate ? bar.width * 0.3 : bar.width * bar.shown
        height: parent.height
        radius: parent.radius
        color: bar.fill
    }
    Item {
        id: sweep
        // In the middle while it can't move.
        property real at: 0.5
        NumberAnimation on at {
            running: bar.indeterminate && bar.visible && !Theme.reduceMotion
            loops: Animation.Infinite
            from: 0
            to: 1
            duration: 1200
            easing.type: Easing.InOutSine
        }
    }
}
