// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Popup window hosting ContextMenu for Nectar Island, so the menu isn't
// clipped by the compact Island window. Uses Qt.Popup with transientParent
// so Wayland (including wlr-layer-shell) anchors it as an xdg_popup against
// the Island, while Windows, X11 and macOS place it clamped to the work area.
Window {
    id: popup
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    property Window ownerWindow: null
    property bool atBottom: false
    property bool onWayland: false
    property real areaX: 0
    property real areaY: 0
    property real areaW: 1920
    property real areaH: 1080
    // Where the menu was asked to open, in ownerWindow scene coordinates.
    property point anchorScene: Qt.point(0, 0)
    property bool opened: false
    property var entries: []
    property bool wasActive: false
    signal chosen(string key)

    transientParent: ownerWindow
    // Windows' own shadow for a popup is square, and showed past the card's round corners.
    flags: Qt.Popup | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.NoDropShadowWindowHint
    color: "transparent"
    visible: opened
    // Fixed design text size like IslandWindow / MediaFlyoutWindow (#733).
    readonly property bool fixedText: true
    readonly property alias menuCard: contextMenu.cardItem
    readonly property alias menuItem: contextMenu

    width: Math.max(1, Math.ceil(contextMenu.cardWidth))
    height: Math.max(1, Math.ceil(contextMenu.cardHeight))

    function computePositionAt(ownerX, ownerY, ownerW, sceneX, sceneY, menuW, menuH, bottom, wayland, rtl) {
        const gap = 6
        if (wayland) {
            // Qt Wayland computes the xdg_positioner offset relative to transientParent.
            // Keep the horizontal offset inside the owner window's span so a right-edge
            // layer-shell pill doesn't push the menu off screen on compositors without sliding.
            const rawRelX = rtl ? Math.round(sceneX - menuW) : Math.round(sceneX)
            const relX = ownerW > 0
                ? Math.max(0, Math.min(rawRelX, Math.max(0, Math.round(ownerW - menuW))))
                : rawRelX
            const relY = bottom ? Math.round(sceneY - menuH - gap) : Math.round(sceneY + gap)
            return Qt.point(Math.round(ownerX) + relX, Math.round(ownerY) + relY)
        }
        const gx = ownerX + sceneX
        const gy = ownerY + sceneY
        const rawX = rtl ? gx - menuW : gx
        const rawY = bottom ? gy - menuH - gap : gy + gap
        const minX = areaX + 8
        const maxX = Math.max(minX, areaX + areaW - menuW - 8)
        const minY = areaY + 8
        const maxY = Math.max(minY, areaY + areaH - menuH - 8)
        return Qt.point(
            Math.round(Math.max(minX, Math.min(rawX, maxX))),
            Math.round(Math.max(minY, Math.min(rawY, maxY)))
        )
    }

    function computePosition(sceneX, sceneY, menuW, menuH) {
        return computePositionAt(
            ownerWindow ? ownerWindow.x : 0,
            ownerWindow ? ownerWindow.y : 0,
            ownerWindow ? ownerWindow.width : 0,
            sceneX, sceneY, menuW, menuH,
            atBottom, onWayland, LayoutMirroring.enabled
        )
    }

    function place() {
        const pos = computePosition(anchorScene.x, anchorScene.y, width, height)
        x = pos.x
        y = pos.y
    }

    function openAt(sceneX, sceneY, list, fromKeyboard) {
        if (onWayland && opened)
            opened = false
        entries = list
        anchorScene = Qt.point(Math.round(sceneX), Math.round(sceneY))
        contextMenu.entries = list
        contextMenu.origin = Qt.point(0, 0)
        contextMenu.opened = true
        place()
        opened = true
        requestActivate()
        contextMenu.focusCard(Boolean(fromKeyboard))
        Qt.callLater(place)
    }

    function close() {
        if (!opened && !contextMenu.opened)
            return
        opened = false
        contextMenu.close()
    }

    onHeightChanged: if (opened) place()
    onWidthChanged: if (opened) place()
    onOpenedChanged: if (!opened) wasActive = false
    onActiveChanged: {
        if (active)
            wasActive = true
        else if (wasActive && opened)
            close()
    }
    onVisibleChanged: {
        if (!visible && opened)
            close()
    }

    ContextMenu {
        id: contextMenu
        objectName: "islandContextMenu"
        edgeMargin: 0
        onOpenedChanged: {
            if (!opened && popup.opened)
                popup.opened = false
        }
        onChosen: (key) => popup.chosen(key)
    }
}
