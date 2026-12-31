// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Where a window of this size goes when it asks for a spot: there, on any
// monitor, including those left of or above the main one (negative coordinates),
// as long as enough of its title bar stays reachable. Otherwise, the nearest spot
// on `fallback`. And whose the window's size is (`given`).
QtObject {
    id: root

    // The window, and the VideoView in it.
    property Window window: null
    property VideoView view: null
    // The system gave the window its size: it's tiled or maximized. A size of our
    // own would only leave part of its place empty there, so the window keeps what it
    // got and the picture goes in the middle of it (#1867).
    property bool given: false
    // It was, until just now: the window goes by its long side once, whichever moved.
    property bool released: false
    onGivenChanged: released = !given
    // Niri says the window floats: then its size is the user's.
    property bool floating: false
    property string lookedFor: ""
    property real askedWidth: 0
    property real askedHeight: 0
    // The size the window opens at.
    function opensAt(w, h) {
        askedWidth = w
        askedHeight = h
    }
    // Looks now, for whoever is about to go by it.
    function isGiven() {
        // Out of sight it keeps its place.
        if (window === null || window.visibility === Window.Minimized || window.visibility === Window.Hidden)
            return given
        if (AppController.onHyprland || AppController.onNiri) {
            // Hyprland says of every window that it's tiled and maximized, a floating one
            // too. Niri says it of none, or of all when its config asks for no title bars.
            // There, any size but the one the window asked for is the compositor's, unless
            // niri says that it floats.
            given = askedWidth > 0 && window.visibility !== Window.FullScreen && !floating
                && (Math.abs(window.width - askedWidth) > 1 || Math.abs(window.height - askedHeight) > 1)
        } else {
            given = window.visibility === Window.Maximized || (view !== null && view.windowTiled())
        }
        return given
    }
    // Whether the window may not even ask for another size. On Hyprland it always may:
    // Hyprland resizes it only while it floats (`resize`).
    function keepsSize() {
        return isGiven() && !AppController.onHyprland
    }
    // Neither maximized, minimized nor full screen. Hyprland says maximized of any window.
    function windowed() {
        return window.visibility === Window.Windowed
            || (AppController.onHyprland && window.visibility === Window.Maximized)
    }
    // Gives the window a size. Hyprland draws one that resizes itself in the place it had,
    // cut off or with a gap, whether it floats or not, so it's asked to do it.
    function resize(w, h) {
        askedWidth = w
        askedHeight = h
        if (AppController.onHyprland && window.visible) {
            if (window.width !== w || window.height !== h)
                AppController.sizeOnHyprland(window.title, window.width, window.height, w, h)
            return
        }
        window.width = w
        window.height = h
    }
    function look() {
        isGiven()
        if (AppController.onNiri && window !== null && window.visible) {
            lookedFor = window.title
            AppController.lookOnNiri(lookedFor)
        }
    }
    // A moment later, when both sides of a new size are there.
    property Connections changes: Connections {
        target: root.window
        function onWidthChanged() { Qt.callLater(root.look) }
        function onHeightChanged() { Qt.callLater(root.look) }
        function onVisibilityChanged() { Qt.callLater(root.look) }
    }
    property Connections niri: Connections {
        target: AppController
        function onNiriWindowFound(title, floating) {
            if (title !== root.lookedFor)
                return
            root.floating = floating
            root.isGiven()
        }
    }

    // What a monitor is known by from one start to the next. Its name comes last:
    // two of a kind without serial numbers differ in nothing else.
    function screenKey(s) {
        return s ? [s.manufacturer || "", s.model || "", s.serialNumber || "", s.name || ""].join("|") : ""
    }
    // The monitor with that key, or the same one on another socket; null when it's gone.
    function screenFor(key, screens) {
        const make = (k) => k.slice(0, k.lastIndexOf("|"))
        let same = null
        for (let i = 0; i < screens.length; i++) {
            const k = screenKey(screens[i])
            if (k === key)
                return screens[i]
            if (!same && make(k) === make(key) && make(k).replace(/\|/g, "").length > 0)
                same = screens[i]
        }
        return same
    }

    function spot(px, py, w, h, screens, fallback) {
        for (let i = 0; i < screens.length; i++) {
            const s = screens[i]
            if (px + w > s.virtualX + 80 && px < s.virtualX + s.width - 80
                    && py >= s.virtualY && py < s.virtualY + s.height - 80)
                return { x: px, y: py }
        }
        return {
            x: Math.max(fallback.virtualX, Math.min(fallback.virtualX + fallback.width - w, px)),
            y: Math.max(fallback.virtualY, Math.min(fallback.virtualY + fallback.height - h, py))
        }
    }
}
