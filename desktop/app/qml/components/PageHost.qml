// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The main window's pages.
//
// A page is built the first time it's shown. Once left, it's kept for
// `unloadDelay` ms, so going straight back to it is instant, and then
// unloaded to give its memory back; pages in `keep` stay while the window is
// open. An unloaded page comes back where it was: the host keeps the scroll
// of its `scrollViews`, and what its saveState() returns goes to its
// restoreState() once it's built again (after pageLoaded, so the window's
// wiring comes first; restoreState() returning false leaves the scroll as
// it is). A page with a sheet open, or whose keepLoaded() says it holds work
// that can't come back that way (a conversation open, an edit, a selection),
// stays and is asked again later.
//
// Only the current page is `active` (pages pause their timers, previews and
// watchers on it); the others are hidden. Switching crossfades the two
// pages, the new one rising a few pixels, and the movement starts on the
// first frame the new page is on screen, so building it never eats the
// animation. The window is destroyed when it closes to the tray, and its
// pages with it, so the tray's memory is unchanged.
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
    // Pages that are never unloaded, by key.
    property var keep: []
    // How long a page that was left stays loaded (ms); 0 keeps every page.
    property int unloadDelay: 3000
    property bool reduceMotion: Theme.reduceMotion
    // How far the new page rises as it fades in.
    property real enterShift: 8
    property int enterDuration: 200
    property int exitDuration: 100

    // The current page, once it's built (null before).
    readonly property Item currentItem: _currentItem
    // A page was built (on a visit or a preload); it isn't active yet.
    signal pageLoaded(string key, Item item)
    // A page that was left was unloaded.
    signal pageUnloaded(string key)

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
    // What unloaded pages had (scroll and their own state), by key.
    property var _saved: ({})
    // Keys shown at least once: a preload never builds them again.
    property var _shown: ({})
    // Scroll positions still to be put back: { view, y, tries }.
    property var _scrollRestores: []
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
            _shownSlot = null
            _currentItem = null
            _saved = {}
            _shown = {}
            _scrollRestores = []
            scrollRestoreTimer.stop()
            const dropped = _slots
            _slots = []
            for (const slot of dropped) {
                slot.leaving = false
                slot.destroy()
            }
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
        const previous = _shownSlot
        _shownSlot = slot
        slot.shown = true
        _shown[slot.key] = true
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

    // Called by a slot when its page is built (or failed to build).
    function _slotReady(slot) {
        slot.preloading = false
        if (slot.status === Loader.Ready) {
            host.pageLoaded(slot.key, slot.item)
            // The host decides what's seen: the page's own `visible: active`
            // would hide it before it has faded out.
            slot.item.visible = Qt.binding(() => slot.isCurrent || slot.leaving)
            if ("active" in slot.item)
                slot.item.active = Qt.binding(() => slot.isCurrent)
            _restore(slot.key, slot.item)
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

    // ---- Unloading pages that were left ----
    // Called by a slot's timer while it isn't shown.
    function _unload(slot) {
        if (!live || slot.isCurrent || slot === _shownSlot || slot.status !== Loader.Ready)
            return
        // Still fading out, or about to be built or shown: next time.
        if (slot.leaving || _buildQueued === slot || _enterQueued.indexOf(slot) >= 0)
            return
        const item = slot.item
        if (slot.openSheets > 0 || (typeof item.keepLoaded === "function" && item.keepLoaded()))
            return
        const views = Array.isArray(item.scrollViews) ? item.scrollViews : []
        const saved = { scroll: views.map(view => view ? view.contentY - view.originY : 0) }
        if (typeof item.saveState === "function")
            saved.page = item.saveState()
        _saved[slot.key] = saved
        _slots = _slots.filter(s => s !== slot)
        _scrollRestores = _scrollRestores.filter(r => views.indexOf(r.view) < 0)
        slot.destroy()
        host.pageUnloaded(slot.key)
        // The page's script objects go with the next collection.
        collectTimer.restart()
    }

    // A page built again after it was unloaded: give it back what it had.
    function _restore(key, item) {
        const saved = _saved[key]
        if (!saved)
            return
        delete _saved[key]
        if (saved.page !== undefined && typeof item.restoreState === "function"
                && item.restoreState(saved.page) === false)
            return
        const views = Array.isArray(item.scrollViews) ? item.scrollViews : []
        let added = false
        for (let i = 0; i < views.length && i < saved.scroll.length; i++) {
            if (views[i] && saved.scroll[i] > 0) {
                _scrollRestores = _scrollRestores.concat([{ view: views[i], y: saved.scroll[i], tries: 0 }])
                added = true
            }
        }
        if (added) {
            _applyScrollRestores()
            if (_scrollRestores.length > 0)
                scrollRestoreTimer.start()
        }
    }

    // A view's content can arrive over several frames (sections built in the
    // background, delegates sized as they're made), so each scroll is put back
    // until it fits, for at most a second, and left alone once the user
    // scrolls.
    function _applyScrollRestores() {
        const left = []
        for (const r of _scrollRestores) {
            const view = r.view
            if (!view || view.moving || view.dragging || r.tries >= 20)
                continue
            const max = Math.max(0, view.contentHeight - view.height)
            const y = Math.min(r.y, max)
            view.contentY = view.originY + y
            r.tries += 1
            if (y < r.y - 0.5)
                left.push(r)
        }
        _scrollRestores = left
        if (left.length === 0)
            scrollRestoreTimer.stop()
    }
    Timer {
        id: scrollRestoreTimer
        interval: 50
        repeat: true
        onTriggered: host._applyScrollRestores()
    }
    Timer {
        id: collectTimer
        interval: 250
        onTriggered: gc()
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
            // Visited already: built when it's asked for again.
            if (_shown[key] === true)
                continue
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
            // Shown at least once: only those are unloaded once left.
            property bool shown: false
            // Sheets open in the page (Sheet counts itself): it stays.
            property int openSheets: 0

            width: host.width
            height: host.height
            visible: isCurrent || leaving
            z: isCurrent ? 1 : 0
            // A preload builds over several frames; a visit (or a preload
            // the user catches up with) finishes at once.
            asynchronous: !isCurrent
            transform: Translate { y: slot.shift }

            // Unloads the page once it has been out of view for a while, and
            // asks again every `unloadDelay` while the page wants to stay.
            Timer {
                interval: Math.max(1, host.unloadDelay)
                repeat: true
                running: host.live && host.unloadDelay > 0 && slot.shown && !slot.isCurrent
                         && slot.status === Loader.Ready && host.keep.indexOf(slot.key) < 0
                onTriggered: host._unload(slot)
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
