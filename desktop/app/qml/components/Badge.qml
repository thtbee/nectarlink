// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A count of what's new, in a small red pill ("9+" above nine). Hidden at 0.
// `ring` is the color it's drawn over, so its edge cuts cleanly into it.
// In Fluent (full-item hover fill over Mica/Acrylic) and Glass (translucent
// rail), there is no single solid color behind the badge, so no cutout ring
// is drawn (#1155).
Rectangle {
    id: badge
    property int count: 0
    property color ring: Theme.fluent || Theme.glass ? "transparent" : Theme.surface

    visible: count > 0
    width: Math.max(16, label.implicitWidth + 8)
    height: 16
    radius: 8
    antialiasing: true
    color: Theme.error
    border.width: ring.a > 0 ? 2 : 0
    border.color: ring

    Txt {
        id: label
        anchors.centerIn: parent
        text: badge.count > 9 ? "9+" : badge.count
        role: "label"
        size: 10
        weight: 700
        color: Theme.errorContent
    }
}
