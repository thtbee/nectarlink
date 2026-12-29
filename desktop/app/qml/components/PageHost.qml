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
// the others are hidden. Switching crossfades the two pages. Nothing slides:
// sharp text only sits on whole pixels, so it ticked while the cards around it
// glided. One frame is drawn first with the new page there but too faint to
// see: the renderer's work for it is done in that frame, while nothing moves
// yet. The window is destroyed when it closes to the tray, and its pages with
// it, so the tray's memory is unchanged. The large ones (`unload`) are also dropped a few
// minutes after they're left; a page that says `keepBuilt`, or has a sheet
// open, stays. What it returns from `savedState()` is handed to the next one's
// `restoreState()`, so it opens where it was.
//
// A page that isn't built yet is built one frame after it's asked for: the
// click shows (the rail moves) before the page's work starts, and the old
// page stays on screen until the new one is ready.
//
// While a switch goes on nothing heavy starts: `switching` is true until a
// moment after the fade, and the next preload waits for its end. A page that
// has `settled` is told when that is (it's the current one, and still), to
// start what would show as a hitch; one that has `gone` when it's off the
// screen, which is later than `active` says.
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
    // Told how each switch goes, for the frame log: "click" with both pages,
    // "build" and "built" for one that isn't kept, "step" as it first changes,
    // "end" and "settled".
    property var mark: function (phase, pages) {}
    property var _states: ({})
    property bool reduceMotion: Theme.reduceMotion
    // The new page comes in fast and settles slowly, and the old one stays
    // nearly whole until the new one covers it: together they never cover less
    // than 93 % of what's behind them, so the comb doesn't shine through.
    property int enterDuration: 140
    property int exitDuration: 70
    // The most one frame moves a switch on: a late frame makes it a little
    // longer instead of making it jump.
    readonly property int maxStep: 25
    // There for the renderer, which leaves out what's under 0.001, and not for
    // the eye: less than half a step of an 8-bit colour. A page that's all but
    // opaque is kept this far from it too: at 0.999 the renderer sorts its
    // items anew, and that belongs in the first or the last frame.
    readonly property real faint: 0.0015

    // The current page, once it's built (null before).
    readonly property Item currentItem: _currentItem
    // A page was built (on a visit or a preload); it isn't active yet.
    signal pageLoaded(string key, Item item)

    function itemFor(key) {
        const slot = _slotFor(key)
        return slot && slot.status === Loader.Ready ? slot.item : null
    }
    // From the click until the new page has been still for a moment.
    readonly property bool switching: _switching
    // Keys of the pages kept, in the order they were first asked for.
    function keptKeys() { return _slots.map(slot => slot.key) }

    property Item _currentItem: null
    property Item _shownSlot: null
    property Item _buildQueued: null
    property var _enterQueued: []
    // How far the switch is, in ms. Every page in it moves by this one clock.
    property real _fadeMs: 0
    // And how long it really took so far, late frames and all.
    property real _fadeTook: 0
    property var _slots: []
    property bool _preloadDone: false
    property bool _switching: false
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
            fadeClock.stop()
            settleTimer.stop()
            _switching = false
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
        // A switch under way holds still until this page is ready to come in.
        fadeClock.stop()
        settleTimer.stop()
        _switching = true
        const previous = _shownSlot
        if (previous)
            mark("click", previous.key + ">" + slot.key)
        _shownSlot = slot
        slot.gone = false
        _currentItem = slot.status === Loader.Ready ? slot.item : null
        if (_buildQueued !== null && _buildQueued !== slot)
            _buildQueued = null
        _enterQueued = _enterQueued.filter(s => s !== previous)
        if (previous) {
            previous.hold()
            previous.settled = false
            previous.gone = !previous.leaving
        }
        if (slot.status === Loader.Ready || slot.status === Loader.Error) {
            _transition(previous, slot)
        } else if (slot.status === Loader.Loading) {
            // Being preloaded: it finishes now (no longer asynchronous),
            // and onLoaded starts the transition.
            mark("build", "")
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
            if ("gone" in slot.item)
                slot.item.gone = Qt.binding(() => slot.gone)
            if ("settled" in slot.item)
                slot.item.settled = Qt.binding(() => slot.settled)
            slot.item.visible = Qt.binding(() => slot.isCurrent || slot.leaving)
            if ("active" in slot.item)
                slot.item.active = Qt.binding(() => slot.isCurrent)
        }
        if (slot === _shownSlot) {
            mark("built", "")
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
            settleTimer.restart()
            return
        }
        slot.prepareEnter()
        for (const s of _slots) {
            if (s.leaving)
                s.opacity = Math.min(s.opacity, 1 - faint)
        }
        _enterQueued = _enterQueued.filter(s => s !== slot).concat([slot])
        frameFallback.restart()
    }

    function _onFrame() {
        if (_buildQueued !== null) {
            const slot = _buildQueued
            _buildQueued = null
            if (slot === _shownSlot) {
                mark("build", "")
                slot.build()
            }
            return
        }
        const entering = _enterQueued
        _enterQueued = []
        if (entering.indexOf(_shownSlot) < 0)
            return
        for (const s of _slots)
            s.fromOpacity = s.opacity
        _fadeMs = 0
        _fadeTook = 0
        fadeClock.restart()
    }

    // One frame of the switch, `ms` after the one before.
    function _advance(ms) {
        if (_fadeMs === 0 && ms > 0)
            mark("step", "")
        _fadeMs += Math.min(ms, maxStep)
        _fadeTook += ms
        const part = duration => duration > 0 ? Math.min(1, _fadeMs / duration) : 1
        const enterFor = reduceMotion ? Theme.fadeFast : enterDuration
        const exitFor = reduceMotion ? Theme.fadeFast : exitDuration
        const all = Math.max(enterFor, exitFor)
        // Where every frame is late, as without a graphics card, it doesn't
        // take more than twice its time.
        if (_fadeMs >= all || _fadeTook >= 2 * all) {
            // The picture is the final one already, so putting the old page
            // away and the new one's last sort cost a frame nobody sees.
            fadeClock.stop()
            for (const s of _slots) {
                if (s.leaving || s === _shownSlot)
                    s.appear()
            }
            mark("end", "")
            settleTimer.restart()
            return
        }
        for (const s of _slots) {
            if (s === _shownSlot)
                s.opacity = Math.min(1 - faint, 1 - (1 - s.fromOpacity) * Math.pow(1 - part(enterFor), 4))
            else if (s.leaving)
                s.opacity = Math.max(faint, s.fromOpacity * (1 - Math.pow(part(exitFor), 3)))
        }
    }
    FrameAnimation {
        id: fadeClock
        objectName: "pageFadeClock"
        onTriggered: host._advance(frameTime * 1000)
    }
    Timer {
        id: settleTimer
        interval: 100
        onTriggered: {
            host._switching = false
            host.mark("settled", "")
            if (host._shownSlot)
                host._shownSlot.settled = true
            host._schedulePreload()
        }
    }

    // The frame the new page is first drawn in, `faint`: the heavy one.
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
        // Its end asks for the next one.
        if (_switching)
            return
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
            // Not on screen at all, and on it with the switch over.
            property bool gone: true
            property bool settled: false
            // Where the switch under way found it.
            property real fromOpacity: 1

            width: host.width
            height: host.height
            visible: isCurrent || leaving
            z: isCurrent ? 1 : 0
            // A preload builds over several frames; a visit (or a preload
            // the user catches up with) finishes at once.
            asynchronous: !isCurrent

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
                if (status === Loader.Ready)
                    leaving = true
            }
            // As it is when nothing moves: whole, and on screen only if it's
            // the current one.
            function appear() {
                leaving = false
                opacity = 1
                gone = !isCurrent
            }
            function prepareEnter() {
                // Caught while fading out: it comes back from where it is.
                if (!leaving)
                    opacity = host.faint
                leaving = false
            }

            onLoaded: host._slotReady(slot)
            onStatusChanged: if (status === Loader.Error) host._slotReady(slot)
        }
    }
}
