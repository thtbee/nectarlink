// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Shelf's window: made as the Shelf opens, and on Windows kept for a while
// after it closes, hidden and with no clips in it (#1391). Making it again for
// every opening, its graphics too, is most of the wait, and more so once
// Windows has moved an idle app's memory out. Elsewhere it goes as it closes.
QtObject {
    id: host

    property bool keeps: Qt.platform.os === "windows"
    property int keepMs: 30 * 60 * 1000
    // The window while the Shelf is open, or null.
    property var window: null
    // The one kept from the last opening, or null.
    property var kept: null
    // Closed just now, still to be put away.
    property var leaving: null
    // The kept window is gone, and its memory can be given back.
    signal released()

    readonly property Component windowComponent: Component {
        ShelfWindow {}
    }

    // `edgeZone` is the hover trigger it opens from, empty for any other way.
    function open(edgeZone, edgeOnLeft) {
        if (window)
            return
        finishClosing()
        keepTimer.stop()
        if (kept) {
            window = kept
            kept = null
            window.reopen(edgeZone, edgeOnLeft)
            return
        }
        const made = windowComponent.createObject(host, { edgeZone: edgeZone, edgeOnLeft: edgeOnLeft })
        if (made)
            window = made
        else
            console.warn("ShelfWindow createObject failed:", windowComponent.errorString())
    }

    function close() {
        if (!window)
            return
        leaving = window
        window = null
        // Once the click or key that closed it is done with the window.
        Qt.callLater(finishClosing)
    }

    function finishClosing() {
        const closed = leaving
        if (!closed)
            return
        leaving = null
        // Not used again: one with a drag out of it still running, or one that
        // closed before it could draw.
        if (!keeps || closed.nativeDragActive || !closed.drawn) {
            closed.destroy()
            return
        }
        closed.putAway()
        kept = closed
        keepTimer.restart()
    }

    function letGo() {
        keepTimer.stop()
        if (!kept)
            return
        kept.destroy()
        kept = null
        released()
    }

    readonly property Timer keepTimer: Timer {
        interval: host.keepMs
        onTriggered: host.letGo()
    }
}
