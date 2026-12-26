// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The main window's pages, kept alive while the window is open.
//
// A page is built the first time it's shown and then kept, so going back to
// it is instant and it keeps its scroll and what was typed. Only the current
// page is `active` (pages pause their timers, previews and watchers on it);
// the others are hidden. Switching crossfades the two pages, the new one
// rising a few pixels, and the movement starts on the first frame the new
// page is on screen, so building it never eats the animation. The window is
// destroyed when it closes to the tray, and its pages with it, so the tray's
// memory is unchanged. The large ones (`unload`) are also dropped a few
// minutes after they're left; a page that says `keepBuilt`, or has a sheet
// open, stays. What it returns from `savedState()` is handed to the next one's
// `restoreState()`, so it opens where it was.
//
// A page that isn't built yet is built one frame after it's asked for: the
// click shows (the rail moves) before the page's work starts, and the old
// page stays on screen until the new one is ready.
Item {
    id: host

    // The page to show, by key.
    property string current: ""
    // False: no pages (the welcome screen), and the ones kept are dropped.
    property bool live: true
    // The page file for a key.
    property var sourceFor: function (key) { return "" }
    // Pages to build in idle time once the window has shown its first page,
    // so their first visit is instant too.
    property var preload: []
    property int preloadDelay: 1500
    // Pages dropped again this long after they were left (or built ahead and
    // never visited).
    property var unload: []
    property int unloadDelay: 5 * 60 * 1000
    property var _states: ({})
    property bool reduceMotion: Theme.reduceMotion
    // How far the new page rises as it fades in.
    property real enterShift: 8
    property int enterDuration: 200
    property int exitDuration: 100

    // The current page, once it's built (null before).
    readonly property Item currentItem: _currentItem
    // A page was built (on a visit or a preload); it isn't active yet.
    signal pageLoaded(string key, Item item)

    function itemFor(key) {
        const slot = _slotFor(key)
        return slot && slot.status === Loader.Ready ? slot.item : null
    }
    // Keys of the pages kept, in the order they were first asked for.
    function keptKeys() { return _slots.map(slot => slot.key) }

    property Item _currentItem: null
    property Item _shownSlot: null
    property Item _buildQueued: null
    property var _enterQueued: []
    property var _slots: []
    property bool _preloadDone: false
    readonly property bool _waitingForFrame: _buildQueued !== null || _enterQueued.length > 0
    readonly property bool _windowShown: Window.window !== null && Window.window.visible
        && Window.window.visibility !== Window.Minimized && Window.window.visibility !== Window.Hidden

    onCurrentChanged: _show()
    onLiveChanged: {
        if (live) {
            _show()
        } else {
            _buildQueued = null
            _enterQueued = []
            _preloadDone = false
            preloadTimer.stop()
            quietCollect.stop()
            _shownSlot = null
            _currentItem = null
            const dropped = _slots
            _slots = []
            for (const slot of dropped) {
                slot.leaving = false
                slot.destroy()
            }
            _states = ({})
        }
    }
    Component.onCompleted: _show()

    function _slotFor(key) {
        for (const slot of _slots) {
            if (slot.key === key)
                return slot
        }
        return null
    }
    function _ensureSlot(key) {
        let slot = _slotFor(key)
        if (!slot) {
            slot = slotComponent.createObject(host, { key: key })
            if (slot)
                _slots = _slots.concat([slot])
        }
        return slot
    }

    function _show() {
        if (!live || current.length === 0)
            return
        const slot = _ensureSlot(current)
        if (!slot || slot === _shownSlot)
            return
        quietCollect.request()
        const previous = _shownSlot
        _shownSlot = slot
        _currentItem = slot.status === Loader.Ready ? slot.item : null
        if (_buildQueued !== null && _buildQueued !== slot)
            _buildQueued = null
        _enterQueued = _enterQueued.filter(s => s !== previous)
        if (previous)
            previous.hold()
        if (slot.status === Loader.Ready || slot.status === Loader.Error) {
            _transition(previous, slot)
        } else if (slot.status === Loader.Loading) {
            // Being preloaded: it finishes now (no longer asynchronous),
            // and onLoaded starts the transition.
        } else if (previous && previous.status === Loader.Ready && _windowShown) {
            _buildQueued = slot
            frameFallback.restart()
        } else {
            slot.build()
        }
    }

    // A page nobody has looked at for a while.
    function _drop(slot) {
        if (slot === _shownSlot || slot.leaving || slot.status !== Loader.Ready || _busy(slot.item))
            return
        if (typeof slot.item.savedState === "function")
            _states[slot.key] = slot.item.savedState()
        _enterQueued = _enterQueued.filter(s => s !== slot)
        _slots = _slots.filter(s => s !== slot)
        slot.destroy()
    }
    // In the middle of something: it says so, or a sheet of its own is open
    // (Sheet moves those to the window's layer).
    function _busy(item) {
        if (item.keepBuilt === true)
            return true
        const win = host.Window.window
        const layer = win && win.sheetHost ? win.sheetHost.children : []
        for (let i = 0; i < layer.length; i++) {
            if (layer[i].opened !== true)
                continue
            for (let p = layer[i].home; p; p = p.parent)
                if (p === item) return true
        }
        return false
    }

    // Called by a slot when its page is built (or failed to build).
    function _slotReady(slot) {
        slot.preloading = false
        quietCollect.request()
        if (slot.status === Loader.Ready) {
            // Before a link or a search result says where to go instead.
            if (_states[slot.key] !== undefined && typeof slot.item.restoreState === "function")
                slot.item.restoreState(_states[slot.key])
            delete _states[slot.key]
            host.pageLoaded(slot.key, slot.item)
            // The host decides what's seen: the page's own `visible: active`
            // would hide it before it has faded out.
            slot.item.visible = Qt.binding(() => slot.isCurrent || slot.leaving)
            if ("active" in slot.item)
                slot.item.active = Qt.binding(() => slot.isCurrent)
        }
        if (slot === _shownSlot) {
            _currentItem = slot.status === Loader.Ready ? slot.item : null
            _transition(_leavingSlot(), slot)
        }
        // The next preload waits a moment, so preloads never queue up.
        _schedulePreload()
    }

    function _leavingSlot() {
        for (const s of _slots) {
            if (s.leaving && s !== _shownSlot)
                return s
        }
        return null
    }

    function _transition(previous, slot) {
        if (!previous) {
            // The window's first page appears as it is.
            slot.appear()
            return
        }
        slot.prepareEnter(host.reduceMotion ? 0 : host.enterShift)
        _enterQueued = _enterQueued.filter(s => s !== slot).concat([slot])
        frameFallback.restart()
    }

    function _onFrame() {
        if (_buildQueued !== null) {
            const slot = _buildQueued
            _buildQueued = null
            if (slot === _shownSlot)
                slot.build()
            return
        }
        const entering = _enterQueued
        _enterQueued = []
        for (const slot of entering) {
            if (slot !== _shownSlot)
                continue
            for (const s of _slots) {
                if (s !== slot && s.leaving)
                    s.fadeOut()
            }
            slot.enter()
        }
    }

    // The frame the new page is first drawn in: the heavy one.
    Connections {
        target: host.Window.window
        enabled: host._waitingForFrame
        ignoreUnknownSignals: true
        function onFrameSwapped() { Qt.callLater(host._onFrame) }
    }
    // No frame comes while the window is hidden, minimized or covered.
    Timer {
        id: frameFallback
        interval: 100
        onTriggered: {
            if (host._waitingForFrame) {
                host._onFrame()
                if (host._waitingForFrame)
                    restart()
            }
        }
    }

    // What building and switching pages leaves behind, once all is still.
    QuietCollect {
        id: quietCollect
        objectName: "pageQuietCollect"
    }

    // ---- Idle preload ----
    on_WindowShownChanged: {
        if (_windowShown)
            _schedulePreload()
        else
            preloadTimer.stop()
    }
    function _schedulePreload() {
        if (live && _windowShown && !_preloadDone && preload.length > 0)
            preloadTimer.restart()
    }
    function _preloadNext() {
        if (!live || !_windowShown)
            return
        if (_waitingForFrame) {
            preloadTimer.restart()
            return
        }
        for (const key of preload) {
            const slot = _ensureSlot(key)
            if (slot && slot.status === Loader.Null) {
                slot.preload()
                return
            }
        }
        _preloadDone = true
    }
    Timer {
        id: preloadTimer
        objectName: "pagePreloadTimer"
        interval: host.preloadDelay
        onTriggered: host._preloadNext()
    }

    Component {
        id: slotComponent
        Loader {
            id: slot
            required property string key
            readonly property bool isCurrent: host.live && host.current === key
            // Still on screen: the page being left, until it has faded out.
            property bool leaving: false
            property bool preloading: false
            property real shift: 0

            width: host.width
            height: host.height
            visible: isCurrent || leaving
            z: isCurrent ? 1 : 0
            // A preload builds over several frames; a visit (or a preload
            // the user catches up with) finishes at once.
            asynchronous: !isCurrent
            transform: Translate { y: slot.shift }

            // Repeats: a page that was busy goes the next time.
            Timer {
                interval: host.unloadDelay
                repeat: true
                running: host.unload.indexOf(slot.key) >= 0 && slot.status === Loader.Ready
                    && !slot.isCurrent && !slot.leaving
                onTriggered: host._drop(slot)
            }

            function build() {
                if (status === Loader.Null)
                    setSource(host.sourceFor(key))
            }
            function preload() {
                if (status !== Loader.Null)
                    return
                preloading = true
                // Built inactive, so it starts nothing while out of view.
                setSource(host.sourceFor(key), { active: false })
            }
            function hold() {
                enterAnim.stop()
                if (status === Loader.Ready)
                    leaving = true
            }
            function appear() {
                exitAnim.stop()
                enterAnim.stop()
                leaving = false
                opacity = 1
                shift = 0
            }
            function prepareEnter(fromShift) {
                exitAnim.stop()
                enterAnim.stop()
                // Caught while fading out: it comes back from where it is.
                if (!leaving) {
                    opacity = 0
                    shift = fromShift
                }
                leaving = false
            }
            function enter() { enterAnim.restart() }
            function fadeOut() { exitAnim.restart() }

            onLoaded: host._slotReady(slot)
            onStatusChanged: if (status === Loader.Error) host._slotReady(slot)

            ParallelAnimation {
                id: enterAnim
                NumberAnimation {
                    target: slot
                    property: "opacity"
                    to: 1
                    duration: host.reduceMotion ? Theme.fadeFast : host.enterDuration
                    easing.type: Easing.OutCubic
                }
                NumberAnimation {
                    target: slot
                    property: "shift"
                    to: 0
                    duration: host.reduceMotion ? 0 : host.enterDuration + 40
                    easing.type: Easing.OutCubic
                }
            }
            NumberAnimation {
                id: exitAnim
                target: slot
                property: "opacity"
                to: 0
                duration: host.reduceMotion ? Theme.fadeFast : host.exitDuration
                easing.type: Easing.OutQuad
                onFinished: {
                    slot.leaving = false
                    slot.opacity = 1
                    slot.shift = 0
                }
            }
        }
    }
}
