// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// The Shelf stays lightweight by using the shared clipboard history previews,
// a virtualized ListView with incremental diffing, and lazy off-thread image
// thumbnails (`image://clipthumb/<id>`). It stays warm briefly after closing
// for instant reopen and unloads when idle. It takes focus when it opens and
// closes when focus goes elsewhere. Over a full-screen app it opens without
// focus instead (taking it can minimise a game) until a click into search or
// an edit needs the keyboard; while it has no focus, a click outside it closes
// it. A press outside closes it once the button comes up away from it, not as
// it goes down: dragging a file in from another app starts with one (#1324).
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
        && !deviceMenu.opened && !clipMenu.opened && !sendClipMenu.opened && !clearMenu.opened
        && !clearSheet.opened && !editSheet.opened && !headerMove.active && !resizeGrip.pressed
    property bool trackingGeometry: false
    property bool geometryDirty: false
    readonly property var controls: JSON.parse(Preferences.shelfControls || "{}")
    // Overrideable in tests so the timer fires in milliseconds instead of seconds (#1344).
    property int autoCloseMs: Math.max(0, Number(controls.autoCloseSeconds) || 0) * 1000
    readonly property bool autoClosePending: autoCloseTimer.running
    readonly property bool showClipDevice: controls.showClipDevice !== false
    readonly property bool pinnedCollapsed: Boolean(controls.pinnedCollapsed)
    readonly property bool pasteOnDoubleClick: controls.pasteOnDoubleClick !== false
    onPinnedCollapsedChanged: {
        if (pinnedCollapsed) {
            historyListView.draggingId = ""
            historyListView.dropBeforeId = ""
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
    width: 440
    height: 620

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
            ? AppController.shelfWorkArea(0, 0, 0, 0)
            : AppController.shelfWorkArea(...candidate))
        if (area[2] <= 0 || area[3] <= 0)
            return
        const w = remembered ? remembered[2] : width
        const h = remembered ? remembered[3] : height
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
        const area = JSON.parse(AppController.shelfWorkArea(x, y, width, height))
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
        const area = JSON.parse(AppController.shelfWorkArea(x, y, width, height))
        if (area[2] <= 0 || area[3] <= 0)
            return
        const rect = clampGeometry([x, y, width, height], area)
        if (rect[0] !== x || rect[1] !== y || rect[2] !== width || rect[3] !== height)
            place(rect)
    }

    onXChanged: scheduleGeometrySave()
    onYChanged: scheduleGeometrySave()
    onWidthChanged: scheduleGeometrySave()
    onHeightChanged: scheduleGeometrySave()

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
        if (AppController.copyClipboardHistory(id) && controls.closeOnCopy && !keepOpen)
            dismiss()
    }

    function pasteHistoryClip(id) {
        cancelAutoClose()
        const clipId = id ? String(id) : ""
        if (!pasteOnDoubleClick) {
            if (clipId.length > 0)
                copyHistoryClip(clipId)
            else
                AppController.activateShelfItem("clip", "copy", "")
            return
        }
        const outcome = AppController.pasteClipboardHistory(clipId)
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
    readonly property var visibleLiveClips: filter === "files" || !liveClip ? [] : [liveClip].filter(clipMatches)
    readonly property bool canReorder: visiblePinnedClips.length > 1
    readonly property var history: {
        try {
            return JSON.parse(AppController.clipboardHistory)
        } catch (e) {
            return []
        }
    }
    readonly property var historyPolicy: JSON.parse(AppController.clipboardHistoryPolicy || "{}")

    // Where a clip came from, worded as Home words it (#1280): the device it
    // came from, or the devices this PC sent it to. The bare name read as
    // where it was copied, so a clip copied here showed a phone. What's on
    // the clipboard now, with no history to come from, says nothing.
    function clipSourceFields(id, incoming, deviceName) {
        if (!id)
            return ""
        if (incoming)
            return deviceName ? qsTranslate("HomePage", "From %1").arg(deviceName)
                              : qsTranslate("HomePage", "From phone")
        return deviceName ? qsTranslate("HomePage", "Sent to %1").arg(deviceName)
                          : qsTranslate("HomePage", "From this PC")
    }

    function clipSource(clip) {
        if (!clip)
            return ""
        return clipSourceFields(clip.id, Boolean(clip.incoming), clip.deviceName || "")
    }
    readonly property var pinnedClips: history.filter(clip => clip.pinned)
    readonly property var recentClips: history.filter(clip => !clip.pinned)
    readonly property var liveClip: history.length === 0 && shelfData.currentClip
        && !shelfData.currentClip.id ? shelfData.currentClip : null
    readonly property var historyRows: {
        if (filter === "files")
            return []
        const rows = []
        if (visiblePinnedClips.length > 0) {
            rows.push({ heading: qsTranslate("HomePage", "Pinned"), isPinnedHeading: true })
            if (!pinnedCollapsed) {
                for (const clip of visiblePinnedClips)
                    rows.push({ clip: clip })
            }
        }
        if (visibleRecentClips.length > 0) {
            rows.push({ heading: qsTranslate("AppsPage", "Recent"), isPinnedHeading: false })
            for (const clip of visibleRecentClips)
                rows.push({ clip: clip })
        }
        if (visibleLiveClips.length > 0) {
            rows.push({ heading: qsTr("Current clipboard"), isPinnedHeading: false })
            for (const clip of visibleLiveClips)
                rows.push({ clip: clip })
        }
        return rows
    }

    ListModel { id: historyModel }

    function rowEntryFor(row) {
        if (row.clip) {
            const clip = row.clip
            const id = String(clip.id || "")
            const kind = String(clip.kind || "text")
            const text = String(clip.text || "")
            const preview = typeof clip.preview === "string" && clip.preview.length > 0
                ? clip.preview
                : (kind === "image" ? "" : text.replace(/\s*\n\s*/g, " "))
            return {
                rid: "clip:" + (id || "live"),
                isHeading: false,
                isPinnedHeading: false,
                heading: "",
                clipId: id,
                kind: kind,
                clipType: clipType(clip),
                text: text,
                preview: preview,
                truncated: Boolean(clip.truncated),
                thumbUrl: String(clip.thumbUrl || ""),
                imageDataUrl: String(clip.imageDataUrl || ""),
                deviceName: String(clip.deviceName || ""),
                incoming: Boolean(clip.incoming),
                timestamp: Number(clip.timestamp) || 0,
                pinned: Boolean(clip.pinned)
            }
        }
        const title = String(row.heading || "")
        return {
            rid: "#heading:" + title,
            isHeading: true,
            isPinnedHeading: Boolean(row.isPinnedHeading),
            heading: title,
            clipId: "",
            kind: "",
            clipType: "",
            text: "",
            preview: "",
            truncated: false,
            thumbUrl: "",
            imageDataUrl: "",
            deviceName: "",
            incoming: false,
            timestamp: 0,
            pinned: false
        }
    }

    function updateModelRow(index, entry) {
        const cur = historyModel.get(index)
        if (cur.isHeading !== entry.isHeading) historyModel.setProperty(index, "isHeading", entry.isHeading)
        if (cur.isPinnedHeading !== entry.isPinnedHeading) historyModel.setProperty(index, "isPinnedHeading", entry.isPinnedHeading)
        if (cur.heading !== entry.heading) historyModel.setProperty(index, "heading", entry.heading)
        if (cur.clipId !== entry.clipId) historyModel.setProperty(index, "clipId", entry.clipId)
        if (cur.kind !== entry.kind) historyModel.setProperty(index, "kind", entry.kind)
        if (cur.clipType !== entry.clipType) historyModel.setProperty(index, "clipType", entry.clipType)
        if (cur.text !== entry.text) historyModel.setProperty(index, "text", entry.text)
        if (cur.preview !== entry.preview) historyModel.setProperty(index, "preview", entry.preview)
        if (cur.truncated !== entry.truncated) historyModel.setProperty(index, "truncated", entry.truncated)
        if (cur.thumbUrl !== entry.thumbUrl) historyModel.setProperty(index, "thumbUrl", entry.thumbUrl)
        if (cur.imageDataUrl !== entry.imageDataUrl) historyModel.setProperty(index, "imageDataUrl", entry.imageDataUrl)
        if (cur.deviceName !== entry.deviceName) historyModel.setProperty(index, "deviceName", entry.deviceName)
        if (cur.incoming !== entry.incoming) historyModel.setProperty(index, "incoming", entry.incoming)
        if (cur.timestamp !== entry.timestamp) historyModel.setProperty(index, "timestamp", entry.timestamp)
        if (cur.pinned !== entry.pinned) historyModel.setProperty(index, "pinned", entry.pinned)
    }

    // Incrementally diffs `historyRows` into `historyModel` so filter switches,
    // search updates, and new clips keep existing ListView delegates alive.
    function syncHistoryModel() {
        if (filter === "files")
            return
        const rows = historyRows
        const wanted = {}
        const entries = []
        for (let i = 0; i < rows.length; i++) {
            const entry = rowEntryFor(rows[i])
            if (wanted[entry.rid] === true)
                continue
            wanted[entry.rid] = true
            entries.push(entry)
        }
        let structureChanged = false
        for (let i = historyModel.count - 1; i >= 0; i--) {
            if (wanted[historyModel.get(i).rid] !== true) {
                historyModel.remove(i)
                structureChanged = true
            }
        }
        for (let i = 0; i < entries.length; i++) {
            const entry = entries[i]
            if (i < historyModel.count && historyModel.get(i).rid === entry.rid) {
                updateModelRow(i, entry)
                continue
            }
            let from = -1
            for (let j = i + 1; j < historyModel.count; j++) {
                if (historyModel.get(j).rid === entry.rid) {
                    from = j
                    break
                }
            }
            if (from >= 0) {
                historyModel.move(from, i, 1)
                updateModelRow(i, entry)
                structureChanged = true
            } else {
                historyModel.insert(i, entry)
                structureChanged = true
            }
        }
        if (structureChanged && historyListView && historyListView.visible)
            historyListView.forceLayout()
    }

    onHistoryRowsChanged: syncHistoryModel()

    function matches(value) {
        return String(value || "").toLocaleLowerCase().includes(search.query)
    }

    function clipType(clip) {
        if (clip.clipType)
            return clip.clipType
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
        AppController.setShelfWatchingOutside(watchOutside)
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
        if (AppController.shelfPointerHeld()) {
            droppedWhileHeld = false
            heldAway = true
        } else {
            closeOnFocusLoss()
        }
    }

    // While the press is held, and while a drag is still over it (the drop
    // lands just after the button comes up), nothing changes.
    function checkHeldAway() {
        if (!heldAway || AppController.shelfPointerHeld() || shelfDropArea.containsDrag || deviceDropHover)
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
        AppController.closeShelf()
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
            return
        }
        try {
            AppController.startShelfDrag(kind, id, text)
        } finally {
            nativeDragActive = false
            draggingClip = null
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
            AppController.movePinnedClipboardHistory(movedId, visibleBeforeId)
            return
        }
        const lastVisible = visible[visible.length - 1]
        const lastAllIndex = pinnedClips.findIndex(clip => clip.id === lastVisible.id)
        const afterLast = lastAllIndex >= 0 ? pinnedClips[lastAllIndex + 1] : null
        AppController.movePinnedClipboardHistory(movedId, afterLast ? afterLast.id : "")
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

    readonly property string targetPhoneName: shelfData.hasDevice && shelfData.deviceName.length > 0
        ? shelfData.deviceName
        : qsTr("phone")

    // Paired devices sorted online first, for per-device drop zones (#1297).
    readonly property var sortedDevices: {
        const list = (shelfData.devices || []).slice()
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
            hint: d.online ? "" : qsTr("Offline")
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
        else if (shelfData.deviceId)
            ids = [String(shelfData.deviceId)]
        if (ids.length === 0 && !shelfData.hasDevice) {
            // Nothing to send to: the app says no phone is paired yet.
            AppController.dropToShelf("", cleanUrls, cleanText)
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
            const dev = (shelfData.devices || []).find(d => d.id === pendingDeviceId)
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
        const allDevices = shelfData.devices || []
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
                AppController.sendClipboardHistory(ids[i], clipId)
            justDropped = destinations.length > 0
            dropConfirmTimer.restart()
        } else if (urls.length > 0 || text.trim().length > 0) {
            for (let i = 0; i < ids.length; i++)
                AppController.dropToShelf(ids[i], urls, text)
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

    readonly property var shelfData: {
        if (!AppController.shelfItems || AppController.shelfItems === "") {
            return ({
                hasDevice: false,
                deviceName: "",
                deviceIsPc: false,
                latestPhoto: null,
                latestScreenshot: null,
                currentClip: null,
                recentFiles: []
            })
        }
        try {
            return JSON.parse(AppController.shelfItems)
        } catch (e) {
            return ({
                hasDevice: false,
                deviceName: "",
                deviceIsPc: false,
                latestPhoto: null,
                latestScreenshot: null,
                currentClip: null,
                recentFiles: []
            })
        }
    }

    function formatBytes(bytes) {
        const b = Number(bytes) || 0
        const locale = Qt.locale()
        if (b < 1024)
            return qsTr("%1 B").arg(b)
        if (b < 1024 * 1024)
            return qsTr("%1 KB").arg(locale.toString(b / 1024, "f", 1))
        if (b < 1024 * 1024 * 1024)
            return qsTr("%1 MB").arg(locale.toString(b / (1024 * 1024), "f", 1))
        return qsTr("%1 GB").arg(locale.toString(b / (1024 * 1024 * 1024), "f", 2))
    }

    // Hides the window while keeping its QML tree and ListView delegates warm
    // for an instant reopen; App.qml destroys it after an idle period.
    function hideForReuse() {
        cancelAutoClose()
        activationCheck.stop()
        geometryTimer.stop()
        outsideWatchSync.stop()
        activateLater.stop()
        dropConfirmTimer.stop()
        slideAnim.stop()
        saveGeometry()
        commitPendingSend()
        deviceMenu.close()
        clipMenu.close()
        sendClipMenu.close()
        clearMenu.close()
        editSheet.close()
        clearSheet.close()
        draggingClip = null
        deviceDropHover = false
        historyListView.draggingId = ""
        historyListView.dropBeforeId = ""
        closing = true
        trackingGeometry = false
        visible = false
    }

    // Re-shows a kept-warm Shelf with fresh transient state.
    function prepareReopen(nextEdgeZone, nextEdgeOnLeft) {
        edgeZone = nextEdgeZone
        edgeOnLeft = Boolean(nextEdgeOnLeft)
        closing = false
        wasActive = false
        focusRefused = false
        heldAway = false
        droppedWhileHeld = false
        keptByDrop = false
        keepOpen = false
        nativeDragActive = false
        draggingClip = null
        deviceDropHover = false
        historyListView.draggingId = ""
        historyListView.dropBeforeId = ""
        selectedClip = null
        justDropped = false
        undoCancelled = false
        filter = "all"
        search.text = ""
        if (historyListView && historyListView.contentY !== historyListView.originY)
            historyListView.contentY = historyListView.originY
        if (filesFlick)
            filesFlick.contentY = 0
        restoreGeometry()
        noActivate = AppController.shelfNoActivate
        AppController.styleShelfWindow()
        visible = true
        Qt.callLater(() => { trackingGeometry = true })
        if (!noActivate)
            activateLater.start()
        if (!Theme.reduceMotion) {
            slideAnim.restart()
        }
    }

    Component.onCompleted: {
        restoreGeometry()
        noActivate = AppController.shelfNoActivate
        AppController.styleShelfWindow()
        visible = true
        syncHistoryModel()
        Qt.callLater(() => { trackingGeometry = true })
        if (!noActivate)
            activateLater.start()
        if (!Theme.reduceMotion) {
            slideAnim.restart()
        }
    }

    onVisibleChanged: {
        if (visible) {
            Qt.callLater(() => AppController.styleShelfWindow())
        } else if (undoPending) {
            commitPendingSend()
        }
    }

    onFilterChanged: {
        cancelAutoClose()
        if (filter === "files") {
            if (filesFlick)
                filesFlick.contentY = 0
        } else if (historyListView && historyListView.contentY !== historyListView.originY) {
            historyListView.contentY = historyListView.originY
        }
    }
    onKeepOpenChanged: {
        if (keepOpen)
            cancelAutoClose()
        AppController.styleShelfWindow()
    }
    onNativeDragActiveChanged: {
        if (nativeDragActive)
            cancelAutoClose()
        else if (visible && wasActive && !active && !keepOpen)
            Qt.callLater(() => {
                if (visible && !active)
                    pressedAway()
            })
        AppController.styleShelfWindow()
    }

    onActiveChanged: {
        if (active) {
            // Opened to be used: typing searches straight away.
            if (!wasActive && !search.activeFocus)
                search.forceActiveFocus()
            wasActive = true
            heldAway = false
            keptByDrop = false
            cancelAutoClose()
            if (nativeFocusGrabSupported)
                AppController.styleShelfWindow()
        } else if (wasActive && keepOpen && visible) {
            Qt.callLater(() => {
                if (shelfWin.visible && !shelfWin.active)
                    AppController.noteShelfTarget()
            })
        } else if (wasActive && !keepOpen && !nativeDragActive && !nativeFocusGrabSupported) {
            Qt.callLater(() => {
                if (visible && !active)
                    pressedAway()
            })
        }
    }

    Connections {
        target: AppController
        function onShelfPressedAway() { shelfWin.pressedAway() }
    }

    Component.onDestruction: saveGeometry()

    onClosing: (event) => {
        event.accepted = false
        dismiss()
    }

    Shortcut {
        sequences: [StandardKey.Find]
        enabled: !deviceMenu.opened && !clipMenu.opened && !sendClipMenu.opened && !editSheet.opened && !clearSheet.opened && !clearMenu.opened
        onActivated: {
            search.forceActiveFocus()
            search.selectAll()
        }
    }

    Shortcut {
        objectName: "shelfCancelShortcut"
        sequences: [StandardKey.Cancel]
        enabled: !deviceMenu.opened && !clipMenu.opened && !sendClipMenu.opened && !editSheet.opened && !clearSheet.opened && !clearMenu.opened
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
        width: shelfWin.width
        height: shelfWin.height

        transform: Translate {
            id: slideTransform
            x: 0
        }

        NumberAnimation {
            id: slideAnim
            target: slideTransform
            property: "x"
            from: 24
            to: 0
            duration: Theme.reduceMotion ? 0 : 180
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
                    drop.acceptProposedAction()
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
                            onClicked: AppController.refreshShelf()
                        }

                        IconButton {
                            objectName: "shelfIncognito"
                            iconPath: Icons.eyeOff
                            tonal: Boolean(shelfWin.historyPolicy.incognito)
                            enabled: Boolean(AppController.clipboardHistoryPolicy)
                            label: qsTr("Incognito mode")
                            Accessible.checkable: true
                            Accessible.checked: Boolean(shelfWin.historyPolicy.incognito)
                            onClicked: AppController.applyClipboardHistoryPolicy(
                                !shelfWin.historyPolicy.incognito, shelfWin.historyPolicy.items,
                                shelfWin.historyPolicy.seconds)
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
                        width: parent.width - 16
                        anchors.centerIn: parent
                        role: "bodySmall"
                        wrapMode: Text.WordWrap
                        color: Theme.primaryContainerContent
                        text: qsTr("Incognito is on. New clips aren't saved.")
                    }
                }


                Row {
                    id: pickerAndSearch
                    width: parent.width
                    height: 36
                    spacing: 12

                    ShelfDevicePicker {
                        id: devicePicker
                        width: Math.min(implicitWidth, pickerAndSearch.width * 0.37)
                        anchors.verticalCenter: parent.verticalCenter
                        menu: deviceMenu
                        devices: shelfWin.shelfData.devices || []
                        currentId: shelfWin.shelfData.deviceId || ""
                        text: shelfWin.shelfData.hasDevice
                            ? shelfWin.shelfData.deviceName
                            : qsTr("No phone connected")
                        onPicked: (deviceId) => AppController.setShelfDevice(deviceId)
                    }

                    Rectangle {
                        width: pickerAndSearch.width - devicePicker.width - pickerAndSearch.spacing
                        height: parent.height
                        radius: Theme.graphite ? Theme.radiusSm : Theme.pill(height)
                        color: Theme.surfaceContainerHighest
                        border.width: search.activeFocus ? 2 : 1
                        border.color: search.activeFocus ? Theme.primary : Theme.outlineVariant

                        Icon {
                            id: searchIcon
                            anchors.left: parent.left
                            anchors.leftMargin: 11
                            anchors.verticalCenter: parent.verticalCenter
                            name: Icons.search
                            size: Theme.iconSm
                            color: Theme.surfaceContentVariant
                        }

                        TextInput {
                            id: search
                            objectName: "shelfSearch"
                            readonly property string query: text.trim().toLocaleLowerCase()
                            onQueryChanged: {
                                if (shelfWin.filter === "files") {
                                    if (filesFlick)
                                        filesFlick.contentY = 0
                                } else if (historyListView && historyListView.contentY !== historyListView.originY) {
                                    historyListView.contentY = historyListView.originY
                                }
                            }
                            anchors.left: searchIcon.right
                            anchors.leftMargin: 8
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            activeFocusOnTab: true
                            clip: true
                            font.family: Theme.fontUi
                            font.variableAxes: Theme.fieldAxes
                            font.pixelSize: Theme.textPx(13)
                            renderType: Theme.textRenderType
                            color: Theme.surfaceContent
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.primaryContainerContent
                            selectByMouse: true
                            Accessible.name: qsTr("Search Shelf")

                            Txt {
                                width: parent.width
                                role: "bodySmall"
                                muted: true
                                visible: Theme.hintShown(search)
                                text: qsTr("Search Shelf")
                                elide: Text.ElideRight
                            }
                        }

                        // Typing needs focus: a press here takes it, and still
                        // reaches the field underneath.
                        MouseArea {
                            objectName: "shelfSearchFocus"
                            anchors.fill: parent
                            enabled: shelfWin.noActivate || shelfWin.focusRefused
                            onPressed: (mouse) => {
                                shelfWin.promote()
                                search.forceActiveFocus()
                                mouse.accepted = false
                            }
                        }
                    }
                }

                Flow {
                    id: filters
                    width: parent.width
                    spacing: 6

                    Repeater {
                        model: [
                            { key: "all", label: qsTranslate("TimelinePage", "All") },
                            { key: "text", label: qsTranslate("SettingsPage", "Text") },
                            { key: "links", label: qsTranslate("TimelinePage", "Links") },
                            { key: "images", label: qsTr("Images") },
                            { key: "files", label: qsTranslate("TimelinePage", "Files") }
                        ]
                        delegate: Chip {
                            required property var modelData
                            objectName: "shelfFilterChip_" + modelData.key
                            text: modelData.label
                            selected: shelfWin.filter === modelData.key
                            interactive: true
                            Accessible.checkable: true
                            Accessible.checked: selected
                            onClicked: shelfWin.filter = modelData.key
                        }
                    }
                }

                // ---- Scrollable Shelf Content ----
                Item {
                    id: contentArea
                    width: parent.width
                    height: Math.max(0, parent.height - 72 - filters.height - clearRecent.height - dropBanner.height - deviceDropZones.height - incognitoNotice.height
                        - mainColumn.spacing * (3 + (clearRecent.visible ? 1 : 0) + (dropBanner.visible ? 1 : 0) + (deviceDropZones.visible ? 1 : 0) + (incognitoNotice.visible ? 1 : 0)))
                    clip: true

                    ListView {
                        id: historyListView
                        objectName: "shelfHistoryList"
                        property string draggingId: ""
                        property string dropBeforeId: ""
                        anchors.fill: parent
                        visible: shelfWin.filter !== "files"
                        model: historyModel
                        spacing: 6
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        cacheBuffer: 240
                        onHeightChanged: if (height > 0 && visible && count > 0) forceLayout()

                        // Dragging works in any filter with 2+ visible pinned clips (#1393).
                        function beforeIdAt(y, movedId) {
                            for (let i = 0; i < historyModel.count; i++) {
                                const entry = historyModel.get(i)
                                if (entry.isHeading || !entry.pinned || entry.clipId === movedId)
                                    continue
                                const row = historyListView.itemAtIndex(i)
                                if (row && y < row.y + row.height / 2)
                                    return entry.clipId
                            }
                            return ""
                        }

                        delegate: Item {
                            id: historyRow
                            required property string rid
                            required property bool isHeading
                            required property bool isPinnedHeading
                            required property string heading
                            required property string clipId
                            required property string kind
                            required property string clipType
                            required property string text
                            required property string preview
                            required property bool truncated
                            required property string thumbUrl
                            required property string imageDataUrl
                            required property string deviceName
                            required property bool incoming
                            required property double timestamp
                            required property bool pinned

                            readonly property bool isClip: !isHeading
                            readonly property bool isImage: isClip && kind === "image"
                            readonly property string thumbSource: isClip ? (thumbUrl || imageDataUrl) : ""
                            readonly property bool showThumb: isImage || thumbSource.length > 0
                            readonly property string accessibleClipName: isClip
                                ? (isImage && clipDetails.text
                                    ? clipTitle.text + ", " + clipDetails.text : clipTitle.text)
                                    .replace(/\s+/g, " ").trim().slice(0, 120)
                                : ""
                            readonly property bool dragTarget: Boolean(isClip && pinned && historyListView.draggingId.length > 0
                                && (clipId === historyListView.dropBeforeId
                                    || (!historyListView.dropBeforeId && shelfWin.visiblePinnedClips.length > 0
                                        && clipId === shelfWin.visiblePinnedClips[shelfWin.visiblePinnedClips.length - 1].id)))
                            width: historyListView.width
                            height: isClip ? 54 : (isPinnedHeading ? 26 : 23)

                            function clipObject() {
                                return {
                                    id: clipId,
                                    kind: kind,
                                    clipType: clipType,
                                    text: text,
                                    preview: preview,
                                    truncated: truncated,
                                    thumbUrl: thumbUrl,
                                    imageDataUrl: imageDataUrl,
                                    deviceName: deviceName,
                                    incoming: incoming,
                                    timestamp: timestamp,
                                    pinned: pinned
                                }
                            }

                            Txt {
                                width: parent.width
                                anchors.verticalCenter: parent.verticalCenter
                                visible: historyRow.isHeading && !historyRow.isPinnedHeading
                                role: "caption"
                                weight: 650
                                muted: true
                                text: historyRow.heading
                            }

                            // Collapsible Pinned header (#1386): remembered across opens and restarts.
                            Item {
                                id: pinnedHeader
                                visible: historyRow.isHeading && historyRow.isPinnedHeading
                                objectName: visible ? "shelfPinnedHeader" : ""
                                anchors.fill: parent
                                activeFocusOnTab: visible

                                Accessible.role: Accessible.Button
                                Accessible.name: qsTranslate("HomePage", "Pinned")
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
                                        objectName: pinnedHeader.visible ? "shelfPinnedTitle" : ""
                                        anchors.verticalCenter: parent.verticalCenter
                                        role: "caption"
                                        weight: 650
                                        muted: true
                                        text: historyRow.heading
                                    }

                                    Icon {
                                        id: pinnedChevron
                                        objectName: pinnedHeader.visible ? "shelfPinnedChevron" : ""
                                        anchors.verticalCenter: parent.verticalCenter
                                        size: Theme.iconXs
                                        name: Icons.chevronDown
                                        color: Theme.surfaceContentVariant
                                        rotation: shelfWin.pinnedCollapsed
                                            ? (LayoutMirroring.enabled ? 90 : -90)
                                            : 0
                                        Behavior on rotation {
                                            enabled: !Theme.reduceMotion
                                            NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
                                        }
                                    }
                                }

                                HoverHandler {
                                    id: pinnedHeaderHover
                                    enabled: pinnedHeader.visible
                                    cursorShape: historyListView.draggingId.length > 0
                                        ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                                }
                                TapHandler {
                                    enabled: pinnedHeader.visible
                                    onTapped: shelfWin.togglePinnedCollapsed()
                                }
                            }

                            Rectangle {
                                id: clipCard
                                anchors.fill: parent
                                visible: historyRow.isClip
                                radius: Theme.radiusMd
                                color: Theme.surfaceContainer
                                border.width: pinDrag.active ? 2 : (Theme.graphite ? 1 : 0)
                                border.color: pinDrag.active ? Theme.primary : Theme.outlineVariant

                                HoverHandler {
                                    id: clipCardHover
                                    cursorShape: historyListView.draggingId.length > 0
                                        ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                                }

                                Rectangle {
                                    visible: historyRow.dragTarget
                                    x: 3
                                    y: historyListView.dropBeforeId ? -3 : parent.height + 1
                                    width: parent.width - 6
                                    height: 2
                                    radius: 1
                                    color: Theme.primary
                                }

                                Item {
                                    id: reorderHandle
                                    objectName: historyRow.isClip ? ("shelfReorderHandle_" + historyRow.clipId) : ""
                                    visible: Boolean(historyRow.isClip && historyRow.pinned && shelfWin.canReorder)
                                    width: visible ? 26 : 0
                                    anchors.left: parent.left
                                    anchors.top: parent.top
                                    anchors.bottom: parent.bottom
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
                                        objectName: historyRow.isClip ? ("shelfReorderCursor_" + historyRow.clipId) : ""
                                        cursorShape: (pinHold.active || pinDrag.active || historyListView.draggingId.length > 0)
                                            ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                                    }
                                    DragHandler {
                                        id: pinDrag
                                        target: null
                                        xAxis.enabled: false
                                        property bool cancelled: false
                                        function updateDropPosition() {
                                            const y = reorderHandle.mapToItem(historyListView.contentItem, centroid.position).y
                                            historyListView.dropBeforeId = historyListView.beforeIdAt(y, historyListView.draggingId)
                                        }
                                        onCentroidChanged: if (active) updateDropPosition()
                                        onCanceled: cancelled = true
                                        onActiveChanged: {
                                            if (active) {
                                                cancelled = false
                                                historyListView.draggingId = historyRow.clipId
                                                updateDropPosition()
                                            } else {
                                                const id = historyListView.draggingId
                                                const before = historyListView.dropBeforeId
                                                historyListView.draggingId = ""
                                                historyListView.dropBeforeId = ""
                                                if (!cancelled && id)
                                                    shelfWin.movePinnedBeforeVisible(id, before)
                                            }
                                        }
                                    }
                                }

                                Item {
                                    id: clipPreview
                                    objectName: historyRow.isClip
                                        ? ("shelfClipPreview_" + (historyRow.clipId || "live"))
                                        : ""
                                    anchors.left: reorderHandle.right
                                    anchors.leftMargin: reorderHandle.visible ? 0 : 10
                                    anchors.right: clipActions.left
                                    anchors.rightMargin: 5
                                    anchors.verticalCenter: parent.verticalCenter
                                    height: 42

                                    Rectangle {
                                        id: clipThumbBox
                                        anchors.left: parent.left
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 48
                                        height: 36
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHigh
                                        visible: historyRow.showThumb

                                        Icon {
                                            anchors.centerIn: parent
                                            size: 16
                                            name: Icons.photo
                                            color: Theme.surfaceContentVariant
                                            visible: clipThumb.status !== Image.Ready
                                        }

                                        RoundedImage {
                                            id: clipThumb
                                            objectName: "shelfClipThumb"
                                            anchors.fill: parent
                                            radius: Theme.radiusSm
                                            fillMode: Image.PreserveAspectFit
                                            sourceSize: Qt.size(144, 108)
                                            visible: historyRow.thumbSource.length > 0
                                            source: visible ? historyRow.thumbSource : ""
                                        }
                                    }

                                    Column {
                                        anchors.left: parent.left
                                        anchors.leftMargin: historyRow.showThumb ? 56 : 0
                                        anchors.right: parent.right
                                        anchors.verticalCenter: parent.verticalCenter
                                        spacing: 2
                                        Txt {
                                            id: clipTitle
                                            width: parent.width
                                            role: "bodySmall"
                                            weight: 600
                                            textFormat: Text.PlainText
                                            elide: Text.ElideRight
                                            Accessible.role: Accessible.StaticText
                                            Accessible.name: historyRow.accessibleClipName
                                            text: !historyRow.isClip ? "" : historyRow.isImage
                                                ? qsTranslate("HomePage", "Image") : historyRow.preview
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
                                            text: historyRow.isClip ? [
                                                shelfWin.showClipDevice
                                                    ? shelfWin.clipSourceFields(historyRow.clipId, historyRow.incoming, historyRow.deviceName)
                                                    : "",
                                                historyRow.timestamp > 0
                                                    ? new Date(historyRow.timestamp * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)
                                                    : ""
                                            ].filter(Boolean).join(" · ") : ""
                                        }
                                    }

                                    TapHandler {
                                        enabled: historyRow.isClip
                                        onDoubleTapped: {
                                            if (!historyRow.isClip)
                                                return
                                            shelfWin.pasteHistoryClip(historyRow.clipId || "")
                                        }
                                    }
                                    DragHandler {
                                        target: null
                                        grabPermissions: PointerHandler.CanTakeOverFromItems
                                        enabled: historyRow.isClip
                                        onActiveChanged: {
                                            if (active && historyRow.isClip)
                                                shelfWin.startClipDrag(historyRow.clipObject())
                                        }
                                    }
                                    HoverHandler {
                                        id: clipHover
                                        objectName: historyRow.isClip
                                            ? ("shelfClipCursor_" + (historyRow.clipId || "live"))
                                            : ""
                                        cursorShape: historyListView.draggingId.length > 0
                                            ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                                    }
                                }

                                Row {
                                    id: clipActions
                                    anchors.right: parent.right
                                    anchors.rightMargin: 4
                                    anchors.verticalCenter: parent.verticalCenter
                                    IconButton {
                                        compact: true
                                        iconPath: Icons.copy
                                        label: qsTr("Copy clip")
                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                        onClicked: {
                                            if (!historyRow.isClip)
                                                return
                                            if (historyRow.clipId)
                                                shelfWin.copyHistoryClip(historyRow.clipId)
                                            else
                                                AppController.activateShelfItem("clip", "copy", "")
                                        }
                                    }
                                    IconButton {
                                        id: sendButton
                                        objectName: historyRow.isClip
                                            ? ("shelfClipSend_" + (historyRow.clipId || "live"))
                                            : ""
                                        compact: true
                                        iconPath: Icons.send
                                        visible: Boolean(historyRow.isClip && shelfWin.clipSendDevices.length > 0)
                                        label: qsTr("Send clip")
                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                        onClicked: {
                                            if (!historyRow.isClip)
                                                return
                                            shelfWin.selectedClip = historyRow.clipObject()
                                            sendClipMenu.openAt(sendButton, 0, sendButton.height,
                                                shelfWin.sendMenuEntries(), Theme.focusVisible(sendButton))
                                        }
                                    }
                                    IconButton {
                                        id: moreButton
                                        compact: true
                                        iconPath: Icons.more
                                        visible: Boolean(historyRow.isClip && historyRow.clipId)
                                        label: qsTr("Clip actions")
                                        Accessible.name: historyRow.accessibleClipName ? label + ", " + historyRow.accessibleClipName : label
                                        onClicked: {
                                            if (!historyRow.isClip)
                                                return
                                            const clip = historyRow.clipObject()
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
                    }

                    Txt {
                        width: parent.width
                        visible: shelfWin.filter !== "files" && historyModel.count === 0
                        horizontalAlignment: Text.AlignHCenter
                        role: "bodySmall"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: shelfWin.history.length === 0 && !shelfWin.liveClip ? qsTranslate("HomePage", "No shared clips yet.")
                            : qsTr("No matching clips")
                    }

                    Flickable {
                        id: filesFlick
                        anchors.fill: parent
                        visible: shelfWin.filter === "files"
                        contentWidth: width
                        contentHeight: cardsColumn.implicitHeight
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds

                        Column {
                            id: cardsColumn
                            width: parent.width
                            spacing: 10

                            // ---- Camera Roll Row: Latest Photo & Latest Screenshot ----
                            Row {
                                width: parent.width
                                spacing: 8
                                visible: shelfWin.filter === "files" && (
                                    (shelfWin.shelfData.latestPhoto && shelfWin.matches(shelfWin.shelfData.latestPhoto.name))
                                    || (shelfWin.shelfData.latestScreenshot && shelfWin.matches(shelfWin.shelfData.latestScreenshot.name))
                                    || search.query.length === 0)

                                Repeater {
                                    model: [
                                        {
                                            slotKind: "photo",
                                            title: qsTr("Latest photo"),
                                            emptyText: qsTr("No recent photo"),
                                            icon: Icons.photo,
                                            item: shelfWin.shelfData.latestPhoto
                                        },
                                        {
                                            slotKind: "screenshot",
                                            title: qsTr("Latest screenshot"),
                                            emptyText: qsTr("No recent screenshot"),
                                            icon: Icons.camera,
                                            item: shelfWin.shelfData.latestScreenshot
                                        }
                                    ]

                                    delegate: Rectangle {
                                        id: mediaCard
                                        readonly property var itemData: modelData.item
                                        readonly property bool hasItem: itemData !== null && itemData !== undefined
                                        readonly property string thumbSource: hasItem ? (itemData.thumbUrl || itemData.thumbnailDataUrl || "") : ""
                                        readonly property string targetRef: hasItem ? (itemData.localPath || itemData.id || "") : ""
                                        // Only a file on this PC can be sent: a photo still on the phone
                                        // has just a thumbnail here, which isn't the picture.
                                        readonly property string sendUrl: hasItem && itemData.localPath ? itemData.localPath : ""

                                        property real flickOffsetX: 0
                                        property real flickOffsetY: 0

                                        visible: search.query.length === 0 || (hasItem && shelfWin.matches(itemData.name))
                                        width: Math.floor((cardsColumn.width - 8) / 2)
                                        height: 152
                                        radius: Theme.radiusMd
                                        color: Theme.surfaceContainer
                                        border.width: mediaDragArea.flicking ? 1.5 : (Theme.graphite ? 1 : 0)
                                        border.color: mediaDragArea.flicking ? Theme.primary : Theme.outlineVariant
                                        z: (flickOffsetY !== 0 || mediaDragArea.flicking) ? 10 : 0

                                        transform: Translate {
                                            x: mediaCard.flickOffsetX
                                            y: mediaCard.flickOffsetY
                                        }

                                        Behavior on flickOffsetX {
                                            enabled: !Theme.reduceMotion && !mediaDragArea.pressed
                                            SpringAnimation { spring: 4.5; damping: 0.35; epsilon: 0.25 }
                                        }

                                        Behavior on flickOffsetY {
                                            enabled: !Theme.reduceMotion && !mediaDragArea.pressed && !mediaFlickAnim.running
                                            SpringAnimation { spring: 4.5; damping: 0.35; epsilon: 0.25 }
                                        }

                                        SequentialAnimation {
                                            id: mediaFlickAnim
                                            NumberAnimation {
                                                target: mediaCard
                                                property: "flickOffsetY"
                                                to: -54
                                                duration: Theme.reduceMotion ? 0 : 140
                                                easing.type: Easing.OutBack
                                            }
                                            SpringAnimation {
                                                target: mediaCard
                                                property: "flickOffsetY"
                                                to: 0
                                                spring: 4.5
                                                damping: 0.35
                                                epsilon: 0.25
                                            }
                                        }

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
                                                    name: modelData.icon
                                                    color: Theme.surfaceContentVariant
                                                }

                                                Txt {
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    width: parent.width - 21
                                                    role: "caption"
                                                    weight: 600
                                                    muted: true
                                                    text: modelData.title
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
                                                        text: modelData.emptyText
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

                                                    property real pressX: 0
                                                    property real pressY: 0
                                                    property real lastY: 0
                                                    property double lastTime: 0
                                                    property real velY: 0
                                                    property bool dragged: false
                                                    property bool flicking: false

                                                    Accessible.role: Accessible.Button
                                                    Accessible.name: mediaCard.hasItem
                                                        ? (modelData.title + ": " + mediaCard.itemData.name)
                                                        : modelData.emptyText
                                                    Accessible.onPressAction: {
                                                        if (mediaCard.hasItem)
                                                            AppController.activateShelfItem(modelData.slotKind, "open", mediaCard.targetRef)
                                                    }

                                                    onPressed: (mouse) => {
                                                        pressX = mouse.x
                                                        pressY = mouse.y
                                                        lastY = mouse.y
                                                        lastTime = Date.now()
                                                        velY = 0
                                                        dragged = false
                                                        flicking = false
                                                    }

                                                    onPositionChanged: (mouse) => {
                                                        if (!pressed || dragged || !mediaCard.hasItem)
                                                            return
                                                        const dx = mouse.x - pressX
                                                        const dy = mouse.y - pressY
                                                        const now = Date.now()
                                                        const dt = Math.max(1, now - lastTime)
                                                        velY = ((mouse.y - lastY) * 1000.0) / dt
                                                        lastY = mouse.y
                                                        lastTime = now

                                                        if (dy < -8 && Math.abs(dy) >= Math.abs(dx) * 0.75) {
                                                            flicking = true
                                                            mediaCard.flickOffsetX = dx * 0.2
                                                            mediaCard.flickOffsetY = Math.max(-68, dy * 0.65)
                                                        } else if (!flicking && (dx * dx + dy * dy > 64)) {
                                                            dragged = true
                                                            mediaCard.flickOffsetX = 0
                                                            mediaCard.flickOffsetY = 0
                                                            shelfWin.nativeDrag(
                                                                modelData.slotKind,
                                                                mediaCard.targetRef,
                                                                mediaCard.itemData.name
                                                            )
                                                        }
                                                    }

                                                    onReleased: (mouse) => {
                                                        if (!flicking)
                                                            return
                                                        const dy = mouse.y - pressY
                                                        const shouldSend = (dy < -24 && velY < -280) || (dy < -48)
                                                        flicking = false
                                                        dragged = true
                                                        mediaCard.flickOffsetX = 0
                                                        if (shouldSend && mediaCard.sendUrl.length > 0) {
                                                            mediaFlickAnim.restart()
                                                            shelfWin.queueSendToPhone([mediaCard.sendUrl], "", mediaCard.itemData.name)
                                                        } else {
                                                            mediaCard.flickOffsetY = 0
                                                        }
                                                    }

                                                    onCanceled: {
                                                        flicking = false
                                                        mediaCard.flickOffsetX = 0
                                                        mediaCard.flickOffsetY = 0
                                                    }

                                                    onClicked: {
                                                        if (!dragged && mediaCard.hasItem) {
                                                            AppController.activateShelfItem(
                                                                modelData.slotKind,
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
                                                        iconPath: Icons.copy
                                                        label: qsTr("Copy")
                                                        onClicked: AppController.activateShelfItem(
                                                            modelData.slotKind,
                                                            "copy",
                                                            mediaCard.targetRef
                                                        )
                                                    }

                                                    IconButton {
                                                        width: 24
                                                        height: 24
                                                        iconPath: Icons.openExternal
                                                        label: qsTr("Open")
                                                        onClicked: AppController.activateShelfItem(
                                                            modelData.slotKind,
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

                            // ---- Recent Received Files Card ----
                        Rectangle {
                            id: filesCard
                            readonly property var filesList: (shelfWin.shelfData.recentFiles || [])
                                .filter(file => shelfWin.matches(file.name))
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
                                        text: search.query.length > 0 ? qsTr("No matching files") : qsTr("No received files yet")
                                    }
                                }

                                Repeater {
                                    model: filesCard.filesList

                                    delegate: Rectangle {
                                        id: fileRowCard
                                        width: filesColumn.width
                                        height: 44
                                        radius: Theme.radiusSm
                                        color: Theme.surfaceContainerHigh
                                        border.width: fileRowDrag.flicking ? 1.5 : 0
                                        border.color: Theme.primary
                                        z: (flickOffsetY !== 0 || fileRowDrag.flicking) ? 10 : 0

                                        property real flickOffsetX: 0
                                        property real flickOffsetY: 0

                                        transform: Translate {
                                            x: fileRowCard.flickOffsetX
                                            y: fileRowCard.flickOffsetY
                                        }

                                        Behavior on flickOffsetX {
                                            enabled: !Theme.reduceMotion && !fileRowDrag.pressed
                                            SpringAnimation { spring: 4.5; damping: 0.35; epsilon: 0.25 }
                                        }

                                        Behavior on flickOffsetY {
                                            enabled: !Theme.reduceMotion && !fileRowDrag.pressed && !fileFlickAnim.running
                                            SpringAnimation { spring: 4.5; damping: 0.35; epsilon: 0.25 }
                                        }

                                        SequentialAnimation {
                                            id: fileFlickAnim
                                            NumberAnimation {
                                                target: fileRowCard
                                                property: "flickOffsetY"
                                                to: -54
                                                duration: Theme.reduceMotion ? 0 : 140
                                                easing.type: Easing.OutBack
                                            }
                                            SpringAnimation {
                                                target: fileRowCard
                                                property: "flickOffsetY"
                                                to: 0
                                                spring: 4.5
                                                damping: 0.35
                                                epsilon: 0.25
                                            }
                                        }

                                        MouseArea {
                                            id: fileRowDrag
                                            anchors.left: parent.left
                                            anchors.top: parent.top
                                            anchors.bottom: parent.bottom
                                            anchors.right: fileActions.left
                                            hoverEnabled: true
                                            cursorShape: Qt.OpenHandCursor

                                            property real pressX: 0
                                            property real pressY: 0
                                            property real lastY: 0
                                            property double lastTime: 0
                                            property real velY: 0
                                            property bool dragged: false
                                            property bool flicking: false

                                            Accessible.role: Accessible.Button
                                            Accessible.name: modelData.name
                                            Accessible.onPressAction: AppController.activateShelfItem("file", "open", modelData.path)

                                            onPressed: (mouse) => {
                                                pressX = mouse.x
                                                pressY = mouse.y
                                                lastY = mouse.y
                                                lastTime = Date.now()
                                                velY = 0
                                                dragged = false
                                                flicking = false
                                            }

                                            onPositionChanged: (mouse) => {
                                                if (!pressed || dragged)
                                                    return
                                                const dx = mouse.x - pressX
                                                const dy = mouse.y - pressY
                                                const now = Date.now()
                                                const dt = Math.max(1, now - lastTime)
                                                velY = ((mouse.y - lastY) * 1000.0) / dt
                                                lastY = mouse.y
                                                lastTime = now

                                                if (dy < -8 && Math.abs(dy) >= Math.abs(dx) * 0.75) {
                                                    flicking = true
                                                    fileRowCard.flickOffsetX = dx * 0.2
                                                    fileRowCard.flickOffsetY = Math.max(-68, dy * 0.65)
                                                } else if (!flicking && (dx * dx + dy * dy > 64)) {
                                                    dragged = true
                                                    fileRowCard.flickOffsetX = 0
                                                    fileRowCard.flickOffsetY = 0
                                                    shelfWin.nativeDrag("file", modelData.path, modelData.name)
                                                }
                                            }

                                            onReleased: (mouse) => {
                                                if (!flicking)
                                                    return
                                                const dy = mouse.y - pressY
                                                const shouldSend = (dy < -24 && velY < -280) || (dy < -48)
                                                flicking = false
                                                dragged = true
                                                fileRowCard.flickOffsetX = 0
                                                if (shouldSend && modelData.path && modelData.path.length > 0) {
                                                    fileFlickAnim.restart()
                                                    shelfWin.queueSendToPhone([modelData.path], "", modelData.name)
                                                } else {
                                                    fileRowCard.flickOffsetY = 0
                                                }
                                            }

                                            onCanceled: {
                                                flicking = false
                                                fileRowCard.flickOffsetX = 0
                                                fileRowCard.flickOffsetY = 0
                                            }

                                            onClicked: {
                                                if (!dragged)
                                                    AppController.activateShelfItem("file", "open", modelData.path)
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
                                                        text: modelData.name
                                                    }

                                                    Txt {
                                                        width: parent.width
                                                        role: "caption"
                                                        size: 10
                                                        muted: true
                                                        text: shelfWin.formatBytes(modelData.size)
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
                                                label: shelfWin.shelfData.deviceIsPc
                                                    ? qsTr("Send to %1").arg(shelfWin.targetPhoneName)
                                                    : qsTr("Send to phone")
                                                onClicked: {
                                                    fileFlickAnim.restart()
                                                    shelfWin.queueSendToPhone([modelData.path], "", modelData.name)
                                                }
                                            }

                                            IconButton {
                                                width: 28
                                                height: 28
                                                iconPath: Icons.openExternal
                                                label: qsTr("Open file")
                                                onClicked: AppController.activateShelfItem("file", "open", modelData.path)
                                            }

                                            IconButton {
                                                width: 28
                                                height: 28
                                                iconPath: Icons.folder
                                                label: qsTr("Show in folder")
                                                onClicked: AppController.activateShelfItem("file", "reveal", modelData.path)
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
                            text: shelfWin.shelfData.deviceIsPc
                                ? qsTr("Flick any card up to send to %1, drag out to use, or drop files in").arg(shelfWin.targetPhoneName)
                                : qsTr("Flick any card up to send to phone, drag out to use, or drop files in")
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
                }

                // ---- Per-Device Drop Zones while dragging (#1297) ----
                Item {
                    id: deviceDropZones
                    objectName: "shelfDeviceDropZones"
                    width: parent.width
                    visible: shelfWin.showDeviceDropZones
                    height: visible ? dropZoneFlow.implicitHeight : 0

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
                                drop.acceptProposedAction()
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
                            drop.acceptProposedAction()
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
                                color: zoneDrop.containsDrag ? Theme.primaryContainer : Theme.surfaceContainerHigh
                                border.width: zoneDrop.containsDrag ? 2 : 1
                                border.color: zoneDrop.containsDrag ? Theme.primary : Theme.outlineVariant

                                Behavior on color {
                                    enabled: !Theme.reduceMotion
                                    ColorAnimation { duration: Theme.fadeFast }
                                }

                                DropArea {
                                    id: zoneDrop
                                    anchors.fill: parent
                                    enabled: deviceDropZones.visible
                                    onEntered: shelfWin.deviceDropHover = true
                                    onExited: {
                                        let any = false
                                        for (let i = 0; i < dropZoneFlow.children.length; i++) {
                                            const c = dropZoneFlow.children[i]
                                            if (c && c.zoneContainsDrag) { any = true; break }
                                        }
                                        shelfWin.deviceDropHover = any
                                    }
                                    onDropped: (drop) => {
                                        shelfWin.deviceDropHover = false
                                        deviceDropZones.handleZoneDrop(zoneCard.modelData.key, drop)
                                    }
                                }
                                readonly property bool zoneContainsDrag: zoneDrop.containsDrag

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
                                                ? qsTr("%1 devices").arg(shelfWin.dropTargetDevices.length)
                                                : (zoneCard.modelData.online ? qsTr("Online") : qsTr("Offline"))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ---- Drop Zone / Undo Banner ----
                Rectangle {
                    id: dropBanner
                    width: parent.width
                    height: visible ? 48 : 0
                    visible: !deviceDropZones.visible && (shelfDropArea.containsDrag || shelfWin.undoPending
                        || shelfWin.justDropped || shelfWin.undoCancelled)
                    radius: Theme.radiusMd
                    clip: true
                    color: shelfDropArea.containsDrag || shelfWin.undoPending
                        ? Theme.primaryContainer
                        : (shelfWin.justDropped ? Theme.secondaryContainer : Theme.surfaceContainerLow)
                    border.width: 1
                    border.color: shelfDropArea.containsDrag || shelfWin.undoPending ? Theme.primary : Theme.outlineVariant

                    Accessible.role: Accessible.StaticText
                    Accessible.name: shelfWin.undoPending
                        ? undoBannerText.text
                        : dropLabel.text

                    Behavior on color {
                        enabled: !Theme.reduceMotion
                        ColorAnimation { duration: Theme.fadeFast }
                    }

                    // Normal drop / confirmation state
                    Row {
                        anchors.centerIn: parent
                        spacing: 8
                        visible: !shelfWin.undoPending

                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 18
                            name: shelfWin.justDropped ? Icons.check : Icons.send
                            color: shelfDropArea.containsDrag
                                ? Theme.primaryContainerContent
                                : (shelfWin.justDropped ? Theme.secondaryContainerContent : Theme.primary)
                        }

                        Txt {
                            id: dropLabel
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            weight: 600
                            color: shelfDropArea.containsDrag
                                ? Theme.primaryContainerContent
                                : (shelfWin.justDropped ? Theme.secondaryContainerContent : Theme.surfaceContent)
                            text: shelfDropArea.containsDrag
                                ? qsTr("Release to send to %1").arg(shelfWin.targetPhoneName)
                                : (shelfWin.justDropped
                                    ? (shelfWin.sentToMultipleDevices
                                        ? (shelfWin.sentAnyOfflineDevice
                                            ? qsTr("Sent; offline devices queued")
                                            : qsTr("Sent to all devices"))
                                        : (shelfWin.sentToOnlineDevice
                                            ? qsTr("Sent to %1").arg(shelfWin.sendDeviceName)
                                            : qsTr("Queued for %1").arg(shelfWin.sendDeviceName)))
                                    : (shelfWin.undoCancelled
                                        ? qsTr("Send cancelled")
                                        : qsTr("Drop or flick items here to send")))
                        }
                    }

                    // 3-second "Sending to <phone>… [Undo]" bar
                    Item {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 10
                        visible: shelfWin.undoPending

                        Row {
                            anchors.left: parent.left
                            anchors.right: undoBtn.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 8

                            Icon {
                                anchors.verticalCenter: parent.verticalCenter
                                size: 18
                                name: Icons.send
                                color: Theme.primaryContainerContent
                            }

                            Txt {
                                id: undoBannerText
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width - 26
                                role: "bodySmall"
                                weight: 600
                                elide: Text.ElideRight
                                color: Theme.primaryContainerContent
                                text: shelfWin.pendingLabel.length > 0
                                    ? qsTr("Sending %1 to %2…").arg(shelfWin.pendingLabel).arg(shelfWin.sendDeviceName)
                                    : qsTr("Sending to %1…").arg(shelfWin.sendDeviceName)
                            }
                        }

                        Button {
                            id: undoBtn
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            text: qsTr("Undo")
                            onClicked: shelfWin.cancelPendingSend()
                        }
                    }

                    // Countdown progress bar along the bottom edge of the Undo pill
                    Rectangle {
                        anchors.left: parent.left
                        anchors.bottom: parent.bottom
                        height: 3
                        width: parent.width * Math.max(0, Math.min(1, shelfWin.undoProgress))
                        color: Theme.primary
                        visible: shelfWin.undoPending
                    }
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
                visible: historyListView.draggingId.length > 0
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
                id: clearMenu
                objectName: "shelfClearMenu"
                onChosen: (key) => {
                    if (key === "all") {
                        clearSheet.removePinned = false
                        clearSheet.open()
                    }
                    else
                        AppController.clearClipboardHistoryRange(Number(key))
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
                        AppController.pinClipboardHistory(clip.id, !clip.pinned)
                        break
                    case "edit":
                        shelfWin.promote()
                        editText.text = (clip.id && typeof AppController.clipboardHistoryText === "function")
                            ? (AppController.clipboardHistoryText(clip.id) || clip.text)
                            : clip.text
                        editSheet.open()
                        editText.forceActiveFocus()
                        break
                    case "up": shelfWin.moveClip(clip.id, -1); break
                    case "down": shelfWin.moveClip(clip.id, 1); break
                    case "delete": AppController.deleteClipboardHistory(clip.id); break
                    }
                }
            }

            Sheet {
                id: editSheet
                Column {
                    width: parent.width
                    spacing: 12
                    Txt { text: qsTr("Edit clip"); role: "headline" }
                    Rectangle {
                        width: parent.width
                        height: 110
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHigh
                        border.width: editText.activeFocus ? 2 : 1
                        border.color: editText.activeFocus ? Theme.primary : Theme.outlineVariant
                        Flickable {
                            id: editFlick
                            width: parent.width - 16
                            height: parent.height - 16
                            anchors.centerIn: parent
                            contentHeight: editText.implicitHeight
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds
                            TextEdit {
                                id: editText
                                width: parent.width
                                focus: true
                                activeFocusOnTab: true
                                textFormat: TextEdit.PlainText
                                wrapMode: TextEdit.Wrap
                                selectByMouse: true
                                font.family: Theme.fontUi
                                font.pixelSize: Theme.textPx(14)
                                color: Theme.surfaceContent
                                selectionColor: Theme.primaryContainer
                                selectedTextColor: Theme.primaryContainerContent
                                Accessible.name: qsTr("Clip text")
                                onCursorRectangleChanged: {
                                    const cursorBottom = cursorRectangle.y + cursorRectangle.height
                                    if (cursorBottom > editFlick.contentY + editFlick.height)
                                        editFlick.contentY = cursorBottom - editFlick.height
                                    else if (cursorRectangle.y < editFlick.contentY)
                                        editFlick.contentY = cursorRectangle.y
                                }
                            }
                        }
                    }
                    Row {
                        anchors.right: parent.right
                        spacing: 6
                        Button { text: qsTranslate("HomePage", "Cancel"); variant: "text"; onClicked: editSheet.close() }
                        Button {
                            text: qsTranslate("HomePage", "Save")
                            enabled: editText.text.trim().length > 0
                            onClicked: {
                                AppController.editClipboardHistoryText(shelfWin.selectedClip.id, editText.text)
                                editSheet.close()
                            }
                        }
                    }
                }
            }

            Sheet {
                id: clearSheet
                // Pinned clips stay unless this is ticked (#1303).
                property bool removePinned: false
                Column {
                    width: parent.width
                    spacing: 12
                    Txt { text: qsTr("Clear all clipboard history?"); role: "headline" }
                    Txt {
                        width: parent.width
                        wrapMode: Text.WordWrap
                        text: clearSheet.removePinned
                            ? qsTr("Deletes all the clips kept on this PC, pinned ones too. What's on the clipboard now and received files stay.")
                            : qsTr("Deletes the clips kept on this PC. Pinned clips, what's on the clipboard now and received files stay.")
                    }
                    Chip {
                        objectName: "shelfClearRemovePinned"
                        interactive: true
                        iconPath: clearSheet.removePinned ? Icons.check : ""
                        text: qsTr("Also remove pinned clips")
                        selected: clearSheet.removePinned
                        onClicked: clearSheet.removePinned = !clearSheet.removePinned
                        Accessible.role: Accessible.CheckBox
                        Accessible.checkable: true
                        Accessible.checked: selected
                    }
                    Row {
                        anchors.right: parent.right
                        spacing: 6
                        Button { text: qsTranslate("HomePage", "Cancel"); variant: "text"; onClicked: clearSheet.close() }
                        Button {
                            iconPath: Icons.trash
                            text: qsTr("Clear all history")
                            onClicked: {
                                if (clearSheet.removePinned)
                                    AppController.clearClipboardHistory()
                                else
                                    AppController.clearUnpinnedClipboardHistory()
                                clearSheet.close()
                            }
                        }
                    }
                }
            }
        }
    }
}
