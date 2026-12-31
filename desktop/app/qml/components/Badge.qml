// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A count of what's new, in a small pill ("9+" above nine): the accent for
// something unread, red only for missed calls (`urgent`). Hidden at 0.
// `ring` is the color it's drawn over, so its edge cuts cleanly into it.
// In Fluent (full-item hover fill over Mica/Acrylic) and Glass (translucent
// rail), there is no single solid color behind the badge, so no cutout ring
// is drawn (#1155).
Rectangle {
    id: badge
    property int count: 0
    property bool urgent: false
    property color ring: Theme.fluent || Theme.glass ? "transparent" : Theme.surface

    // It pops in and out; on its way out it says what it said.
    property int shownCount: 0
    function _keep() { if (count > 0) shownCount = count }
    onCountChanged: _keep()
    Component.onCompleted: _keep()
    visible: scale > 0
    scale: count > 0 ? 1 : 0
    Lively on scale {}
    // Grows with Text size, so the count stays inside it.
    width: Math.max(height, label.implicitWidth + 8)
    height: Math.max(16, Math.round(16 * label.scaledSize / 10))
    radius: height / 2
    antialiasing: true
    color: urgent ? Theme.error : (Theme.graphite ? Theme.surfaceContent : Theme.primary)
    border.width: ring.a > 0 ? 2 : 0
    border.color: ring

    Txt {
        id: label
        anchors.centerIn: parent
        text: Format.digits(badge.shownCount > 9 ? "9+" : badge.shownCount)
        role: "label"
        size: 10
        weight: 700
        color: badge.urgent ? Theme.errorContent : (Theme.graphite ? Theme.surface : Theme.primaryContent)
    }
}
