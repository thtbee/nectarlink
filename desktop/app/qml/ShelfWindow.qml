// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The Shelf stays lightweight by using the shared clipboard history previews. It's
// made as it opens, and on Windows kept hidden for a while after (ShelfHost.qml),
// so anything it remembers while open is put back in putAway(). It takes focus
// when it opens and closes when focus goes elsewhere. Over a full-screen app it
// opens without focus instead (taking it can minimise a game) until a click into
// search or an edit needs the keyboard; while it has no focus, a click outside it
// closes it. A press outside closes it once the button comes up away from it,
// not as it goes down: dragging a file in from another app starts with one (#1324).
Window {
    id: shelfWin
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    objectName: "nectarShelf"

    title: qsTr("NectarLink Shelf")
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        | (noActivate ? Qt.WindowDoesNotAcceptFocus : 0)
    color: "transparent"
    visible: false

    // Opened over a full-screen app: shown without taking focus. Read once as it
    // opens, so nothing changes the window on its way out.
    property bool noActivate: false
    // It asked for focus and Windows said no, so it never hears focus leave.
    property bool focusRefused: false
    // Without focus, losing it can't close the Shelf: the app watches for a click
    // outside it instead.
    readonly property bool watchOutside: visible && !closing && !active && !heldAway
        && !autoClosePending
        && (noActivate || focusRefused || keptByDrop)
        && !keepOpen && !nativeDragActive && !nativeFocusGrabSupported
    onWatchOutsideChanged: outsideWatchSync.restart()

    readonly property bool compositorPlacesWindow: Qt.platform.pluginName.startsWith("wayland")
    property rect edgeZone: Qt.rect(0, 0, 0, 0)
    property bool edgeOnLeft: false
    readonly property bool edgeOpened: edgeZone.width > 0
    // Opened by the hover trigger, it closes when the pointer leaves it and the
    // trigger. Once it takes focus (a click in the search box), it closes like
    // a Shelf opened any other way, so typing doesn't depend on the pointer.
    readonly property bool edgeCanDismiss: edgeOpened && !wasActive && !keepOpen && !nativeDragActive
        && !anyMenuOpen && !headerMove.active && !resizeGrip.pressed
    // A menu or a sheet is open over it: Escape, Ctrl+F and the way out at the
    // edge are that one's until it closes.
    readonly property bool anyMenuOpen: deviceMenu.opened || clipMenu.opened || sendClipMenu.opened
        || incognitoMenu.opened || clearMenu.opened || clearSheet.opened || editSheet.opened
    property bool trackingGeometry: false
    property bool geometryDirty: false
    readonly property var controls: JSON.parse(Preferences.shelfControls || "{}")
    // Overrideable in tests so the timer fires in milliseconds instead of seconds (#1344).
    property int autoCloseMs: Math.max(0, Number(controls.autoCloseSeconds) || 0) * 1000
    readonly property bool autoClosePending: autoCloseTimer.running
    readonly property bool showClipDevice: controls.showClipDevice !== false
    readonly property bool pinnedCollapsed: Boolean(controls.pinnedCollapsed)
    readonly property bool pasteOnDoubleClick: controls.pasteOnDoubleClick !== false
    // ---- A clip of several lines, opened in place (#1695) ----
    // One at a time: the clip that's open, the one closing for it, and how far
    // that has come. What the two add to the list's length is kept here and not
    // in their rows, which are only there near what's on screen (#1391) and are
    // made again with every change to the history.
    property string openClip: ""
    property string closingClip: ""
    // Neither of them for a moment, while the two change places.
    property string heldClip: ""
    property real openStep: 1
    property real openHeight: 0
    property real closingHeight: 0
    // Where the open clip's own text is scrolled to.
    property real openScroll: 0
    readonly property real openExtra: openClip.length > 0 ? openHeight * openStep : 0
    readonly property real closingExtra: closingClip.length > 0 ? closingHeight * (1 - openStep) : 0
    readonly property int openPlace: recentPlaceOf(openClip)
    readonly property int closingPlace: recentPlaceOf(closingClip)
    // Clips are opening and closing: that moves the list itself, step by step,
    // so its rows are where it has them.
    property bool clipMoving: false
    // How far the list scrolls while it opens or closes, and from which step.
    property real openShift: 0
    property real openShifted: 0
    property real openFrom: 0
    // The clip tapped last: { key, id, part, open, time, x, y }.
    property var lastTap: null

    // What's on the clipboard now, with no history to come from, has no ID.
    function clipKey(clip) {
        return !clip ? "" : clip.id ? String(clip.id) : "live"
    }

    function severalLines(clip) {
        return Boolean(clip) && clip.kind !== "image" && /[\n\r\u2028\u2029]/.test(String(clip.text || "").trim())
    }

    function lineCount(text) {
        return (String(text || "").trim().match(/\r\n|[\n\r\u2028\u2029]/g) || []).length + 1
    }

    function recentPlaceOf(key) {
        return key.length > 0 && recentPlaces[key] !== undefined ? recentPlaces[key] : -1
    }

    function extraOf(key) {
        return key.length === 0 ? 0 : key === openClip ? openExtra : key === closingClip ? closingExtra : 0
    }

    // Where a clip is in the list, top to bottom, or -1 while it isn't shown
    // (another filter, or under the folded Pinned).
    function clipPlace(key) {
        return (pinnedCollapsed ? [] : visiblePinnedClips).concat(visibleRecentClips, visibleLiveClips)
            .findIndex(clip => clipKey(clip) === key)
    }

    // Opens the clip `key`, or closes the open one for "". `row` is the row
    // that was used: it stays where it is on screen, unless it or its text
    // wouldn't be in sight then.
    function setOpenClip(key, row) {
        if (key === openClip)
            return
        cancelAutoClose()
        clipMoving = true
        openAnim.stop()
        contentFlick.cancelFlick()
        const was = openClip
        const wasExtra = openExtra
        const kept = extraOf(key)
        // What the clips that close take from the list, in all and above the row.
        const going = [openClip, closingClip].filter(other => other.length > 0 && other !== key)
            .map(other => ({ key: other, place: clipPlace(other), extra: extraOf(other) }))
            .filter(other => other.place >= 0)
        const less = (clips) => clips.reduce((sum, other) => sum + other.extra, 0)
        const place = row ? clipPlace(row.key) : -1
        const gone = less(going.filter(other => row && other.key !== row.key && other.place < place))
        // Where the list has it: it may be on its way there.
        let top = 0
        for (let item = row; item && item !== contentFlick.contentItem; item = item.parent)
            top += item.y

        openScroll = 0
        openHeight = 0
        openShift = 0
        // In this order the text of both stays as it is, with where it's scrolled to.
        heldClip = key
        closingClip = was
        openClip = key
        heldClip = ""
        // Its row has set openHeight by now. One that was still closing opens
        // from where it had come to.
        const from = key.length > 0 && openHeight > 0 ? Math.min(1, kept / openHeight) : 0
        closingHeight = from < 1 ? wasExtra / (1 - from) : 0
        openStep = from
        openFrom = from
        openShifted = 0

        if (row) {
            const view = contentFlick.height
            const rowTop = top - gone
            const rowBottom = rowTop + clipRowHeight + (row.key === key ? openHeight : 0)
            let target = Math.max(contentFlick.contentY - gone, rowBottom + clipRowGap - view)
            target = Math.min(target, rowTop - clipRowGap)
            const length = cardsColumn.implicitHeight - less(going) - kept + (key.length > 0 ? openHeight : 0)
            target = Math.max(0, Math.min(target, length - view))
            openShift = target - contentFlick.contentY
        }
        if (Theme.reduceMotion || from >= 1) {
            openStep = 1
            clipSettled()
        } else {
            openAnim.start()
        }
    }

    onOpenStepChanged: {
        if (openShift === 0 || openFrom >= 1)
            return
        // By what's new since the last step, so scrolling meanwhile still counts.
        const at = openShift * (openStep - openFrom) / (1 - openFrom)
        contentFlick.contentY = Math.max(0, contentFlick.contentY + at - openShifted)
        openShifted = at
    }

    function clipSettled() {
        clipMoving = false
        openShift = 0
        closingClip = ""
        closingHeight = 0
    }

    // Its clip is gone, or has other text now.
    function forgetOpenClip() {
        openAnim.stop()
        openShift = 0
        openClip = ""
        openStep = 1
        clipSettled()
    }

    NumberAnimation {
        id: openAnim
        objectName: "shelfOpenClip"
        target: shelfWin
        property: "openStep"
        to: 1
        duration: Theme.fadeNormal
        easing.type: Easing.OutCubic
        onFinished: shelfWin.clipSettled()
    }

    // A tap opens or closes a clip that doesn't show whole. That can move the list, so a
    // second quick tap in the same place may meet another row, or this clip's
    // text (`part`): it's still a double tap, on the clip that was tapped first.
    function tapClip(clip, row, part, at) {
        const now = Date.now()
        const first = lastTap
        const key = clipKey(clip)
        lastTap = null
        if (first && (first.key !== key || first.part !== part) && now - first.time <= Qt.styleHints.mouseDoubleClickInterval
                && Math.abs(at.x - first.x) <= 8 && Math.abs(at.y - first.y) <= 8) {
            setOpenClip(first.open, null)
            pasteHistoryClip(first.id)
            return
        }
        lastTap = { key: key, id: clip.id || "", part: part, open: openClip, time: now, x: at.x, y: at.y }
        if (row.opens)
            setOpenClip(openClip === key ? "" : key, row)
    }

    // The first tap opened or closed it: that's undone, a double tap only pastes.
    function doubleTapClip(clip) {
        if (lastTap && lastTap.key === clipKey(clip))
            setOpenClip(lastTap.open, null)
        lastTap = null
        pasteHistoryClip(clip.id || "")
    }

    onPinnedCollapsedChanged: {
        if (pinnedCollapsed && historyList) {
            historyList.draggingId = ""
            historyList.dropBeforeId = ""
        }
    }

    function setPinnedCollapsed(collapsed) {
        const nextValue = Boolean(collapsed)
        if (nextValue === pinnedCollapsed)
            return
        const next = Object.assign({}, controls)
        next.pinnedCollapsed = nextValue
        Preferences.saveShelfControls(JSON.stringify(next))
    }

    function togglePinnedCollapsed() {
        setPinnedCollapsed(!pinnedCollapsed)
    }
    onAutoCloseMsChanged: {
        if (!autoCloseTimer.running)
            return
        if (autoCloseMs <= 0) {
            autoCloseTimer.stop()
            dismiss()
        } else {
            autoCloseTimer.restart()
        }
    }

    readonly property int preferredMinWidth: 300
    readonly property int preferredMinHeight: 420
    minimumWidth: preferredMinWidth
    minimumHeight: preferredMinHeight
    maximumWidth: 900
    maximumHeight: 1200
    readonly property int firstWidth: 440
    readonly property int firstHeight: 620
    width: firstWidth
    height: firstHeight

    function clampGeometry(rect, area) {
        const w = Math.min(area[2], Math.max(Math.min(preferredMinWidth, area[2]), Math.min(maximumWidth, rect[2])))
        const h = Math.min(area[3], Math.max(Math.min(preferredMinHeight, area[3]), Math.min(maximumHeight, rect[3])))
        return [Math.max(area[0], Math.min(rect[0], area[0] + area[2] - w)),
            Math.max(area[1], Math.min(rect[1], area[1] + area[3] - h)), w, h]
    }

    function restoreGeometry() {
        const remembered = JSON.parse(Preferences.shelfGeometry || "null")
        const candidate = remembered || [0, 0, 0, 0]
        const area = JSON.parse(edgeOpened
            ? ClipboardOverlays.shelfWorkArea(0, 0, 0, 0)
            : ClipboardOverlays.shelfWorkArea(...candidate))
        if (area[2] <= 0 || area[3] <= 0)
            return
        const w = remembered ? remembered[2] : firstWidth
        const h = remembered ? remembered[3] : firstHeight
        let rect = remembered || [area[0] + area[2] - w - 12, area[1] + Math.round((area[3] - h) / 2), w, h]
        if (edgeOpened)
            rect = [edgeOnLeft ? edgeZone.x : edgeZone.x + edgeZone.width - Math.min(w, area[2]),
                edgeZone.y + Math.round((edgeZone.height - h) / 2), w, h]
        place(clampGeometry(rect, area))
    }

    function place(rect) {
        minimumWidth = Math.min(preferredMinWidth, rect[2])
        minimumHeight = Math.min(preferredMinHeight, rect[3])
        width = rect[2]
        height = rect[3]
        if (!compositorPlacesWindow) {
            x = rect[0]
            y = rect[1]
        }
    }

    function scheduleGeometrySave() {
        if (trackingGeometry && !closing) {
            geometryDirty = true
            geometryTimer.restart()
        }
    }

    function saveGeometry() {
        if (!geometryDirty)
            return
        geometryTimer.stop()
        trackingGeometry = false
        const area = JSON.parse(ClipboardOverlays.shelfWorkArea(x, y, width, height))
        if (!compositorPlacesWindow && area[2] > 0 && area[3] > 0)
            place(clampGeometry([x, y, width, height], area))
        Preferences.saveShelfGeometry(compositorPlacesWindow ? 0 : x,
            compositorPlacesWindow ? 0 : y, width, height)
        geometryDirty = false
        trackingGeometry = true
        syncOutsideWatch()
    }

    function fitCurrentWorkArea() {
        if (!trackingGeometry || compositorPlacesWindow || closing)
            return
        const area = JSON.parse(ClipboardOverlays.shelfWorkArea(x, y, width, height))
        if (area[2] <= 0 || area[3] <= 0)
            return
        const rect = clampGeometry([x, y, width, height], area)
        if (rect[0] !== x || rect[1] !== y || rect[2] !== width || rect[3] !== height)
            place(rect)
    }

    onXChanged: scheduleGeometrySave()
    onYChanged: scheduleGeometrySave()
    onWidthChanged: {
        if (visible)
            placingTimer.restart()
        scheduleGeometrySave()
    }
    onHeightChanged: {
        if (visible)
            placingTimer.restart()
        scheduleGeometrySave()
    }

    readonly property size desktopWorkSize: Qt.size(Screen.desktopAvailableWidth, Screen.desktopAvailableHeight)
    onDesktopWorkSizeChanged: Qt.callLater(fitCurrentWorkArea)
    Connections {
        target: Qt.application
        function onScreensChanged() { Qt.callLater(shelfWin.fitCurrentWorkArea) }
    }

    Timer {
        id: geometryTimer
        interval: 400
        onTriggered: {
            if (headerMove.active || resizeGrip.pressed)
                restart()
            else
                shelfWin.saveGeometry()
        }
    }

    function copyHistoryClip(id) {
        cancelAutoClose()
        if (ClipboardOverlays.copyClipboardHistory(id) && controls.closeOnCopy && !keepOpen)
            dismiss()
    }

    function pasteHistoryClip(id) {
        cancelAutoClose()
        const clipId = id ? String(id) : ""
        if (!pasteOnDoubleClick) {
            if (clipId.length > 0)
                copyHistoryClip(clipId)
            else
                ClipboardOverlays.activateShelfItem("clip", "copy", "")
            return
        }
        const outcome = ClipboardOverlays.pasteClipboardHistory(clipId)
        if (outcome === "pasted" && !keepOpen)
            dismiss()
        else if (outcome === "copied" && controls.closeOnCopy && !keepOpen)
            dismiss()
    }

    property bool keepOpen: false
    property bool wasActive: false
    property bool closing: false
    property bool nativeDragActive: false
    property var draggingClip: null
    property bool deviceDropHover: false
    property bool nativeFocusGrabSupported: false
    // A press outside it is still held: it may be a file on its way in.
    property bool heldAway: false
    // Something was dropped on it during that press.
    property bool droppedWhileHeld: false
    // It stayed open for that drop, without focus, so a click outside closes it.
    property bool keptByDrop: false
    property string filter: "all"
    property var selectedClip: null
    readonly property var visiblePinnedClips: filter === "files" ? [] : pinnedClips.filter(clipMatches)
    readonly property var visibleRecentClips: filter === "files" ? [] : recentClips.filter(clipMatches)
    readonly property int clipRowHeight: 54
    readonly property int clipRowGap: 6
    readonly property var visibleLiveClips: filter === "files" || !liveClip ? [] : [liveClip].filter(clipMatches)

    // ---- The rows of the lists above ----
    // Each clip keeps its row while it's in a list, so what stays moves and
    // only what's new comes in (ShelfClipRows). A row reads its clip here.
    property var clipsByKey: ({})
    // The recent clips' places in their list, top to bottom.
    property var recentPlaces: ({})
    // The clips that have only just come, with their number among them.
    property var newClips: ({})
    // The filter and the search the lists were last filled for.
    property string filledFor: ""
    property string filledFilter: ""

    // Everything is being laid out anew: rows take their places at once
    // (Glide, HeightEdge). So it is before the first frame, as its size
    // changes, and for another filter or a letter in search.
    readonly property bool placing: !drawn || closing || placingTimer.running
    Timer {
        id: placingTimer
        interval: 140
    }

    onVisiblePinnedClipsChanged: {
        if (historyList) {
            historyList.draggingId = ""
            historyList.dropBeforeId = ""
        }
        fillRows()
    }
    onVisibleRecentClipsChanged: fillRows()
    onVisibleLiveClipsChanged: fillRows()

    function fillRows() {
        // Before the lists are there, as it's made.
        if (!recentRows.view)
            return
        noteFill()
        const known = clipsByKey
        const clips = {}
        for (const clip of history)
            clips[clipKey(clip)] = clip
        if (liveClip)
            clips[clipKey(liveClip)] = liveClip
        // A row that's going still says what it did.
        if (!placing) {
            for (const model of [pinnedRows, recentRows, liveRows]) {
                for (let i = 0; i < model.count; i++) {
                    const key = model.idAt(i)
                    if (clips[key] === undefined && known[key] !== undefined)
                        clips[key] = known[key]
                }
            }
        }
        const fresh = {}
        if (!placing) {
            let news = 0
            for (const clip of visiblePinnedClips) {
                if (pinnedRows.indexOfId(clipKey(clip)) < 0)
                    fresh[clipKey(clip)] = news++
            }
            for (const clip of visibleRecentClips) {
                if (recentPlaces[clipKey(clip)] === undefined)
                    fresh[clipKey(clip)] = news++
            }
            for (const clip of visibleLiveClips)
                fresh[clipKey(clip)] = news++
        }
        newClips = fresh
        clipsByKey = clips
        pinnedRows.follow(visiblePinnedClips.map(clipKey), placing ? null : key => true)
        liveRows.follow(visibleLiveClips.map(clipKey), placing ? null : key => true)

        // Those in sight are seen going. From where they were, so before the
        // others have their new places.
        const was = recentPlaces
        const places = {}
        visibleRecentClips.forEach((clip, i) => { places[clipKey(clip)] = i })
        const going = key => {
            const y = recentRoom.startsAt + recentRowY(was[key]) - contentFlick.contentY
            return places[key] === undefined && y < contentFlick.height && y + clipRowHeight > 0
        }
        recentRows.follow(recentRows.keys().filter(key => places[key] !== undefined), placing ? null : going)
        recentPlaces = places
        recentWanted = {}
        wantRecentRows()
        newClips = {}
    }

    // Another filter or search is another list in the same place.
    function noteFill() {
        const wanted = filter + "\n" + pickerAndSearch.search.query
        if (wanted === filledFor)
            return
        if (filter !== filledFilter && !placing) {
            const further = filterKeys.indexOf(filter) > filterKeys.indexOf(filledFilter)
            const mirrored = Qt.application.layoutDirection === Qt.RightToLeft
            contentGlide.come((further !== mirrored ? 1 : -1) * Theme.pageTravel, 0)
        }
        filledFor = wanted
        filledFilter = filter
        placingTimer.restart()
        contentFlick.contentY = 0
    }
    readonly property var filterKeys: ["all", "text", "links", "images", "files"]

    // The recent clips a page at a time (#1391): only the pages at or near
    // what's on screen have rows, so opening the Shelf, a filter or a letter
    // in search costs the same however long the history is. Once made, a
    // page's rows stay until the clips change.
    readonly property int recentPageRows: 8
    property var recentWanted: ({})

    function recentRowY(place) {
        return place * (clipRowHeight + clipRowGap)
            + (openPlace >= 0 && openPlace < place ? openExtra : 0)
            + (closingPlace >= 0 && closingPlace < place ? closingExtra : 0)
    }
    function recentPageAt(y) {
        return Math.floor(y / (recentPageRows * (clipRowHeight + clipRowGap)))
    }
    function wantRecentRows() {
        const last = Math.min(recentRoom.lastNear, recentPageAt(recentRowY(visibleRecentClips.length - 1)))
        for (let page = Math.max(0, recentRoom.firstNear); page <= last; page++)
            recentWanted[page] = true
        const keys = []
        for (const page of Object.keys(recentWanted).map(Number).sort((a, b) => a - b)) {
            for (const clip of visibleRecentClips.slice(page * recentPageRows, (page + 1) * recentPageRows))
                keys.push(clipKey(clip))
        }
        recentRows.follow(keys, key => false)
    }
    // Its row has gone, and what it said with it.
    function forgetClip(key) {
        if (history.findIndex(clip => clipKey(clip) === key) < 0 && !(liveClip && clipKey(liveClip) === key))
            delete clipsByKey[key]
    }

    ShelfClipRows {
        id: pinnedRows
        onGone: (key) => shelfWin.forgetClip(key)
    }
    ShelfClipRows {
        id: recentRows
        onGone: (key) => shelfWin.forgetClip(key)
    }
    ShelfClipRows {
        id: liveRows
        onGone: (key) => shelfWin.forgetClip(key)
    }

    // The room a clip's row has in its list. The row in it is made at once,
    // or between frames.
    component ClipSlot: Item {
        id: slot
        required property string rid
        property Component row: null
        property bool later: false
        property bool moves: true
        // Its number among the clips that have just come, or undefined.
        property var fresh: undefined
        readonly property Glide glide: Glide {
            item: slot
            moves: slot.moves
        }
        function leave(then) { glide.leave(then) }
        Component.onCompleted: {
            if (fresh !== undefined)
                glide.come(0, Theme.rowTravel, Theme.stagger(fresh))
        }
        Loader {
            property string key: slot.rid
            asynchronous: slot.later
            sourceComponent: slot.row
        }
    }
    // What stands between the clips moves with them.
    component ListGlide: Glide {
        comes: true
    }
    // The list got shorter and went back by `y`, with what's in it in new places.
    function listMoved(y) {
        for (const view of [recentView, liveView]) {
            for (let i = 0; i < view.count; i++) {
                const slot = view.itemAt(i)
                if (slot)
                    slot.glide.shift(0, y)
            }
        }
        for (const glide of [pinnedGlide, recentGlide, liveGlide, emptyGlide])
            glide.shift(0, y)
    }
    readonly property bool canReorder: visiblePinnedClips.length > 1
    // The clips as plain objects, read again whenever the model's rows change.
    readonly property var history: holdsClips && ClipboardHistory.revision >= 0 ? ClipboardHistory.items() : []
    // Not while it's put away: no clip stays in a hidden window, and none is
    // read again for one while the history changes.
    property bool holdsClips: true
    readonly property var historyPolicy: JSON.parse(ClipboardOverlays.clipboardHistoryPolicy || "{}")
    // Timed incognito (#1611): when it ends, in Unix seconds, or 0; and the
    // whole minutes left, at least one, kept current while it shows.
    readonly property real incognitoUntil: Boolean(historyPolicy.incognito) ? Number(historyPolicy.until || 0) : 0
    property real incognitoNow: Date.now()
    readonly property int incognitoMinutesLeft: incognitoUntil > 0
        ? Math.max(1, Math.ceil((incognitoUntil * 1000 - incognitoNow) / 60000)) : 0
    // Counted from now as soon as it starts: the timer's last tick can be
    // seconds old, which showed an hour as 61 min.
    onIncognitoUntilChanged: incognitoNow = Date.now()
    Timer {
        interval: 10000
        repeat: true
        running: shelfWin.visible && shelfWin.incognitoUntil > 0
        triggeredOnStart: true
        onTriggered: shelfWin.incognitoNow = Date.now()
    }
    // How long incognito lasts, picked when it's turned on from the Shelf.
    function incognitoEntries() {
        return [
            { key: "15", label: qsTr("For 15 minutes") },
            { key: "60", label: qsTr("For 1 hour") },
            { key: "0", label: qsTr("Until I turn it off") }
        ]
    }

    // Where a clip came from, worded as Home words it (#1280): the device it
    // came from, or the devices this PC sent it to. The bare name read as
    // where it was copied, so a clip copied here showed a phone. What's on
    // the clipboard now, with no history to come from, says nothing.
    function clipSource(clip) {
        if (!clip || !clip.id)
            return ""
        if (clip.incoming)
            return clip.deviceName ? qsTranslate("HomePage", "From %1").arg(clip.deviceName)
                                   : qsTranslate("HomePage", "From phone")
        return clip.deviceName ? qsTranslate("HomePage", "Sent to %1").arg(clip.deviceName)
                               : qsTranslate("HomePage", "From this PC")
    }
    readonly property var pinnedClips: history.filter(clip => clip.pinned)
    readonly property var recentClips: history.filter(clip => !clip.pinned)
    readonly property var liveClip: holdsClips && history.length === 0 && ShelfItems.currentClip
        && !ShelfItems.currentClip.id ? ShelfItems.currentClip : null
    // An open clip that was deleted, or edited to one line, is open no more.
    property string openText: ""
    onOpenClipChanged: openText = textOf(openClip)
    onHistoryChanged: {
        if (openClip.length === 0 || openClip === "live")
            return
        const text = textOf(openClip)
        if (text !== openText && !severalLines(history.find(clip => clipKey(clip) === openClip)))
            forgetOpenClip()
        else
            openText = text
    }
    function textOf(key) {
        const clip = history.find(clip => clipKey(clip) === key)
        return clip && clip.kind !== "image" ? String(clip.text || "") : ""
    }
    readonly property string liveText: liveClip ? String(liveClip.text || "") : ""
    onLiveTextChanged: if (openClip === "live") forgetOpenClip()
    readonly property bool historyEmpty: visiblePinnedClips.length === 0 && visibleRecentClips.length === 0
        && visibleLiveClips.length === 0

    // Whether a press on a card that moved to `mouse` takes the card along, out
    // of the Shelf. A finger going up or down scrolls instead.
    function dragsOut(mouse, from) {
        const dx = mouse.x - from.x
        const dy = mouse.y - from.y
        return dx * dx + dy * dy > 64
            && (mouse.source === Qt.MouseEventNotSynthesized || Math.abs(dx) > Math.abs(dy))
    }

    // A text clip on its row's one line. Only its start, which is all the row
    // has room for: a long clip isn't laid out whole to show that (#1391).
    function clipLine(text) {
        return String(text || "").slice(0, 2000).replace(/\s*\n\s*/g, " ").slice(0, 300)
    }

    function matches(value) {
        return pickerAndSearch.search.query.length === 0 || String(value || "").toLocaleLowerCase().includes(pickerAndSearch.search.query)
    }

    function clipType(clip) {
        if (clip.kind === "image")
            return "images"
        return /^https?:\/\/\S+$/i.test(String(clip.text || "").trim()) ? "links" : "text"
    }

    function clipMatches(clip) {
        const type = clipType(clip)
        return (filter === "all" || filter === type)
            && (matches(clip.text) || (showClipDevice && matches(clip.deviceName))
                || (type === "images" && matches(qsTranslate("HomePage", "Image"))))
    }

    function syncOutsideWatch() {
        ClipboardOverlays.setShelfWatchingOutside(watchOutside)
    }

    function activate() {
        requestActivate()
        activationCheck.restart()
    }

    function checkActivation() {
        if (visible && !closing && !active && !wasActive)
            focusRefused = true
    }

    // Takes focus when the keyboard is needed (search, editing a clip), which
    // also lets Esc close it.
    function promote() {
        if (!noActivate && !focusRefused)
            return
        noActivate = false
        focusRefused = false
        activate()
    }

    function cancelAutoClose() {
        autoCloseTimer.stop()
    }

    function closeOnFocusLoss() {
        if (closing || keepOpen || nativeDragActive)
            return
        if (autoCloseMs > 0)
            autoCloseTimer.restart()
        else
            dismiss()
    }

    // Focus went elsewhere, or a click outside it while it had none. With a
    // button still down it waits to see where that press lets go.
    function pressedAway() {
        if (closing || heldAway || keepOpen || nativeDragActive || nativeFocusGrabSupported)
            return
        if (ClipboardOverlays.shelfPointerHeld()) {
            droppedWhileHeld = false
            heldAway = true
        } else {
            closeOnFocusLoss()
        }
    }

    // While the press is held, and while a drag is still over it (the drop
    // lands just after the button comes up), nothing changes.
    function checkHeldAway() {
        if (!heldAway || ClipboardOverlays.shelfPointerHeld() || shelfDropArea.containsDrag || deviceDropHover)
            return
        heldAway = false
        if (active || keepOpen)
            return
        if (droppedWhileHeld)
            keptByDrop = true
        else
            closeOnFocusLoss()
    }

    function acceptDrop(urls, text) {
        acceptDropToDevices(urls, text, null)
    }

    function acceptDropToDevices(urls, text, deviceIds) {
        if (heldAway)
            droppedWhileHeld = true
        else if (autoClosePending) {
            cancelAutoClose()
            if (!active && !keepOpen)
                keptByDrop = true
        }
        if (urls.length > 0 || text.trim().length > 0)
            queueSendToPhone(urls, text, "", "", deviceIds)
    }

    function dismiss() {
        if (closing)
            return
        cancelAutoClose()
        closing = true
        saveGeometry()
        commitPendingSend()
        ClipboardOverlays.closeShelf()
    }

    function startClipDrag(clip) {
        if (!clip || closing || nativeDragActive)
            return
        draggingClip = clip
        nativeDrag("clip", clip.id || "", clip.text || "")
    }

    function nativeDrag(kind, id, text) {
        if (closing || nativeDragActive)
            return
        // Unwind MouseArea/DragHandler pointer delivery before starting the
        // nested OS drag loop so a concurrent Shelf refresh cannot destroy the
        // delegate mid-delivery (#1143, #1354). Mark active immediately so a
        // focus change or second drag cannot slip in before the deferred call.
        nativeDragActive = true
        Qt.callLater(shelfWin.runNativeDrag, kind, id, text)
    }

    function runNativeDrag(kind, id, text) {
        if (closing) {
            nativeDragActive = false
            draggingClip = null
            deviceDropHover = false
            return
        }
        try {
            ClipboardOverlays.startShelfDrag(kind, id, text)
        } finally {
            nativeDragActive = false
            draggingClip = null
            deviceDropHover = false
        }
    }

    // Maps a drop position among the currently visible pinned clips onto the
    // single canonical pinned order, leaving hidden pins in their relative spots (#1393).
    function movePinnedBeforeVisible(movedId, visibleBeforeId) {
        const visible = visiblePinnedClips
        const fromIndex = visible.findIndex(clip => clip.id === movedId)
        if (fromIndex < 0)
            return
        const currentNext = visible[fromIndex + 1]
        if (visibleBeforeId === (currentNext ? currentNext.id : ""))
            return
        if (visibleBeforeId.length > 0) {
            ClipboardOverlays.movePinnedClipboardHistory(movedId, visibleBeforeId)
            return
        }
        const lastVisible = visible[visible.length - 1]
        const lastAllIndex = pinnedClips.findIndex(clip => clip.id === lastVisible.id)
        const afterLast = lastAllIndex >= 0 ? pinnedClips[lastAllIndex + 1] : null
        ClipboardOverlays.movePinnedClipboardHistory(movedId, afterLast ? afterLast.id : "")
    }

    function moveClip(clipId, offset) {
        const visible = visiblePinnedClips
        const index = visible.findIndex(clip => clip.id === clipId)
        if (index < 0)
            return
        const destination = index + offset
        if (destination < 0 || destination >= visible.length)
            return
        const before = visible[destination + (offset > 0 ? 1 : 0)]
        movePinnedBeforeVisible(clipId, before ? before.id : "")
    }

    property bool justDropped: false
    property bool undoPending: false
    property bool undoCancelled: false
    property var pendingUrls: []
    property string pendingText: ""
    property string pendingLabel: ""
    /// An image clip waiting out the undo; it's sent from clipboard history.
    property string pendingClipId: ""
    property string pendingDeviceId: ""
    property var pendingDeviceIds: []
    property string sendDeviceName: ""
    property bool sentToOnlineDevice: false
    property bool sentToMultipleDevices: false
    property bool sentAnyOfflineDevice: false
    property real undoProgress: 0.0
    property double undoStartedAt: 0

    readonly property string targetPhoneName: ShelfItems.hasDevice && ShelfItems.deviceName.length > 0
        ? ShelfItems.deviceName
        : qsTr("phone")

    // Paired devices sorted online first, for per-device drop zones (#1297).
    readonly property var sortedDevices: {
        const list = ShelfItems.devices.slice()
        list.sort((a, b) => (b.online ? 1 : 0) - (a.online ? 1 : 0))
        return list
    }
    // Paired devices that can take clips, online first (#1297).
    readonly property var clipSendDevices: sortedDevices.filter(d => d.canClip !== false)
    // Drop zones shown while dragging a clip or external item into the Shelf (#1297).
    readonly property var dropTargetDevices: draggingClip !== null ? clipSendDevices : sortedDevices
    readonly property bool showDeviceDropZones: (draggingClip !== null || shelfDropArea.containsDrag || deviceDropHover)
        && dropTargetDevices.length > 0 && !undoPending

    function sendMenuEntries() {
        const entries = clipSendDevices.map((d) => ({
            key: d.id,
            label: d.name,
            icon: d.isPc ? Icons.laptop : Icons.phone,
            hint: d.online ? "" : Iphone.awayWord(d.id, qsTr("Offline"))
        }))
        if (entries.length > 1) {
            entries.push({ separator: true })
            entries.push({ key: "__all__", label: qsTr("All devices"), icon: Icons.send })
        }
        return entries
    }

    function sendClipToTarget(clip, targetKey) {
        if (!clip)
            return
        const ids = targetKey === "__all__"
            ? clipSendDevices.map(d => d.id)
            : (targetKey ? [String(targetKey)] : [])
        if (ids.length === 0)
            return
        queueSendToPhone([], clip.id ? "" : clip.text, clip.kind === "image"
            ? qsTr("the copied image") : qsTr("the copied text"), clip.id || "", ids)
    }

    function queueSendToPhone(urls, text, label, clipId, targetDevices) {
        const cleanUrls = urls ? urls : []
        const cleanText = text ? String(text) : ""
        const cleanClip = clipId ? String(clipId) : ""
        if (cleanUrls.length === 0 && cleanText.trim().length === 0 && cleanClip.length === 0)
            return
        let ids = []
        if (Array.isArray(targetDevices) && targetDevices.length > 0)
            ids = targetDevices.map(id => String(id)).filter(Boolean)
        else if (typeof targetDevices === "string" && targetDevices.length > 0)
            ids = [targetDevices]
        else if (ShelfItems.deviceId)
            ids = [String(ShelfItems.deviceId)]
        if (ids.length === 0 && !ShelfItems.hasDevice) {
            // Nothing to send to: the app says no phone is paired yet.
            ClipboardOverlays.dropToShelf("", cleanUrls, cleanText)
            return
        }
        if (undoPending) {
            commitPendingSend()
        }
        pendingUrls = cleanUrls
        pendingText = cleanText
        pendingLabel = label ? String(label) : ""
        pendingClipId = cleanClip
        pendingDeviceIds = ids
        pendingDeviceId = ids.length > 0 ? ids[0] : ""
        if (ids.length > 1) {
            sendDeviceName = qsTr("all devices")
        } else {
            const dev = ShelfItems.devices.find(d => d.id === pendingDeviceId)
            sendDeviceName = dev && dev.name ? dev.name : targetPhoneName
        }
        undoCancelled = false
        justDropped = false
        undoPending = true
        undoProgress = 1.0
        undoStartedAt = Date.now()
        if (Theme.reduceMotion) {
            undoStepTimer.restart()
        } else {
            undoProgressAnim.restart()
        }
        undoSendTimer.restart()
    }

    function commitPendingSend() {
        if (!undoPending)
            return
        undoSendTimer.stop()
        undoProgressAnim.stop()
        undoStepTimer.stop()
        const urls = pendingUrls
        const text = pendingText
        const clipId = pendingClipId
        const ids = pendingDeviceIds.length > 0 ? pendingDeviceIds : (pendingDeviceId ? [pendingDeviceId] : [])
        const allDevices = ShelfItems.devices
        const destinations = ids.map(id => allDevices.find(device => device.id === id)).filter(Boolean)
        sentToMultipleDevices = destinations.length > 1
        sentToOnlineDevice = destinations.length > 0 && destinations.every(device => Boolean(device.online))
        sentAnyOfflineDevice = destinations.some(device => !device.online)
        undoPending = false
        pendingUrls = []
        pendingText = ""
        pendingLabel = ""
        pendingClipId = ""
        pendingDeviceId = ""
        pendingDeviceIds = []
        undoProgress = 0.0
        if (clipId.length > 0) {
            for (let i = 0; i < ids.length; i++)
                ClipboardOverlays.sendClipboardHistory(ids[i], clipId)
            justDropped = destinations.length > 0
            dropConfirmTimer.restart()
        } else if (urls.length > 0 || text.trim().length > 0) {
            for (let i = 0; i < ids.length; i++)
                ClipboardOverlays.dropToShelf(ids[i], urls, text)
            justDropped = destinations.length > 0
            dropConfirmTimer.restart()
        }
    }

    function cancelPendingSend() {
        if (!undoPending)
            return
        undoSendTimer.stop()
        undoProgressAnim.stop()
        undoStepTimer.stop()
        undoPending = false
        pendingUrls = []
        pendingText = ""
        pendingLabel = ""
        pendingClipId = ""
        pendingDeviceId = ""
        pendingDeviceIds = []
        undoProgress = 0.0
        justDropped = false
        undoCancelled = true
        dropConfirmTimer.restart()
    }

    // It has drawn since it opened. The clips' buttons wait for that: they take
    // longer to make than the rest of the rows (#1391).
    property bool drawn: false
    onFrameSwapped: {
        if (drawn || closing)
            return
        drawn = true
        ClipboardOverlays.noteShelfDrawn()
    }

    Component.onCompleted: present()

    // Opened again after putAway(), as a new one would be.
    function reopen(zone, onLeft) {
        edgeZone = zone
        edgeOnLeft = onLeft
        closing = false
        holdsClips = true
        present()
    }

    // Closed, and kept for the next opening: hidden, without its clips, and
    // with everything else as in a new one. `closing` stays on until then.
    function putAway() {
        closing = true
        cancelAutoClose()
        saveGeometry()
        commitPendingSend()
        visible = false

        activateLater.stop()
        activationCheck.stop()
        geometryTimer.stop()
        dropConfirmTimer.stop()
        slideAnim.stop()
        slideTransform.x = 0
        trackingGeometry = false
        geometryDirty = false
        edgeZone = Qt.rect(0, 0, 0, 0)
        edgeOnLeft = false
        noActivate = false
        focusRefused = false
        keepOpen = false
        wasActive = false
        heldAway = false
        droppedWhileHeld = false
        keptByDrop = false
        deviceDropHover = false
        draggingClip = null
        justDropped = false
        undoCancelled = false
        sendDeviceName = ""
        sentToOnlineDevice = false
        sentToMultipleDevices = false
        sentAnyOfflineDevice = false

        for (const menu of [deviceMenu, sendClipMenu, incognitoMenu, clearMenu, clipMenu]) {
            menu.close()
            menu.entries = []
            menu.returnFocus = null
        }
        editSheet.closeNow()
        editSheet.editText.text = ""
        clearSheet.closeNow()
        clearSheet.removePinned = false
        selectedClip = null
        lastTap = null
        forgetOpenClip()
        openScroll = 0
        openHeight = 0
        openShifted = 0
        openFrom = 0
        undoStartedAt = 0
        pickerAndSearch.search.text = ""
        filter = "all"
        contentFlick.cancelFlick()
        contentFlick.contentY = 0
        if (activeFocusItem && activeFocusItem !== contentItem)
            activeFocusItem.focus = false
        holdsClips = false
        drawn = false
        // Last, now that it's empty: what Qt drew of the clips goes, and the next
        // opening gets a new native window, on the right screen and at its scale.
        ClipboardOverlays.dropShelfSurface()
    }

    function present() {
        restoreGeometry()
        noActivate = ClipboardOverlays.shelfNoActivate
        ClipboardOverlays.styleShelfWindow()
        visible = true
        Qt.callLater(() => { trackingGeometry = !closing })
        if (!noActivate)
            activateLater.start()
        if (!Theme.reduceMotion) {
            slideAnim.restart()
        }
    }

    onVisibleChanged: {
        if (visible) {
            Qt.callLater(() => ClipboardOverlays.styleShelfWindow())
        } else {
            if (historyList) {
                historyList.draggingId = ""
                historyList.dropBeforeId = ""
            }
            deviceDropHover = false
            if (undoPending)
                commitPendingSend()
        }
    }

    onFilterChanged: {
        cancelAutoClose()
        if (historyList) {
            historyList.draggingId = ""
            historyList.dropBeforeId = ""
        }
        if (contentFlick)
            contentFlick.contentY = 0
    }
    onKeepOpenChanged: {
        if (keepOpen)
            cancelAutoClose()
        ClipboardOverlays.styleShelfWindow()
    }
    onNativeDragActiveChanged: {
        if (nativeDragActive)
            cancelAutoClose()
        else if (visible && wasActive && !active && !keepOpen)
            Qt.callLater(() => {
                if (visible && !active)
                    pressedAway()
            })
        ClipboardOverlays.styleShelfWindow()
    }

    onActiveChanged: {
        if (active) {
            // Opened to be used: typing searches straight away.
            if (!wasActive && !pickerAndSearch.search.activeFocus)
                pickerAndSearch.search.forceActiveFocus()
            wasActive = true
            heldAway = false
            keptByDrop = false
            cancelAutoClose()
            if (nativeFocusGrabSupported)
                ClipboardOverlays.styleShelfWindow()
        } else if (wasActive && keepOpen && visible) {
            Qt.callLater(() => {
                if (shelfWin.visible && !shelfWin.active)
                    ClipboardOverlays.noteShelfTarget()
            })
        } else if (wasActive && !keepOpen && !nativeDragActive && !nativeFocusGrabSupported) {
            Qt.callLater(() => {
                if (visible && !active)
                    pressedAway()
            })
        }
    }

    Connections {
        target: ClipboardOverlays
        function onShelfPressedAway() { shelfWin.pressedAway() }
    }

    Component.onDestruction: {
        // Rows that were still going: there's nothing left to take them out of.
        for (const model of [pinnedRows, recentRows, liveRows])
            model.leaving = {}
        saveGeometry()
    }

    onClosing: (event) => {
        // Quitting asks every window: one that held its close would keep the app running.
        if (AppController.isQuitting()) {
            commitPendingSend()
            return
        }
        event.accepted = false
        dismiss()
    }

    Shortcut {
        sequences: [StandardKey.Find]
        enabled: !shelfWin.anyMenuOpen
        onActivated: {
            pickerAndSearch.search.forceActiveFocus()
            pickerAndSearch.search.selectAll()
        }
    }

    Shortcut {
        objectName: "shelfCancelShortcut"
        sequences: [StandardKey.Cancel]
        enabled: !shelfWin.anyMenuOpen
        onActivated: shelfWin.dismiss()
    }

    // Waits out the configured auto-close delay after focus leaves an unpinned Shelf (#1344).
    Timer {
        id: autoCloseTimer
        interval: shelfWin.autoCloseMs
        repeat: false
        onTriggered: {
            if (shelfWin.closing || shelfWin.keepOpen || shelfWin.active
                || shelfWin.nativeDragActive || shelfWin.heldAway)
                return
            // Keep the countdown pending so a drop can still cancel it.
            if (shelfDropArea.containsDrag || shelfWin.deviceDropHover)
                restart()
            else
                shelfWin.dismiss()
        }
    }

    // Windows can refuse a window focus (another app is busy in front); then
    // click-away falls back to watching for a click outside.
    Timer {
        id: activationCheck
        interval: 400
        onTriggered: shelfWin.checkActivation()
    }

    Timer {
        interval: 50
        repeat: true
        running: shelfWin.heldAway && !shelfWin.closing
        onTriggered: shelfWin.checkHeldAway()
    }

    // Tells the app once the window has settled; like the one below, it goes
    // with the window if that closes first (closing stops the watch anyway).
    Timer {
        id: outsideWatchSync
        interval: 0
        onTriggered: shelfWin.syncOutsideWatch()
    }

    // Once it's shown.
    Timer {
        id: activateLater
        interval: 0
        onTriggered: shelfWin.activate()
    }

    Timer {
        id: undoSendTimer
        interval: 3000
        repeat: false
        onTriggered: shelfWin.commitPendingSend()
    }

    NumberAnimation {
        id: undoProgressAnim
        target: shelfWin
        property: "undoProgress"
        from: 1.0
        to: 0.0
        duration: 3000
        easing.type: Easing.Linear
    }

    Timer {
        id: undoStepTimer
        interval: 250
        repeat: true
        onTriggered: shelfWin.undoProgress = Math.max(0, 1 - (Date.now() - shelfWin.undoStartedAt) / undoSendTimer.interval)
    }

    Timer {
        id: dropConfirmTimer
        interval: 1800
        onTriggered: {
            shelfWin.justDropped = false
            shelfWin.undoCancelled = false
        }
    }

    Item {
        id: rootItem
        anchors.fill: parent

        transform: Translate {
            id: slideTransform
            x: 0
        }

        // In from the edge it opens at.
        NumberAnimation {
            id: slideAnim
            objectName: "shelfSlideIn"
            target: slideTransform
            property: "x"
            from: shelfWin.edgeOnLeft ? -Theme.pageTravel : Theme.pageTravel
            to: 0
            duration: Theme.reduceMotion ? 0 : Theme.fadeNormal
            easing.type: Easing.OutCubic
        }

        Rectangle {
            id: panel
            anchors.fill: parent
            radius: Theme.graphite ? Theme.radiusMd : Theme.radiusXl
            color: Theme.surface
            border.width: 1
            border.color: shelfDropArea.containsDrag ? Theme.primary : Theme.outlineVariant

            Behavior on border.color {
                enabled: !Theme.reduceMotion
                ColorAnimation { duration: Theme.fadeFast }
            }

            // Whole-window drop target so dropping anywhere on the Shelf queues a send with 3s Undo.
            DropArea {
                id: shelfDropArea
                anchors.fill: parent
                enabled: !shelfWin.nativeDragActive
                onDropped: (drop) => {
                    const urls = []
                    if (drop.urls) {
                        for (let i = 0; i < drop.urls.length; i++) {
                            urls.push(drop.urls[i].toString())
                        }
                    }
                    shelfWin.acceptDrop(urls, drop.text ? String(drop.text) : "")
                    // Never the proposed one: with Shift that's a move, and the file manager
                    // may delete the original, which is only read once Undo has gone.
                    drop.accept(Qt.CopyAction)
                }
            }

            Column {
                id: mainColumn
                anchors.fill: parent
                anchors.margins: 14
                spacing: 10

                // ---- Header ----
                Item {
                    width: parent.width
                    height: 36

                    DragHandler {
                        id: headerMove
                        target: null
                        enabled: !shelfWin.compositorPlacesWindow || !AppController.layerShellSupported
                        property bool manual: false
                        property point origin
                        onActiveChanged: {
                            if (active) {
                                origin = Qt.point(shelfWin.x, shelfWin.y)
                                manual = !shelfWin.startSystemMove() && !shelfWin.compositorPlacesWindow
                            } else {
                                manual = false
                            }
                        }
                        onActiveTranslationChanged: {
                            if (manual) {
                                shelfWin.x = Math.round(origin.x + activeTranslation.x)
                                shelfWin.y = Math.round(origin.y + activeTranslation.y)
                            }
                        }
                    }

                    Row {
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 8

                        Rectangle {
                            width: 28
                            height: 28
                            radius: Theme.pill(height)
                            color: Theme.primaryContainer
                            anchors.verticalCenter: parent.verticalCenter

                            Icon {
                                anchors.centerIn: parent
                                size: 18
                                name: Icons.shelf
                                color: Theme.primaryContainerContent
                            }
                        }

                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "title"
                            size: 15
                            weight: 650
                            text: qsTr("Shelf")
                        }
                    }

                    Row {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2

                        IconButton {
                            iconPath: Icons.refresh
                            label: qsTr("Refresh Shelf")
                            onClicked: ClipboardOverlays.refreshShelf()
                        }

                        // On: turns it off. Off: asks for how long (#1611).
                        IconButton {
                            id: incognitoButton
                            objectName: "shelfIncognito"
                            iconPath: Icons.eyeOff
                            tonal: Boolean(shelfWin.historyPolicy.incognito)
                            enabled: Boolean(ClipboardOverlays.clipboardHistoryPolicy)
                            label: qsTr("Incognito mode")
                            Accessible.checkable: true
                            Accessible.checked: Boolean(shelfWin.historyPolicy.incognito)
                            onClicked: {
                                if (shelfWin.historyPolicy.incognito)
                                    ClipboardOverlays.applyClipboardHistoryPolicy(false, shelfWin.historyPolicy.items,
                                        shelfWin.historyPolicy.seconds)
                                else
                                    incognitoMenu.openAt(incognitoButton, 0, incognitoButton.height,
                                        shelfWin.incognitoEntries(), incognitoButton.activeFocus)
                            }
                        }

                        IconButton {
                            objectName: "shelfKeepOpen"
                            iconPath: Icons.pin
                            iconFilled: shelfWin.keepOpen
                            tonal: shelfWin.keepOpen
                            label: shelfWin.keepOpen ? qsTr("Unpin Shelf") : qsTr("Keep Shelf open")
                            Accessible.checkable: true
                            Accessible.checked: shelfWin.keepOpen
                            onClicked: shelfWin.keepOpen = !shelfWin.keepOpen
                        }

                        IconButton {
                            objectName: "shelfClose"
                            iconPath: Icons.close
                            label: qsTr("Close Shelf")
                            onClicked: shelfWin.dismiss()
                        }
                    }
                }

                Rectangle {
                    id: incognitoNotice
                    objectName: "shelfIncognitoNotice"
                    visible: Boolean(shelfWin.historyPolicy.incognito)
                    width: parent.width
                    height: visible ? noticeText.implicitHeight + 12 : 0
                    radius: Theme.radiusSm
                    color: Theme.primaryContainer

                    Txt {
                        id: noticeText
                        objectName: "shelfIncognitoNoticeText"
                        width: parent.width - 16
                        anchors.centerIn: parent
                        role: "bodySmall"
                        wrapMode: Text.WordWrap
                        color: Theme.primaryContainerContent
                        text: shelfWin.incognitoMinutesLeft > 0
                            ? qsTr("Incognito ends in %n min. New clips aren't saved.", "", shelfWin.incognitoMinutesLeft)
                            : qsTr("Incognito is on. New clips aren't saved.")
                    }
                    Glide { comes: true }
                }

                ShelfPickerSearch {
                    id: pickerAndSearch
                    shelfWin: shelfWin
                    contentFlick: contentFlick
                    deviceMenu: deviceMenu
                }

                Item {
                    id: filters
                    width: parent.width
                    height: filterFlow.height
                    Glide {}

                    // The chips' own fills, under the marker.
                    Item { id: filterPlates }
                    Marker {
                        objectName: "shelfFilterMarker"
                        readonly property Chip chosen: {
                            for (let i = 0; i < filterChips.count; i++) {
                                const chip = filterChips.itemAt(i)
                                if (chip && chip.modelData.key === shelfWin.filter)
                                    return chip
                            }
                            return null
                        }
                        // As it opens again it's there from the start.
                        moves: shelfWin.drawn && !shelfWin.closing
                        at: chosen ? { key: shelfWin.filter, x: chosen.x, y: chosen.y,
                                       width: chosen.width, height: chosen.height } : null
                        radius: chosen ? chosen.radius : 0
                        color: chosen ? chosen.selectedFill : "transparent"
                        border.width: Theme.glass ? 0 : 1
                        border.color: chosen ? chosen.selectedEdge : "transparent"
                    }
                    Flow {
                        id: filterFlow
                        width: parent.width
                        spacing: 6

                        Repeater {
                            id: filterChips
                            model: [
                                { key: "all", label: qsTranslate("TimelinePage", "All") },
                                { key: "text", label: qsTranslate("WebShareSheet", "Text") },
                                { key: "links", label: qsTranslate("TimelinePage", "Links") },
                                { key: "images", label: qsTr("Images") },
                                { key: "files", label: qsTranslate("TimelinePage", "Files") }
                            ]
                            delegate: Chip {
                                required property var modelData
                                objectName: "shelfFilterChip_" + modelData.key
                                text: modelData.label
                                selected: shelfWin.filter === modelData.key
                                plates: filterPlates
                                interactive: true
                                Accessible.checkable: true
                                Accessible.checked: selected
                                onClicked: shelfWin.filter = modelData.key
                            }
                        }
                    }
                }

                // ---- Scrollable Shelf Content ----
                Flickable {
                    id: contentFlick
                    objectName: "shelfContent"
                    width: parent.width
                    height: Math.max(0, parent.height - 72 - filters.height - clearRecent.height - dropBanner.height - deviceDropZones.height - incognitoNotice.height
                        - mainColumn.spacing * (3 + (clearRecent.visible ? 1 : 0) + (dropBanner.visible ? 1 : 0) + (deviceDropZones.visible ? 1 : 0) + (incognitoNotice.visible ? 1 : 0)))
                    contentWidth: width
                    contentHeight: cardsColumn.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds

                    Glide {
                        id: contentGlide
                        item: contentFlick
                    }

                    // Its end came up past the bottom, and it went back: what's
                    // in it goes from where it was seen.
                    property real wasAt: 0
                    property real wasLong: 0
                    onContentYChanged: {
                        const by = contentY - wasAt
                        wasAt = contentY
                        if (by < 0 && contentHeight < wasLong)
                            shelfWin.listMoved(by)
                    }
                    onContentHeightChanged: wasLong = contentHeight

                    // Keyboard focus brings its card into view, which also
                    // builds the clips after it for the next Tab.
                    function reveal(item) {
                        let inside = item
                        while (inside && inside !== contentFlick.contentItem)
                            inside = inside.parent
                        if (!inside || !Theme.focusVisible(item))
                            return
                        const top = item.mapToItem(contentFlick.contentItem, 0, 0).y - 12
                        const bottom = top + item.height + 24
                        if (top < contentY)
                            contentY = Math.max(0, top)
                        else if (bottom > contentY + height)
                            contentY = Math.max(0, Math.min(contentHeight - height, bottom - height))
                    }
                    Connections {
                        target: shelfWin
                        function onActiveFocusItemChanged() { contentFlick.reveal(shelfWin.activeFocusItem) }
                    }

                    Column {
                        id: cardsColumn
                        width: parent.width
                        spacing: 10

                        // ---- Camera Roll Row: Latest Photo & Latest Screenshot ----
                        Row {
                            id: mediaRow
                            width: parent.width
                            spacing: 8
                            visible: shelfWin.filter === "files" && (
                                (ShelfItems.latestPhoto && shelfWin.matches(ShelfItems.latestPhoto.name))
                                || (ShelfItems.latestScreenshot && shelfWin.matches(ShelfItems.latestScreenshot.name))
                                || pickerAndSearch.search.query.length === 0)

                            // What each card shows. The cards stay as a new photo arrives.
                            readonly property var slots: shelfWin.filter !== "files" ? [] : [
                                {
                                    slotKind: "photo",
                                    title: qsTr("Latest photo"),
                                    emptyText: qsTr("No recent photo"),
                                    icon: Icons.photo,
                                    item: ShelfItems.latestPhoto
                                },
                                {
                                    slotKind: "screenshot",
                                    title: qsTr("Latest screenshot"),
                                    emptyText: qsTr("No recent screenshot"),
                                    icon: Icons.camera,
                                    item: ShelfItems.latestScreenshot
                                }
                            ]
                            Repeater {
                                // Made with the Files tab, not for every opening.
                                model: mediaRow.slots.length

                                delegate: Rectangle {
                                    id: mediaCard
                                    required property int index
                                    readonly property var slot: mediaRow.slots[index]
                                        || { slotKind: "", title: "", emptyText: "", icon: "", item: null }
                                    readonly property var itemData: slot.item
                                    readonly property bool hasItem: itemData !== null && itemData !== undefined
                                    readonly property string thumbSource: hasItem ? (itemData.thumbUrl || itemData.thumbnailDataUrl || "") : ""
                                    readonly property string targetRef: hasItem ? (itemData.localPath || itemData.id || "") : ""
                                    // Only a file on this PC can be sent: a photo still on the phone
                                    // has just a thumbnail here, which isn't the picture.
                                    readonly property string sendUrl: hasItem && itemData.localPath ? itemData.localPath : ""

                                    visible: pickerAndSearch.search.query.length === 0 || (hasItem && shelfWin.matches(itemData.name))
                                    width: Math.floor((cardsColumn.width - 8) / 2)
                                    height: 152
                                    radius: Theme.radiusMd
                                    color: Theme.surfaceContainer
                                    border.width: Theme.graphite ? 1 : 0
                                    border.color: Theme.outlineVariant

                                    Column {
                                        anchors.fill: parent
                                        anchors.margins: 8
                                        spacing: 6

                                        // Card header
                                        Row {
                                            width: parent.width
                                            spacing: 5

                                            Icon {
                                                anchors.verticalCenter: parent.verticalCenter
                                                size: 16
                                                name: mediaCard.slot.icon
                                                color: Theme.surfaceContentVariant
                                            }

                                            Txt {
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: parent.width - 21
                                                role: "caption"
                                                weight: 600
                                                muted: true
                                                text: mediaCard.slot.title
                                            }
                                        }

                                        // Thumbnail or empty state
                                        Item {
                                            width: parent.width
                                            height: mediaCard.hasItem ? 86 : 116

                                            Rectangle {
                                                anchors.fill: parent
                                                radius: Theme.radiusSm
                                                color: Theme.surfaceContainerHigh

                                                Txt {
                                                    anchors.centerIn: parent
                                                    width: parent.width - 12
                                                    horizontalAlignment: Text.AlignHCenter
                                                    wrapMode: Text.Wrap
                                                    role: "caption"
                                                    muted: true
                                                    visible: !mediaCard.hasItem
                                                    text: mediaCard.slot.emptyText
                                                }
                                            }

                                            RoundedImage {
                                                anchors.fill: parent
                                                radius: Theme.radiusSm
                                                visible: mediaCard.hasItem && mediaCard.thumbSource !== ""
                                                source: mediaCard.thumbSource
                                                sourceSize: Qt.size(320, 200)
                                            }

                                            MouseArea {
                                                id: mediaDragArea
                                                anchors.fill: parent
                                                enabled: mediaCard.hasItem
                                                hoverEnabled: true
                                                cursorShape: enabled ? Qt.OpenHandCursor : Qt.ArrowCursor

                                                property point pressedAt
                                                property bool dragged: false

                                                Accessible.role: Accessible.Button
                                                Accessible.name: mediaCard.hasItem
                                                    ? (mediaCard.slot.title + ": " + mediaCard.itemData.name)
                                                    : mediaCard.slot.emptyText
                                                Accessible.onPressAction: {
                                                    if (mediaCard.hasItem)
                                                        ClipboardOverlays.activateShelfItem(mediaCard.slot.slotKind, "open", mediaCard.targetRef)
                                                }

                                                onPressed: (mouse) => {
                                                    pressedAt = Qt.point(mouse.x, mouse.y)
                                                    dragged = false
                                                }
                                                onPositionChanged: (mouse) => {
                                                    if (!pressed || dragged || !mediaCard.hasItem || !shelfWin.dragsOut(mouse, pressedAt))
                                                        return
                                                    dragged = true
                                                    shelfWin.nativeDrag(mediaCard.slot.slotKind, mediaCard.targetRef, mediaCard.itemData.name)
                                                }

                                                onClicked: {
                                                    if (!dragged && mediaCard.hasItem) {
                                                        ClipboardOverlays.activateShelfItem(
                                                            mediaCard.slot.slotKind,
                                                            "open",
                                                            mediaCard.targetRef
                                                        )
                                                    }
                                                }
                                            }
                                        }

                                        // Bottom bar with filename + quick actions
                                        Item {
                                            width: parent.width
                                            height: 24
                                            visible: mediaCard.hasItem

                                            Txt {
                                                anchors.left: parent.left
                                                anchors.right: mediaActions.left
                                                anchors.rightMargin: 4
                                                anchors.verticalCenter: parent.verticalCenter
                                                role: "caption"
                                                size: 11
                                                visible: mediaCard.hasItem
                                                text: mediaCard.hasItem ? mediaCard.itemData.name : ""
                                            }

                                            Row {
                                                id: mediaActions
                                                anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                spacing: 2
                                                visible: mediaCard.hasItem

                                                IconButton {
                                                    width: 24
                                                    height: 24
                                                    visible: mediaCard.sendUrl.length > 0
                                                    iconPath: Icons.send
                                                    label: ShelfItems.deviceIsPc
                                                        ? qsTr("Send to %1").arg(shelfWin.targetPhoneName)
                                                        : qsTr("Send to phone")
                                                    onClicked: shelfWin.queueSendToPhone([mediaCard.sendUrl], "", mediaCard.itemData.name)
                                                }

                                                IconButton {
                                                    width: 24
                                                    height: 24
                                                    iconPath: Icons.copy
                                                    label: qsTr("Copy")
                                                    onClicked: ClipboardOverlays.activateShelfItem(
                                                        mediaCard.slot.slotKind,
                                                        "copy",
                                                        mediaCard.targetRef
                                                    )
                                                }

                                                IconButton {
                                                    width: 24
                                                    height: 24
                                                    iconPath: Icons.openExternal
                                                    label: qsTr("Open")
                                                    onClicked: ClipboardOverlays.activateShelfItem(
                                                        mediaCard.slot.slotKind,
                                                        "open",
                                                        mediaCard.targetRef
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Column {
                            id: historyList
                            objectName: "shelfHistoryList"
                            property string draggingId: ""
                            property string dropBeforeId: ""
                            width: parent.width
                            spacing: shelfWin.clipRowGap
                            visible: shelfWin.filter !== "files"

                            // Dragging works in any filter with 2+ visible pinned clips (#1393).
                            function beforeIdAt(y, movedId) {
                                for (let i = 0; i < pinnedRepeater.count; i++) {
                                    const row = pinnedRepeater.itemAt(i)
                                    if (row && row.visible && row.rid !== movedId && y < row.y + row.height / 2)
                                        return row.rid
                                }
                                return ""
                            }

                            Component {
                                id: clipRowComponent
                                Item {
                                    id: historyRow
                                    // The Loader it's in says whose it is (ClipSlot).
                                    readonly property string key: parent ? parent.key : ""
                                    readonly property var clip: shelfWin.clipsByKey[key] || null
                                    readonly property bool expanded: key.length > 0 && shelfWin.openClip === key
                                    // Its row doesn't show all of it, several lines or one that's cut
                                    // short: a click does, and closes it again (#1695). An open one
                                    // stays one that opens, also when the Shelf gets wide enough for it.
                                    readonly property bool opens: expanded || shelfWin.severalLines(clip) || cutShort
                                    // Measured without the arrow, which only shows on one that opens,
                                    // and not before the row has its width.
                                    readonly property bool cutShort: Boolean(clip) && clip.kind !== "image"
                                        && ((clipTitleRow.width > 0 && clipTitle.implicitWidth > clipTitleRow.width)
                                            || String(clip.text || "").trim().length > summary.length)
                                    readonly property real extra: shelfWin.extraOf(key)
                                    readonly property string summary: !clip ? "" : clip.kind === "image"
                                        ? qsTranslate("HomePage", "Image") : shelfWin.clipLine(clip.text)
                                    readonly property string accessibleClipName: clip
                                        ? (clip.kind === "image" && clipDetails.text
                                            ? summary + ", " + clipDetails.text : summary)
                                            .replace(/\s+/g, " ").trim().slice(0, 120)
                                        : ""
                                    function toggle() {
                                        if (opens)
                                            shelfWin.setOpenClip(expanded ? "" : key, historyRow)
                                    }
                                    // The room its whole text takes, for the list to keep.
                                    property real wholeHeight: 0
                                    function reportHeight() {
                                        if (expanded && wholeHeight > 0)
                                            shelfWin.openHeight = wholeHeight + 10
                                    }
                                    onExpandedChanged: reportHeight()
                                    onWholeHeightChanged: reportHeight()
                                    readonly property bool dragging: pinDrag.active && historyList.draggingId === key
                                    readonly property bool dragTarget: Boolean(clip && clip.pinned && historyList.draggingId.length > 0
                                        && (clip.id === historyList.dropBeforeId
                                            || (!historyList.dropBeforeId && shelfWin.visiblePinnedClips.length > 0
                                                && clip.id === shelfWin.visiblePinnedClips[shelfWin.visiblePinnedClips.length - 1].id)))
                                    width: historyList.width
                                    height: shelfWin.clipRowHeight + extra

                                    Rectangle {
                                        id: clipCard
                                        anchors.fill: parent
                                        radius: Theme.radiusMd
                                        color: Theme.surfaceContainer
                                        border.width: historyRow.dragging ? 2 : (Theme.graphite ? 1 : 0)
                                        border.color: historyRow.dragging ? Theme.primary : Theme.outlineVariant

                                        HoverHandler {
                                            id: clipCardHover
                                            cursorShape: historyList.draggingId.length > 0
                                                ? Qt.ClosedHandCursor : Theme.controlCursor
                                        }

                                        Rectangle {
                                            visible: historyRow.dragTarget
                                            x: 3
                                            y: historyList.dropBeforeId ? -3 : parent.height + 1
                                            width: parent.width - 6
                                            height: 2
                                            radius: 1
                                            color: Theme.primary
                                        }

                                        Item {
                                            id: reorderHandle
                                            objectName: historyRow.clip ? ("shelfReorderHandle_" + historyRow.clip.id) : ""
                                            visible: Boolean(historyRow.clip && historyRow.clip.pinned && shelfWin.canReorder)
                                            width: visible ? 26 : 0
                                            anchors.left: parent.left
                                            height: shelfWin.clipRowHeight
                                            Icon {
                                                anchors.centerIn: parent
                                                name: Icons.grip
                                                size: Theme.iconSm
                                                color: Theme.surfaceContentVariant
                                            }
                                            PointHandler {
                                                id: pinHold
                                                acceptedButtons: Qt.LeftButton
                                                target: null
                                            }
                                            HoverHandler {
                                                id: reorderHover
                                                objectName: historyRow.clip ? ("shelfReorderCursor_" + historyRow.clip.id) : ""
                                                cursorShape: (pinHold.active || pinDrag.active || historyList.draggingId.length > 0)
                                                    ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                                            }
                                            DragHandler {
                                                id: pinDrag
                                                target: null
                                                xAxis.enabled: false
                                                enabled: shelfWin.visible && !shelfWin.closing && !shelfWin.pinnedCollapsed
                                                property bool cancelled: false
                                                function updateDropPosition() {
                                                    if (!historyList)
                                                        return
                                                    const y = reorderHandle.mapToItem(pinnedColumn, centroid.position).y
                                                    historyList.dropBeforeId = historyList.beforeIdAt(y, historyList.draggingId)
                                                }
                                                onCentroidChanged: {
                                                    if (active && historyList && historyRow.clip && historyList.draggingId === historyRow.clip.id)
                                                        updateDropPosition()
                                                }
                                                onCanceled: cancelled = true
                                                onActiveChanged: {
                                                    if (active) {
                                                        if (!historyList || !historyRow.clip)
                                                            return
                                                        cancelled = false
                                                        historyList.draggingId = historyRow.clip.id
                                                        updateDropPosition()
                                                    } else {
                                                        const id = historyList ? historyList.draggingId : ""
                                                        const before = historyList ? historyList.dropBeforeId : ""
                                                        if (historyList) {
                                                            historyList.draggingId = ""
                                                            historyList.dropBeforeId = ""
                                                        }
                                                        if (!cancelled && id && shelfWin.visible && !shelfWin.closing && !shelfWin.pinnedCollapsed)
                                                            shelfWin.movePinnedBeforeVisible(id, before)
                                                    }
                                                }
                                                Component.onDestruction: {
                                                    if (active) {
                                                        cancelled = true
                                                        if (historyList && (!historyRow.clip || historyList.draggingId === historyRow.clip.id)) {
                                                            historyList.draggingId = ""
                                                            historyList.dropBeforeId = ""
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        Item {
                                            id: clipPreview
                                            objectName: historyRow.clip
                                                ? ("shelfClipPreview_" + (historyRow.clip.id || "live"))
                                                : ""
                                            anchors.left: reorderHandle.right
                                            anchors.leftMargin: reorderHandle.visible ? 0 : 10
                                            anchors.right: clipActions.left
                                            anchors.rightMargin: 5
                                            y: (shelfWin.clipRowHeight - height) / 2
                                            height: 42

                                            // A clip that opens is a button; any other is only its text.
                                            // With the focus on it, it keeps its place in the order.
                                            activeFocusOnTab: historyRow.opens || activeFocus
                                            Accessible.role: Accessible.Button
                                            Accessible.ignored: !historyRow.opens
                                            Accessible.name: historyRow.accessibleClipName
                                            Accessible.description: historyRow.expanded ? qsTr("Show less") : qsTr("Show the whole clip")
                                            Accessible.expandable: historyRow.opens
                                            Accessible.expanded: historyRow.expanded
                                            Accessible.onPressAction: historyRow.toggle()
                                            Keys.enabled: historyRow.opens
                                            Keys.onPressed: (event) => {
                                                const openKey = LayoutMirroring.enabled ? Qt.Key_Left : Qt.Key_Right
                                                const closeKey = LayoutMirroring.enabled ? Qt.Key_Right : Qt.Key_Left
                                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                                    if (!event.isAutoRepeat)
                                                        historyRow.toggle()
                                                    event.accepted = true
                                                } else if (event.key === (historyRow.expanded ? closeKey : openKey)) {
                                                    historyRow.toggle()
                                                    event.accepted = true
                                                } else if (historyRow.expanded && clipWhole.item && clipWhole.item.scrollKey(event.key)) {
                                                    event.accepted = true
                                                }
                                            }

                                            Rectangle {
                                                anchors.fill: parent
                                                anchors.margins: -4
                                                radius: Theme.radiusSm
                                                color: "transparent"
                                                border.width: 2
                                                border.color: Theme.primary
                                                visible: Theme.focusVisible(clipPreview)
                                            }

                                            RoundedImage {
                                                anchors.left: parent.left
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: 48
                                                height: 36
                                                radius: Theme.radiusSm
                                                fillMode: Image.PreserveAspectFit
                                                visible: Boolean(historyRow.clip && historyRow.clip.imageDataUrl)
                                                source: visible ? historyRow.clip.imageDataUrl : ""
                                            }

                                            Column {
                                                anchors.left: parent.left
                                                anchors.leftMargin: historyRow.clip && historyRow.clip.imageDataUrl ? 56 : 0
                                                anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                spacing: 2
                                                Item {
                                                    id: clipTitleRow
                                                    width: parent.width
                                                    height: clipTitle.implicitHeight
                                                    Txt {
                                                        id: clipTitle
                                                        objectName: "shelfClipTitle"
                                                        anchors.left: parent.left
                                                        anchors.right: parent.right
                                                        anchors.rightMargin: historyRow.opens ? clipChevron.width + 6 : 0
                                                        role: "bodySmall"
                                                        weight: 600
                                                        textFormat: Text.PlainText
                                                        elide: Text.ElideRight
                                                        Accessible.role: Accessible.StaticText
                                                        Accessible.name: historyRow.accessibleClipName
                                                        Accessible.ignored: historyRow.opens
                                                        // Open, the text itself is right under it.
                                                        text: !historyRow.expanded ? historyRow.summary
                                                            : shelfWin.severalLines(historyRow.clip)
                                                                ? qsTr("%n lines", "", shelfWin.lineCount(historyRow.clip.text))
                                                                : qsTr("Show less")
                                                    }
                                                    Icon {
                                                        id: clipChevron
                                                        objectName: "shelfClipChevron"
                                                        visible: historyRow.opens
                                                        anchors.right: parent.right
                                                        anchors.verticalCenter: parent.verticalCenter
                                                        size: Theme.iconXs
                                                        name: Icons.chevronDown
                                                        color: Theme.surfaceContentVariant
                                                        rotation: historyRow.expanded ? 0 : (LayoutMirroring.enabled ? 90 : -90)
                                                        Lively on rotation {}
                                                    }
                                                }
                                                Txt {
                                                    id: clipDetails
                                                    objectName: "shelfClipDetails"
                                                    width: parent.width
                                                    visible: text.length > 0
                                                    role: "caption"
                                                    muted: true
                                                    textFormat: Text.PlainText
                                                    elide: Text.ElideRight
                                                    text: historyRow.clip ? [
                                                        shelfWin.showClipDevice ? shelfWin.clipSource(historyRow.clip) : "",
                                                        historyRow.clip.timestamp > 0
                                                            ? new Date(historyRow.clip.timestamp * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)
                                                            : ""
                                                    ].filter(Boolean).join(" · ") : ""
                                                }
                                            }

                                            TapHandler {
                                                enabled: Boolean(historyRow.clip)
                                                onTapped: (point) => {
                                                    if (historyRow.clip && tapCount === 1)
                                                        shelfWin.tapClip(historyRow.clip, historyRow, "row", point.scenePosition)
                                                }
                                                onDoubleTapped: {
                                                    if (historyRow.clip)
                                                        shelfWin.doubleTapClip(historyRow.clip)
                                                }
                                            }
                                            DragHandler {
                                                target: null
                                                grabPermissions: PointerHandler.CanTakeOverFromItems
                                                enabled: Boolean(historyRow.clip)
                                                onActiveChanged: {
                                                    if (active && historyRow.clip)
                                                        shelfWin.startClipDrag(historyRow.clip)
                                                }
                                            }
                                            HoverHandler {
                                                id: clipHover
                                                objectName: historyRow.clip
                                                    ? ("shelfClipCursor_" + (historyRow.clip.id || "live"))
                                                    : ""
                                                cursorShape: historyList.draggingId.length > 0
                                                    ? Qt.ClosedHandCursor : Theme.controlCursor
                                            }
                                        }

                                        Loader {
                                            id: clipActions
                                            objectName: "shelfClipActions"
                                            readonly property bool sends: Boolean(historyRow.clip && shelfWin.clipSendDevices.length > 0)
                                            readonly property bool more: Boolean(historyRow.clip && historyRow.clip.id)
                                            anchors.right: parent.right
                                            anchors.rightMargin: 4
                                            y: (shelfWin.clipRowHeight - height) / 2
                                            // Their room is kept before they're there.
                                            width: height * (1 + (sends ? 1 : 0) + (more ? 1 : 0))
                                            height: 32
                                            active: shelfWin.drawn
                                            // Between frames for the rows it opened with; the ones
                                            // made later have theirs at once.
                                            Component.onCompleted: asynchronous = !shelfWin.drawn
                                            sourceComponent: Component {
                                                Row {
                                                    IconButton {
                                                        compact: true
                                                        iconPath: Icons.copy
                                                        label: qsTr("Copy clip")
                                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                                        onClicked: {
                                                            if (!historyRow.clip)
                                                                return
                                                            if (historyRow.clip.id)
                                                                shelfWin.copyHistoryClip(historyRow.clip.id)
                                                            else
                                                                ClipboardOverlays.activateShelfItem("clip", "copy", "")
                                                        }
                                                    }
                                                    IconButton {
                                                        id: sendButton
                                                        objectName: historyRow.clip
                                                            ? ("shelfClipSend_" + (historyRow.clip.id || "live"))
                                                            : ""
                                                        compact: true
                                                        iconPath: Icons.send
                                                        visible: clipActions.sends
                                                        label: qsTr("Send clip")
                                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                                        onClicked: {
                                                            if (!historyRow.clip)
                                                                return
                                                            shelfWin.selectedClip = historyRow.clip
                                                            sendClipMenu.openAt(sendButton, 0, sendButton.height,
                                                                shelfWin.sendMenuEntries(), Theme.focusVisible(sendButton))
                                                        }
                                                    }
                                                    IconButton {
                                                        id: moreButton
                                                        compact: true
                                                        iconPath: Icons.more
                                                        visible: clipActions.more
                                                        label: qsTr("Clip actions")
                                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                                        onClicked: {
                                                            if (!historyRow.clip)
                                                                return
                                                            const clip = historyRow.clip
                                                            shelfWin.selectedClip = clip
                                                            const pinIndex = shelfWin.visiblePinnedClips.findIndex(entry => entry.id === clip.id)
                                                            const choices = []
                                                            if (clip.id)
                                                                choices.push({ key: "pin", label: clip.pinned ? qsTranslate("HomePage", "Unpin")
                                                                    : qsTranslate("HomePage", "Pin"), icon: Icons.pin })
                                                            if (clip.id && clip.kind === "text")
                                                                choices.push({ key: "edit", label: qsTr("Edit clip"), icon: Icons.edit })
                                                            if (clip.pinned && shelfWin.canReorder) {
                                                                choices.push({ key: "up", label: qsTranslate("RailDeviceStack", "Move up"), icon: Icons.chevronUp, enabled: pinIndex > 0 })
                                                                choices.push({ key: "down", label: qsTranslate("RailDeviceStack", "Move down"), icon: Icons.chevronDown,
                                                                    enabled: pinIndex + 1 < shelfWin.visiblePinnedClips.length })
                                                            }
                                                            if (clip.id) {
                                                                choices.push({ separator: true })
                                                                choices.push({ key: "delete", label: qsTranslate("HomePage", "Delete"),
                                                                    icon: Icons.trash, danger: true })
                                                            }
                                                            clipMenu.openAt(moreButton, 0, moreButton.height, choices,
                                                                Theme.focusVisible(moreButton))
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // The whole text, under the row it opened from.
                                        Item {
                                            y: shelfWin.clipRowHeight
                                            width: parent.width
                                            height: historyRow.extra
                                            visible: height > 0
                                            clip: true
                                            opacity: historyRow.expanded ? shelfWin.openStep : 1 - shelfWin.openStep
                                            Loader {
                                                id: clipWhole
                                                x: 10
                                                width: parent.width - 20
                                                active: historyRow.expanded || (historyRow.key.length > 0
                                                    && (shelfWin.closingClip === historyRow.key || shelfWin.heldClip === historyRow.key))
                                                sourceComponent: Component {
                                                    ShelfClipText {
                                                        objectName: "shelfClipText_" + historyRow.key
                                                        width: clipWhole.width
                                                        text: historyRow.clip ? String(historyRow.clip.text || "") : ""
                                                        room: contentFlick.height - shelfWin.clipRowHeight - 24
                                                        startAt: historyRow.expanded ? shelfWin.openScroll : 0
                                                        Component.onCompleted: historyRow.wholeHeight = height
                                                        onHeightChanged: historyRow.wholeHeight = height
                                                        onScrolled: (y) => { if (historyRow.expanded) shelfWin.openScroll = y }
                                                        onTapped: (at) => {
                                                            if (historyRow.clip)
                                                                shelfWin.tapClip(historyRow.clip, historyRow, "text", at)
                                                        }
                                                        onDoubleTapped: {
                                                            if (historyRow.clip)
                                                                shelfWin.doubleTapClip(historyRow.clip)
                                                        }
                                                        onDragStarted: shelfWin.startClipDrag(historyRow.clip)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Collapsible Pinned section (#1386): remembered across opens and restarts.
                            Column {
                                id: pinnedSection
                                width: parent.width
                                spacing: 0
                                visible: shelfWin.visiblePinnedClips.length > 0
                                ListGlide {
                                    id: pinnedGlide
                                    moves: !shelfWin.clipMoving
                                }

                                Item {
                                    id: pinnedHeader
                                    objectName: "shelfPinnedHeader"
                                    width: parent.width
                                    height: 26
                                    activeFocusOnTab: true

                                    Accessible.role: Accessible.Button
                                    Accessible.name: qsTr("Pinned")
                                    Accessible.description: shelfWin.pinnedCollapsed
                                        ? qsTr("Show pinned clips") : qsTr("Hide pinned clips")
                                    Accessible.expandable: true
                                    Accessible.expanded: !shelfWin.pinnedCollapsed
                                    Accessible.onPressAction: shelfWin.togglePinnedCollapsed()

                                    Keys.onPressed: (event) => {
                                        const expandKey = LayoutMirroring.enabled ? Qt.Key_Left : Qt.Key_Right
                                        const collapseKey = LayoutMirroring.enabled ? Qt.Key_Right : Qt.Key_Left
                                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                            shelfWin.togglePinnedCollapsed()
                                            event.accepted = true
                                        } else if (event.key === expandKey && shelfWin.pinnedCollapsed) {
                                            shelfWin.setPinnedCollapsed(false)
                                            event.accepted = true
                                        } else if (event.key === collapseKey && !shelfWin.pinnedCollapsed) {
                                            shelfWin.setPinnedCollapsed(true)
                                            event.accepted = true
                                        }
                                    }

                                    Rectangle {
                                        anchors.fill: parent
                                        radius: Theme.radiusSm
                                        color: pinnedHeaderHover.hovered
                                            ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b,
                                                      Theme.dark ? 0.08 : 0.05)
                                            : "transparent"
                                        border.width: Theme.focusVisible(pinnedHeader) ? 2 : 0
                                        border.color: Theme.primary
                                        Behavior on color {
                                            enabled: !Theme.reduceMotion
                                            ColorAnimation { duration: Theme.fadeFast }
                                        }
                                    }

                                    Row {
                                        anchors.left: parent.left
                                        anchors.leftMargin: 2
                                        anchors.verticalCenter: parent.verticalCenter
                                        spacing: 4

                                        Txt {
                                            objectName: "shelfPinnedTitle"
                                            anchors.verticalCenter: parent.verticalCenter
                                            role: "caption"
                                            weight: 650
                                            muted: true
                                            text: qsTr("Pinned")
                                        }

                                        Icon {
                                            id: pinnedChevron
                                            objectName: "shelfPinnedChevron"
                                            anchors.verticalCenter: parent.verticalCenter
                                            size: Theme.iconXs
                                            name: Icons.chevronDown
                                            color: Theme.surfaceContentVariant
                                            rotation: shelfWin.pinnedCollapsed
                                                ? (LayoutMirroring.enabled ? 90 : -90)
                                                : 0
                                            Lively on rotation {}
                                        }
                                    }

                                    HoverHandler {
                                        id: pinnedHeaderHover
                                        cursorShape: historyList.draggingId.length > 0
                                            ? Qt.ClosedHandCursor : Theme.controlCursor
                                    }
                                    TapHandler {
                                        onTapped: shelfWin.togglePinnedCollapsed()
                                    }
                                }

                                Grow {
                                    id: pinnedBody
                                    objectName: "shelfPinnedBody"
                                    width: parent.width
                                    open: !shelfWin.pinnedCollapsed
                                    moves: !shelfWin.clipMoving

                                    Item {
                                        width: parent.width
                                        height: pinnedColumn.implicitHeight
                                        Column {
                                            id: pinnedColumn
                                            width: parent.width
                                            topPadding: shelfWin.clipRowGap
                                            spacing: shelfWin.clipRowGap

                                            Repeater {
                                                id: pinnedRepeater
                                                model: pinnedRows
                                                delegate: ClipSlot {
                                                    width: historyList.width
                                                    height: shelfWin.clipRowHeight + shelfWin.extraOf(rid)
                                                    row: clipRowComponent
                                                    moves: !shelfWin.clipMoving
                                                    fresh: shelfWin.newClips[rid]
                                                }
                                                Component.onCompleted: pinnedRows.view = pinnedRepeater
                                            }
                                        }
                                    }
                                }
                            }

                            Txt {
                                id: recentHeading
                                width: parent.width
                                height: 23
                                verticalAlignment: Text.AlignVCenter
                                visible: shelfWin.visibleRecentClips.length > 0
                                role: "caption"
                                weight: 650
                                muted: true
                                text: qsTr("Recent")
                                ListGlide {
                                    id: recentGlide
                                    moves: !shelfWin.clipMoving
                                }
                            }

                            // The room of all the recent clips. Their rows stand over it
                            // by themselves (recentView): each moves by the whole of its way.
                            Item {
                                id: recentRoom
                                width: parent.width
                                visible: shelfWin.visibleRecentClips.length > 0
                                height: Math.max(0, shelfWin.recentRowY(shelfWin.visibleRecentClips.length) - shelfWin.clipRowGap)
                                // Worked out rather than read from y, which is 0 until the
                                // column is laid out: every page would look on screen.
                                readonly property real startsAt: historyList.y + recentHeading.y + recentHeading.height
                                    + shelfWin.clipRowGap
                                readonly property real open: shelfWin.openExtra + shelfWin.closingExtra
                                readonly property real from: contentFlick.contentY - startsAt
                                // The pages with rows on screen, and those within a screen of it.
                                readonly property int firstSeen: shelfWin.recentPageAt(from - open)
                                readonly property int lastSeen: shelfWin.recentPageAt(from + contentFlick.height - 1)
                                readonly property int firstNear: shelfWin.recentPageAt(from - contentFlick.height - open)
                                readonly property int lastNear: shelfWin.recentPageAt(from + 2 * contentFlick.height - 1)
                                onFirstNearChanged: shelfWin.wantRecentRows()
                                onLastNearChanged: shelfWin.wantRecentRows()
                            }

                            Txt {
                                width: parent.width
                                height: 23
                                verticalAlignment: Text.AlignVCenter
                                visible: shelfWin.visibleLiveClips.length > 0
                                role: "caption"
                                weight: 650
                                muted: true
                                text: qsTr("Current clipboard")
                                ListGlide {
                                    id: liveGlide
                                    moves: !shelfWin.clipMoving
                                }
                            }

                            Repeater {
                                id: liveView
                                model: liveRows
                                delegate: ClipSlot {
                                    width: historyList.width
                                    height: shelfWin.clipRowHeight + shelfWin.extraOf(rid)
                                    row: clipRowComponent
                                    moves: !shelfWin.clipMoving
                                    fresh: shelfWin.newClips[rid]
                                }
                                Component.onCompleted: liveRows.view = liveView
                            }

                            Txt {
                                width: parent.width
                                visible: shelfWin.historyEmpty
                                horizontalAlignment: Text.AlignHCenter
                                role: "bodySmall"
                                muted: true
                                wrapMode: Text.WordWrap
                                text: shelfWin.history.length === 0 && !shelfWin.liveClip ? qsTranslate("HomePage", "No shared clips yet.")
                                    : qsTr("No matching clips")
                                ListGlide {
                                    id: emptyGlide
                                    moves: !shelfWin.clipMoving
                                }
                            }
                        }

                        // ---- Recent Received Files Card ----
                        Rectangle {
                            id: filesCard
                            readonly property var filesList: {
                                ShelfItems.revision
                                return ShelfItems.items().filter(file => shelfWin.matches(file.name))
                            }
                            visible: shelfWin.filter === "files"

                            width: parent.width
                            implicitHeight: filesColumn.implicitHeight + 16
                            radius: Theme.radiusMd
                            color: Theme.surfaceContainer
                            border.width: Theme.graphite ? 1 : 0
                            border.color: Theme.outlineVariant

                            Column {
                                id: filesColumn
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.top: parent.top
                                anchors.margins: 8
                                spacing: 6
                                // Files that come and go. A search is another list at once.
                                Glides {
                                    moves: shelfWin.filledFilter === "files" && !shelfWin.placing
                                        && pickerAndSearch.search.query.length === 0
                                }

                                Row {
                                    width: parent.width
                                    spacing: 6

                                    Icon {
                                        anchors.verticalCenter: parent.verticalCenter
                                        size: 16
                                        name: Icons.download
                                        color: Theme.surfaceContentVariant
                                    }

                                    Txt {
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "caption"
                                        weight: 600
                                        muted: true
                                        text: qsTr("Recent received files")
                                    }
                                }

                                Rectangle {
                                    width: parent.width
                                    height: 40
                                    radius: Theme.radiusSm
                                    color: Theme.surfaceContainerHigh
                                    visible: filesCard.filesList.length === 0

                                    Txt {
                                        anchors.centerIn: parent
                                        role: "caption"
                                        muted: true
                                        text: pickerAndSearch.search.query.length > 0 ? qsTr("No matching files") : qsTr("No received files yet")
                                    }
                                }

                                Repeater {
                                    // The rows stay as files come and go: a drag on one isn't
                                    // cut short by a change elsewhere.
                                    model: shelfWin.filter === "files" ? ShelfItems : null

                                    delegate: Rectangle {
                                        id: fileRowCard
                                        required property string name
                                        required property string path
                                        required property real size
                                        visible: shelfWin.matches(name)
                                        width: filesColumn.width
                                        height: 44
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHigh

                                        MouseArea {
                                            id: fileRowDrag
                                            anchors.left: parent.left
                                            anchors.top: parent.top
                                            anchors.bottom: parent.bottom
                                            anchors.right: fileActions.left
                                            hoverEnabled: true
                                            cursorShape: Qt.OpenHandCursor

                                            property point pressedAt
                                            property bool dragged: false

                                            Accessible.role: Accessible.Button
                                            Accessible.name: fileRowCard.name
                                            Accessible.onPressAction: ClipboardOverlays.activateShelfItem("file", "open", fileRowCard.path)

                                            onPressed: (mouse) => {
                                                pressedAt = Qt.point(mouse.x, mouse.y)
                                                dragged = false
                                            }
                                            onPositionChanged: (mouse) => {
                                                if (!pressed || dragged || !shelfWin.dragsOut(mouse, pressedAt))
                                                    return
                                                dragged = true
                                                shelfWin.nativeDrag("file", fileRowCard.path, fileRowCard.name)
                                            }

                                            onClicked: {
                                                if (!dragged)
                                                    ClipboardOverlays.activateShelfItem("file", "open", fileRowCard.path)
                                            }

                                            Row {
                                                anchors.fill: parent
                                                anchors.leftMargin: 8
                                                anchors.rightMargin: 4
                                                spacing: 8

                                                Icon {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    size: 18
                                                    name: Icons.folder
                                                    color: Theme.primary
                                                }

                                                Column {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    width: parent.width - 30
                                                    spacing: 1

                                                    Txt {
                                                        width: parent.width
                                                        role: "bodySmall"
                                                        size: 12
                                                        weight: 600
                                                        text: fileRowCard.name
                                                    }

                                                    Txt {
                                                        width: parent.width
                                                        role: "caption"
                                                        size: 10
                                                        muted: true
                                                        text: Format.bytes(fileRowCard.size)
                                                    }
                                                }
                                            }
                                        }

                                        Row {
                                            id: fileActions
                                            anchors.right: parent.right
                                            anchors.rightMargin: 4
                                            anchors.verticalCenter: parent.verticalCenter
                                            spacing: 2

                                            IconButton {
                                                width: 28
                                                height: 28
                                                iconPath: Icons.send
                                                label: ShelfItems.deviceIsPc
                                                    ? qsTr("Send to %1").arg(shelfWin.targetPhoneName)
                                                    : qsTr("Send to phone")
                                                onClicked: shelfWin.queueSendToPhone([fileRowCard.path], "", fileRowCard.name)
                                            }

                                            IconButton {
                                                width: 28
                                                height: 28
                                                iconPath: Icons.openExternal
                                                label: qsTr("Open file")
                                                onClicked: ClipboardOverlays.activateShelfItem("file", "open", fileRowCard.path)
                                            }

                                            IconButton {
                                                width: 28
                                                height: 28
                                                iconPath: Icons.folder
                                                label: qsTr("Show in folder")
                                                onClicked: ClipboardOverlays.activateShelfItem("file", "reveal", fileRowCard.path)
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Txt {
                            width: parent.width
                            visible: shelfWin.filter === "files"
                            horizontalAlignment: Text.AlignHCenter
                            role: "caption"
                            size: 11
                            muted: true
                            wrapMode: Text.WordWrap
                            text: qsTr("Drag a card out to use it, or drop files here to send them.")
                        }
                    }

                    // The recent clips, over the room the list keeps for them.
                    Item {
                        width: parent.width
                        visible: historyList.visible
                        Repeater {
                            id: recentView
                            model: recentRows
                            delegate: ClipSlot {
                                readonly property int place: shelfWin.recentPlaceOf(rid)
                                readonly property int page: Math.floor(place / shelfWin.recentPageRows)
                                y: historyList.y + recentRoom.y + shelfWin.recentRowY(Math.max(0, place))
                                width: historyList.width
                                height: shelfWin.clipRowHeight + shelfWin.extraOf(rid)
                                row: clipRowComponent
                                // The next screenful is made between frames; one that's
                                // scrolled to is finished at once.
                                later: page < recentRoom.firstSeen || page > recentRoom.lastSeen
                                moves: !shelfWin.clipMoving
                                fresh: shelfWin.newClips[rid]
                            }
                            Component.onCompleted: {
                                recentRows.view = recentView
                                shelfWin.fillRows()
                            }
                        }
                    }
                }

                Button {
                    id: clearRecent
                    anchors.right: parent.right
                    visible: shelfWin.filter !== "files" && shelfWin.history.length > 0
                    height: visible ? implicitHeight : 0
                    variant: "text"
                    size: "sm"
                    text: qsTr("Clear history")
                    onClicked: clearMenu.openAt(clearRecent, 0, clearRecent.height, [
                        { key: "15", label: qsTr("Last 15 minutes"), enabled: shelfWin.recentClips.length > 0 },
                        { key: "60", label: qsTr("Last hour"), enabled: shelfWin.recentClips.length > 0 },
                        { key: "480", label: qsTr("Last 8 hours"), enabled: shelfWin.recentClips.length > 0 },
                        { key: "1440", label: qsTr("Last 24 hours"), enabled: shelfWin.recentClips.length > 0 },
                        { separator: true },
                        { key: "all", label: qsTr("Clear all history"), icon: Icons.trash, danger: true }
                    ], Theme.focusVisible(clearRecent))
                    Glide {}
                }

                // ---- Per-Device Drop Zones while dragging (#1297) ----
                Item {
                    id: deviceDropZones
                    objectName: "shelfDeviceDropZones"
                    width: parent.width
                    visible: shelfWin.showDeviceDropZones
                    height: visible ? dropZoneFlow.implicitHeight : 0

                    function syncDeviceDropHover(excluding) {
                        if (!shelfWin || !dropZoneFlow)
                            return
                        if (!visible || !shelfWin.visible || shelfWin.closing) {
                            shelfWin.deviceDropHover = false
                            return
                        }
                        let any = false
                        for (let i = 0; i < dropZoneFlow.children.length; i++) {
                            const c = dropZoneFlow.children[i]
                            if (c && c !== excluding && c.zoneContainsDrag) {
                                any = true
                                break
                            }
                        }
                        shelfWin.deviceDropHover = any
                    }

                    onVisibleChanged: if (!visible) shelfWin.deviceDropHover = false
                    onZonesChanged: syncDeviceDropHover(null)

                    readonly property var zones: {
                        const list = shelfWin.dropTargetDevices.map((d) => ({
                            key: d.id,
                            name: d.name,
                            isPc: Boolean(d.isPc),
                            online: Boolean(d.online),
                            all: false
                        }))
                        if (list.length > 1) {
                            list.push({
                                key: "__all__",
                                name: qsTr("All devices"),
                                isPc: false,
                                online: list.every(d => d.online),
                                all: true
                            })
                        }
                        return list
                    }

                    function handleZoneDrop(zoneKey, drop) {
                        if (shelfWin.draggingClip) {
                            shelfWin.sendClipToTarget(shelfWin.draggingClip, zoneKey)
                            if (drop)
                                drop.accept(Qt.CopyAction)
                            return
                        }
                        const urls = []
                        if (drop && drop.urls) {
                            for (let i = 0; i < drop.urls.length; i++)
                                urls.push(drop.urls[i].toString())
                        }
                        const text = drop && drop.text ? String(drop.text) : ""
                        const ids = zoneKey === "__all__"
                            ? shelfWin.dropTargetDevices.map(d => d.id)
                            : [zoneKey]
                        shelfWin.acceptDropToDevices(urls, text, ids)
                        if (drop)
                            drop.accept(Qt.CopyAction)
                    }

                    Flow {
                        id: dropZoneFlow
                        width: parent.width
                        spacing: 6

                        Repeater {
                            model: deviceDropZones.zones
                            delegate: Rectangle {
                                id: zoneCard
                                required property var modelData
                                objectName: modelData.all ? "shelfDropZone_all" : ("shelfDropZone_" + modelData.key)
                                readonly property int cols: deviceDropZones.zones.length === 1 ? 1 : 2
                                width: Math.floor((dropZoneFlow.width - dropZoneFlow.spacing * (cols - 1)) / cols)
                                height: 48
                                radius: Theme.radiusMd
                                color: zoneContainsDrag ? Theme.primaryContainer : Theme.surfaceContainerHigh
                                border.width: zoneContainsDrag ? 2 : 1
                                border.color: zoneContainsDrag ? Theme.primary : Theme.outlineVariant

                                Behavior on color {
                                    enabled: !Theme.reduceMotion
                                    ColorAnimation { duration: Theme.fadeFast }
                                }

                                DropArea {
                                    id: zoneDrop
                                    anchors.fill: parent
                                    enabled: deviceDropZones.visible && shelfWin.visible && !shelfWin.closing
                                    onEntered: if (enabled) shelfWin.deviceDropHover = true
                                    onExited: deviceDropZones.syncDeviceDropHover(zoneCard)
                                    onEnabledChanged: if (!enabled) deviceDropZones.syncDeviceDropHover(zoneCard)
                                    onDropped: (drop) => {
                                        shelfWin.deviceDropHover = false
                                        deviceDropZones.handleZoneDrop(zoneCard.modelData.key, drop)
                                    }
                                }
                                readonly property bool zoneContainsDrag: zoneDrop.enabled && zoneDrop.containsDrag
                                Component.onDestruction: {
                                    if (deviceDropZones && zoneContainsDrag)
                                        deviceDropZones.syncDeviceDropHover(zoneCard)
                                }

                                Row {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 8

                                    Icon {
                                        anchors.verticalCenter: parent.verticalCenter
                                        size: 16
                                        name: zoneCard.modelData.all ? Icons.send
                                            : (zoneCard.modelData.isPc ? Icons.laptop : Icons.phone)
                                        color: zoneDrop.containsDrag ? Theme.primaryContainerContent : Theme.primary
                                    }

                                    Column {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: Math.max(0, parent.width - 24)
                                        spacing: 1

                                        Txt {
                                            width: parent.width
                                            role: "bodySmall"
                                            weight: 600
                                            elide: Text.ElideRight
                                            color: zoneDrop.containsDrag ? Theme.primaryContainerContent : Theme.surfaceContent
                                            text: zoneCard.modelData.name
                                        }

                                        Txt {
                                            width: parent.width
                                            role: "caption"
                                            size: 10
                                            muted: !zoneDrop.containsDrag
                                            elide: Text.ElideRight
                                            color: zoneDrop.containsDrag ? Theme.primaryContainerContent : Theme.surfaceContentVariant
                                            text: zoneCard.modelData.all
                                                ? qsTr("%n devices", "", shelfWin.dropTargetDevices.length)
                                                : (zoneCard.modelData.online ? qsTr("Online")
                                                    : Iphone.awayWord(zoneCard.modelData.id, qsTr("Offline")))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ---- Drop Zone / Undo Banner ----
                ShelfDropBanner {
                    id: dropBanner
                    shelfWin: shelfWin
                    shelfDropArea: shelfDropArea
                    deviceDropZones: deviceDropZones
                }
            }

            MouseArea {
                id: resizeGrip
                width: 14
                height: 14
                LayoutMirroring.enabled: false
                anchors.bottom: parent.bottom
                cursorShape: leftGrip ? Qt.SizeBDiagCursor : Qt.SizeFDiagCursor
                property point origin
                property size startSize
                property int startX
                property bool manual: false
                // The layer-shell Shelf is anchored to the right, so grow it
                // inward from its left corner on that compositor.
                readonly property bool leftGrip: (shelfWin.compositorPlacesWindow && AppController.layerShellSupported)
                    || Qt.application.layoutDirection === Qt.RightToLeft
                anchors.left: leftGrip ? parent.left : undefined
                anchors.right: leftGrip ? undefined : parent.right
                onPressed: (mouse) => {
                    origin = mapToGlobal(mouse.x, mouse.y)
                    startX = shelfWin.x
                    startSize = Qt.size(shelfWin.width, shelfWin.height)
                    const edge = leftGrip ? Qt.LeftEdge : Qt.RightEdge
                    manual = (shelfWin.compositorPlacesWindow && AppController.layerShellSupported)
                        || !shelfWin.startSystemResize(edge | Qt.BottomEdge)
                }
                onPositionChanged: (mouse) => {
                    if (!manual || !pressed)
                        return
                    const current = mapToGlobal(mouse.x, mouse.y)
                    shelfWin.width = Math.max(shelfWin.minimumWidth, Math.min(shelfWin.maximumWidth,
                        startSize.width + (leftGrip ? origin.x - current.x : current.x - origin.x)))
                    if (leftGrip && !shelfWin.compositorPlacesWindow)
                        shelfWin.x = startX + startSize.width - shelfWin.width
                    shelfWin.height = Math.max(shelfWin.minimumHeight, Math.min(shelfWin.maximumHeight,
                        startSize.height + current.y - origin.y))
                }
            }

            // Keep the closed-hand cursor across the whole Shelf while dragging a pinned clip (#1376).
            Item {
                anchors.fill: parent
                z: 50
                visible: historyList.draggingId.length > 0
                HoverHandler {
                    objectName: "shelfPinDragCursor"
                    cursorShape: Qt.ClosedHandCursor
                }
            }

            ContextMenu { id: deviceMenu }

            ContextMenu {
                id: sendClipMenu
                objectName: "shelfSendClipMenu"
                onChosen: (key) => shelfWin.sendClipToTarget(shelfWin.selectedClip, key)
            }

            ContextMenu {
                id: incognitoMenu
                objectName: "shelfIncognitoMenu"
                onChosen: (key) => ClipboardOverlays.startIncognito(Number(key))
            }

            ContextMenu {
                id: clearMenu
                objectName: "shelfClearMenu"
                onChosen: (key) => {
                    if (key === "all") {
                        clearSheet.removePinned = false
                        clearSheet.open()
                    }
                    else
                        ClipboardOverlays.clearClipboardHistoryRange(Number(key))
                }
            }

            ContextMenu {
                id: clipMenu
                onChosen: (key) => {
                    const clip = shelfWin.selectedClip
                    if (!clip)
                        return
                    switch (key) {
                    case "pin":
                        ClipboardOverlays.pinClipboardHistory(clip.id, !clip.pinned)
                        break
                    case "edit":
                        shelfWin.promote()
                        editSheet.editText.text = clip.text
                        editSheet.open()
                        editSheet.editText.forceActiveFocus()
                        break
                    case "up": shelfWin.moveClip(clip.id, -1); break
                    case "down": shelfWin.moveClip(clip.id, 1); break
                    case "delete": ClipboardOverlays.deleteClipboardHistory(clip.id); break
                    }
                }
            }

            ShelfEditSheet {
                id: editSheet
                shelfWin: shelfWin
            }

            ShelfClearSheet {
                id: clearSheet
            }
        }
    }
}
