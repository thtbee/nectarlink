// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The name of a rail button that shows only its icon: beside it, in the
// window's top layer, once the pointer has rested on it.
Item {
    id: tip
    // The button, and the middle of its icon in it.
    required property Item owner
    property real middle: owner.height / 2
    property string text
    // The pointer is on the button (and nothing is pressed or dragged).
    property bool wanted: false
    property bool shown: false
    onWantedChanged: if (!wanted) shown = false
    Component.onDestruction: shown = false

    Timer {
        interval: 450
        running: tip.wanted && !tip.shown && tip.text.length > 0
        onTriggered: {
            bubble.reposition()
            tip.shown = true
        }
    }
    Rectangle {
        id: bubble
        objectName: "railTip"
        parent: tip.owner.Window.contentItem ? tip.owner.Window.contentItem : tip
        z: 1000
        visible: opacity > 0
        opacity: tip.shown && tip.wanted && tip.owner.visible ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        width: Math.min(label.implicitWidth + 18, 300)
        height: label.implicitHeight + 10
        radius: Theme.graphite ? Theme.radiusXs : Theme.radiusSm
        color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
        border.width: 1
        border.color: Theme.outlineVariant
        function reposition() {
            const host = parent
            if (!host || host.height <= 0)
                return
            const rtl = tip.owner.LayoutMirroring.enabled
            const at = tip.owner.mapToItem(host, rtl ? 0 : tip.owner.width, tip.middle - height / 2)
            x = Math.round(at.x + (rtl ? -width - 4 : 4))
            y = Math.round(Math.max(8, Math.min(host.height - height - 8, at.y)))
        }
        Txt {
            id: label
            anchors.centerIn: parent
            width: Math.min(implicitWidth, 282)
            role: "caption"
            color: Theme.surfaceContent
            text: tip.text
            Accessible.ignored: true
        }
    }
}
