// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

QtObject {
    property var layers: []

    function top(win) {
        if (!win) return null
        for (let i = layers.length - 1; i >= 0; --i)
            if (layers[i] && layers[i].modalWindow === win)
                return layers[i]
        return null
    }

    function push(layer) {
        const win = layer.modalWindow
        // A layer that only makes sense on top (the command palette) closes
        // when another one opens over it, so what's drawn on top always has
        // the keyboard and Escape.
        const covered = top(win)
        if (covered && covered !== layer && covered.closesWhenCovered)
            covered.coveredByModal()
        const previous = top(win)
        layer.previousFocus = previous ? previous.lastFocus || previous.initialFocus : win.activeFocusItem
        layers = layers.concat([layer])
    }

    function remove(layer) {
        const win = layer.modalWindow
        const index = layers.indexOf(layer)
        if (index < 0) return
        // A page can hide its sheet while a window-level prompt is still open.
        const next = layers.slice(index + 1).find(item => item && item.modalWindow === win)
        const restore = layer.previousFocus
        if (next) next.previousFocus = restore
        layers = layers.filter(item => item && item !== layer)
        if (next || !win) return
        const previous = top(win)
        if (restore && restore.visible && restore.enabled && (!previous || previous.inside(restore)))
            restore.forceActiveFocus(Qt.OtherFocusReason)
        else if (previous)
            previous.initialFocus.forceActiveFocus(Qt.OtherFocusReason)
    }
}
