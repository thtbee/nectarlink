// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQml.Models
import app.nectarlink

// The bar over the Shelf's screen-edge trigger (Settings > Shelf > Edge
// indicator), shown while edge activation is on and the Shelf is closed.
// An Instantiator rather than a Loader (#1239): a Window loaded by a Loader
// becomes a child of the Loader's window, and App.qml's root has none, so
// the bar was made but never shown.
Instantiator {
    id: indicator

    // The trigger zone on screen; empty while edge activation is off or waits
    // for a full-screen app.
    property rect zone: Qt.rect(0, 0, 0, 0)
    // "off", "neutral" or "accent".
    property string style: "off"
    property bool shelfOpen: false

    readonly property Window window: object

    active: zone.width > 0 && zone.height > 0 && !shelfOpen
        && (style === "neutral" || style === "accent")

    Window {
        x: indicator.zone.x
        y: indicator.zone.y
        width: indicator.zone.width
        height: indicator.zone.height
        visible: true
        flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
            | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
        color: indicator.style === "accent" ? Theme.primary : Theme.outlineVariant
    }
}
