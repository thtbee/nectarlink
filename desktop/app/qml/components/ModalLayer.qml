// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

Item {
    id: layer
    property bool modalActive: visible
    property Item initialFocus: layer
    property Item previousFocus: null
    property Item lastFocus: null
    property QtObject modalWindow: null
    property bool redirecting: false
    property bool layerReady: false
    // Close this layer when another modal opens over it (see ModalStack.push).
    property bool closesWhenCovered: false
    signal coveredByModal()
    readonly property bool topmost: !!modalWindow && ModalStack.top(modalWindow) === layer

    function inside(item) {
        for (let p = item; p; p = p.parent)
            if (p === layer) return true
        return false
    }

    function trap() {
        if (redirecting || !topmost) return
        const item = modalWindow.activeFocusItem
        if (inside(item)) {
            lastFocus = item
            return
        }
        redirecting = true
        try {
            const target = lastFocus && lastFocus.visible && lastFocus.enabled ? lastFocus : initialFocus
            target.forceActiveFocus(Qt.OtherFocusReason)
        } finally {
            redirecting = false
        }
    }

    function syncLayer() {
        const win = layerReady && modalActive ? Window.window : null
        if (modalWindow === win) return
        const left = modalWindow
        if (modalWindow) ModalStack.remove(layer)
        previousFocus = null
        lastFocus = null
        modalWindow = win
        if (win) {
            ModalStack.push(layer)
            trap()
        } else if (layerReady && left.activeFocusItem && inside(left.activeFocusItem)) {
            // Closed is closed: Enter doesn't press what's still seen of it.
            left.activeFocusItem.focus = false
        }
    }

    onModalActiveChanged: syncLayer()
    Window.onWindowChanged: syncLayer()
    Component.onCompleted: { layerReady = true; syncLayer() }
    Component.onDestruction: { layerReady = false; syncLayer() }
    Connections {
        target: layer.topmost ? layer.modalWindow : null
        function onActiveFocusItemChanged() {
            if (layer.modalWindow && layer.modalWindow.activeFocusItem) layer.trap()
        }
    }
}
