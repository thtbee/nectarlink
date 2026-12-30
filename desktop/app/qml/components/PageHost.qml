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
// the others are hidden. The window is destroyed when it closes to the tray,
// and its pages with it, so the tray's memory is unchanged. The large ones
// (`unload`) are also dropped a few minutes after they're left; a page that
// says `keepBuilt`, or has a sheet open, stays. What it returns from
// `savedState()` is handed to the next one's `restoreState()`, so it opens
// where it was.
//
// A page comes from the way you went in the side bar (`order`): from below
// when it's further down there, and the one left goes up, not as far. Sharp
// text only sits on whole pixels and would tick on its way, so each page
// travels as one picture of itself, taken in the frame before the movement
// (the heavy one, with the new page there but too faint to see) and let go at
// its end. Lined up with the screen's pixels and with the page's background in
// it (`backgroundFor`), that's the same to the pixel as the page. A click in
// the middle of it all is answered from where each page is, as fast as it
// moves: also back to the one that's leaving. With reduced motion the two only
// fade into each other, as they are.
//
// A page that isn't built yet is built one frame after it's asked for: the
// click shows (the rail moves) before the page's work starts, and the old
// page stays on screen until the new one is ready.
//
// While a switch goes on nothing heavy starts: `switching` is true until a
// moment after the movement, and the next preload waits for its end. A page that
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
    // The pages' keys as the side bar has them, top to bottom. One that isn't
    // there (opened from Home) is just below Home, the first.
    property var order: []
    // The color behind a page, by key, where that's one color and nothing
    // shows through it; anything see-through where not (Hive's comb, Mica).
    property var backgroundFor: function (key) { return "transparent" }
    // The new page comes in fast and settles slowly, and the old one stays
    // nearly whole until the new one covers it: together they never cover less
    // than 93 % of what's behind them, so the comb doesn't shine through.
    property int enterDuration: 140
    property int exitDuration: 90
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
    // How long the switch really took so far, late frames and all. Every page
    // in it moves by one clock.
    property real _took: 0
    property bool _stepped: false
    // The old page is put away, and the new one's picture goes next.
    property bool _put: false
    // The newest page to come in is over the others.
    property int _top: 0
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
            _put = false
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
            _top = 0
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
        settleTimer.stop()
        _switching = true
        const previous = _shownSlot
        if (previous)
            mark("click", previous.key + ">" + slot.key)
        _stepped = false
        _shownSlot = slot
        slot.gone = false
        _currentItem = slot.status === Loader.Ready ? slot.item : null
        if (_buildQueued !== null && _buildQueued !== slot)
            _buildQueued = null
        _enterQueued = _enterQueued.filter(s => s !== previous)
        _passKeyboard(previous, slot)
        if (previous) {
            previous.hold()
            previous.settled = false
            previous.gone = !previous.leaving
        }
        if (slot.status === Loader.Ready || slot.status === Loader.Error) {
            _transition(_leavingSlot(), slot)
        } else if (slot.status === Loader.Loading) {
            // Being preloaded: it finishes now (no longer asynchronous),
            // and onLoaded starts the transition.
            mark("build", "")
        } else if (previous && previous.status === Loader.Ready && _windowShown) {
            // What's still moving goes on meanwhile.
            _buildQueued = slot
            frameFallback.restart()
        } else {
            slot.build()
        }
    }

    // ---- The keyboard ----
    // It goes along in the click: a key isn't for the page that's only still
    // seen. Back on a page, it's where it was there. The side bar and a dialog
    // keep it, and a page that takes it by itself has it already.
    function _passKeyboard(previous, slot) {
        const win = host.Window.window
        const has = win ? win.activeFocusItem : null
        const nobody = !has || has === win.contentItem
        if (!previous || (nobody ? !slot.keyed : !nowhere.activeFocus && !_in(previous, has)))
            return
        // Until the page is there, keys go nowhere.
        nowhere.forceActiveFocus()
        if (slot.status === Loader.Ready)
            _giveKeyboard(slot)
    }
    function _giveKeyboard(slot) {
        const item = slot.keyed
        if (item && item.visible && item.enabled)
            item.forceActiveFocus(slot.keyedBy)
        else
            slot.takeKeyboard()
    }
    function _in(slot, item) {
        for (let p = item; p; p = p.parent)
            if (p === slot) return true
        return false
    }
    Connections {
        target: host.Window.window
        function onActiveFocusItemChanged() {
            const item = host.Window.window.activeFocusItem
            const slot = host._shownSlot
            if (!slot || !item || !host._in(slot, item))
                return
            slot.keyed = item
            slot.keyedBy = item.focusReason !== undefined ? item.focusReason : Qt.OtherFocusReason
        }
    }
    Item {
        id: nowhere
        objectName: "pageKeysNowhere"
        Accessible.ignored: true
        Keys.onPressed: (event) => event.accepted = true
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
            if (nowhere.activeFocus)
                _giveKeyboard(slot)
            _transition(_leavingSlot(), slot)
        }
        // The next preload waits a moment, so preloads never queue up.
        _schedulePreload()
    }

    // The page the new one takes over from: one that was there, before one
    // that was going already.
    function _leavingSlot() {
        let going = null
        for (const s of _slots) {
            if (!s.leaving || s === _shownSlot)
                continue
            if (!s.goes)
                return s
            going = s
        }
        return going
    }

    // The page that's caught goes on top of the other: it's the one that takes
    // the clicks. As much of each as before shows through, so it isn't seen.
    function _change(under, over) {
        const seen = (1 - over.opacity) * under.opacity
        over.opacity = Math.min(1, over.opacity / Math.max(faint, 1 - seen))
        under.opacity = Math.max(faint, seen)
        under.z = ++_top
    }

    function _place(key) {
        const at = order.indexOf(key)
        return at >= 0 ? at : 0.5
    }

    function _transition(previous, slot) {
        if (!previous) {
            // The window's first page appears as it is.
            slot.appear()
            settleTimer.restart()
            return
        }
        const down = _place(slot.key) >= _place(previous.key) ? 1 : -1
        const caught = slot.leaving
        if (caught && slot.z < previous.z)
            _change(slot, previous)
        slot.prepareEnter(reduceMotion ? 0 : down * Theme.pageTravel)
        for (const s of _slots) {
            if (s.leaving) {
                s.prepareLeave(reduceMotion ? 0 : -down * Theme.leaveTravel)
                s.opacity = Math.min(s.opacity, 1 - faint)
            }
        }
        _took = 0
        _put = false
        if (caught) {
            // On screen already: it turns round in this very moment.
            _enterQueued = []
            fadeClock.start()
            return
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
        _took = 0
        fadeClock.start()
    }

    // One frame of the switch, `ms` after the one before.
    function _advance(ms) {
        const waiting = _waitingForFrame
        if (_put && !waiting) {
            _finish()
            return
        }
        if (!_stepped && !waiting && ms > 0) {
            _stepped = true
            mark("step", "")
        }
        const by = Math.min(ms, maxStep)
        _took += ms
        const enterFor = reduceMotion ? Theme.fadeFast : enterDuration
        const exitFor = reduceMotion ? Theme.fadeFast : exitDuration
        let still = true
        for (const s of _slots) {
            const entering = s === _shownSlot
            if (!(entering || s.leaving) || _enterQueued.indexOf(s) >= 0)
                continue
            s.ms += by
            const part = Math.min(1, s.ms / Math.max(1, entering || !s.goes ? enterFor : exitFor))
            // One that was coming in when a page that isn't built yet was
            // asked for goes on coming in until that one is there.
            if (entering || !s.goes)
                s.opacity = Math.min(1 - faint, 1 - (1 - s.fromOpacity) * Math.pow(1 - part, 4))
            else
                s.opacity = Math.max(faint, s.fromOpacity * (1 - Math.pow(part, 3)))
            const next = travel.step(s.shift - s.shiftTo, s.speed, by / 1000)
            const there = Math.abs(next.y) < 0.2 && Math.abs(next.v) < 12
            s.shift = there ? s.shiftTo : s.shiftTo + next.y
            s.speed = there ? 0 : next.v
            // One that has faded out is done wherever it is.
            if (part < 1 || (!there && !(s.leaving && s.goes)))
                still = false
        }
        if (waiting) {
            if (still)
                fadeClock.stop()
            return
        }
        // Where every frame is late, as without a graphics card, it doesn't
        // take more than twice its time.
        if (still || _took >= 2 * Math.max(enterFor, exitFor) + (reduceMotion ? 0 : 400)) {
            // The picture is the final one already. Putting the old page away
            // and drawing the new one as it is each cost most of a frame: one
            // after the other, neither is late.
            for (const s of _slots) {
                if (s.leaving)
                    s.appear()
            }
            if (_shownSlot.pictured) {
                _shownSlot.opacity = 1
                _shownSlot.shift = 0
                _shownSlot.speed = 0
                _put = true
            } else {
                _finish()
            }
        }
    }
    function _finish() {
        _put = false
        fadeClock.stop()
        _shownSlot.appear()
        _top = 0
        mark("end", "")
        settleTimer.restart()
    }
    // The curve the pages move on; they share one clock, so it never runs.
    MotionSpring {
        id: travel
        feel: Theme.springMove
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

    // A click on an empty place of the page that comes isn't one on the page
    // that goes, under it.
    Shield {
        anchors.fill: parent
        z: host._top - 0.5
        visible: host._top > 0 && host._shownSlot !== null && host._shownSlot.z === host._top
    }

    Component {
        id: slotComponent
        // A page and, while it moves, the picture of it.
        Picture {
            id: slot
            required property string key
            readonly property bool isCurrent: host.live && host.current === key
            readonly property alias status: loader.status
            readonly property alias item: loader.item
            // Still on screen: the page being left, until it has gone.
            property bool leaving: false
            // It's on its way out, not only waiting for the next one's build.
            property bool goes: false
            property bool preloading: false
            // Not on screen at all, and on it with the switch over.
            property bool gone: true
            property bool settled: false
            // Where the switch under way found it, how long ago, and how far
            // from its place it is, how fast, and where it's going.
            property real fromOpacity: 1
            property real ms: 0
            property real shift: 0
            property real speed: 0
            property real shiftTo: 0
            property bool pictured: false
            // What in it had the keyboard last, and how it got it.
            property Item keyed: null
            property int keyedBy: Qt.OtherFocusReason
            // Whatever of the page asks for it, or the page, for Tab to start in.
            function takeKeyboard() { loader.forceActiveFocus() }

            width: host.width
            height: host.height
            visible: isCurrent || leaving
            on: pictured
            background: pictured ? host.backgroundFor(key) : "transparent"
            transform: Translate { y: slot.shift }

            Loader {
                id: loader
                width: host.width
                height: host.height
                // A preload builds over several frames; a visit (or a preload
                // the user catches up with) finishes at once.
                asynchronous: !slot.isCurrent
                onLoaded: host._slotReady(slot)
                onStatusChanged: if (status === Loader.Error) host._slotReady(slot)
            }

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
                    loader.setSource(host.sourceFor(key))
            }
            function preload() {
                if (status !== Loader.Null)
                    return
                preloading = true
                // Built inactive, so it starts nothing while out of view.
                loader.setSource(host.sourceFor(key), { active: false })
            }
            function hold() {
                if (status === Loader.Ready)
                    leaving = true
            }
            // As it is when nothing moves: whole, in its place, and on screen
            // only if it's the current one.
            function appear() {
                leaving = false
                goes = false
                opacity = 1
                shift = 0
                speed = 0
                shiftTo = 0
                pictured = false
                z = 0
                gone = !isCurrent
            }
            function prepareEnter(from) {
                // Caught on its way out: it comes back from where it is.
                if (!leaving) {
                    opacity = host.faint
                    shift = from
                    speed = 0
                    z = ++host._top
                }
                leaving = false
                goes = false
                _set(0)
            }
            function prepareLeave(to) {
                if (goes) {
                    // Going already: it goes on.
                    return
                }
                goes = true
                _set(to)
            }
            function _set(to) {
                pictured = !host.reduceMotion
                shiftTo = to
                fromOpacity = opacity
                ms = 0
            }
        }
    }
}
