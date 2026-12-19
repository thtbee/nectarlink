// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import QtQuick.Shapes
import app.nectarlink

// Dynamic Island-style floating pill anchored at the top or bottom of the primary
// monitor (340×40px compact, expanding smoothly to 380×88px on hover or incoming call).
// Stays hidden when idle (unless set to show always, #1310) and surfaces live activity:
//   1. Incoming / active phone call (caller name + Answer / Mute / On PC / Hang up)
//   2. File transfer in progress (circular progress ring + transfer title & speed)
//   3. Active media playback on Phone or PC (album art + scrolling song title + Play/Pause & Next)
Window {
    id: islandWin
    // Right-to-left languages (Arabic) mirror the whole window.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true
    // The Island's right-click menu opens against this window (app_helpers.cpp).
    objectName: "nectarIsland"
    property bool layerShellActive: false

    // GNOME on Wayland lets no app keep its own window on top. The "PiP on top"
    // extension does it for windows titled like this, for those who have it.
    title: onWayland && !layerShellActive ? qsTr("Nectar Island") + " - PiP" : qsTr("Nectar Island")
    // Clicks pass through while it's waiting with nothing to show (see keptForMinutes),
    // while hidden, and while it makes way for a window under it (see yielding).
    flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus
        | (hasActivity && !yielding && !briefHidden && !islandHidden ? 0 : Qt.WindowTransparentForInput)
    color: "transparent"

    readonly property bool anchoredPosition: !inMenuBar && !onWayland
    readonly property var primaryScreen: Qt.application.screens.length > 0 ? Qt.application.screens[0] : null
    readonly property int availW: primaryScreen && primaryScreen.desktopAvailableWidth > 0
        ? primaryScreen.desktopAvailableWidth
        : (Screen.desktopAvailableWidth > 0 ? Screen.desktopAvailableWidth : 1920)
    readonly property int availH: primaryScreen && primaryScreen.desktopAvailableHeight > 0
        ? primaryScreen.desktopAvailableHeight
        : (Screen.desktopAvailableHeight > 0 ? Screen.desktopAvailableHeight : 1080)

    // The work area (the screen minus the taskbar, wherever the taskbar is). Qt only knows
    // its size, so the OS reports the position; refreshed when the work area, scale or screens change.
    property var workArea: AppController.workArea()
    readonly property int workAreaKey: availW * 100000 + availH
    // Windows can still return the old SPI_GETWORKAREA right as Qt signals a
    // display change, so re-read once the change settles (#1572).
    property int workAreaSettleMs: 300
    function refreshWorkArea() {
        workArea = AppController.workArea()
    }
    function scheduleWorkAreaRefresh() {
        refreshWorkArea()
        if (islandReady && anchoredPosition)
            workAreaSettleTimer.restart()
    }
    Timer {
        id: workAreaSettleTimer
        interval: islandWin.workAreaSettleMs
        repeat: false
        onTriggered: {
            if (!islandWin.anchoredPosition)
                return
            islandWin.refreshWorkArea()
            islandWin.driftRetries = 0
            islandWin.restorePosition()
        }
    }
    onWorkAreaKeyChanged: scheduleWorkAreaRefresh()
    // workArea comes from the primary monitor (SPI_GETWORKAREA on Windows), so divide by
    // the primary screen's DPR rather than whichever screen Qt momentarily reports (#1507).
    readonly property real dpr: primaryScreen && primaryScreen.devicePixelRatio > 0
        ? primaryScreen.devicePixelRatio
        : (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)
    onDprChanged: scheduleWorkAreaRefresh()
    readonly property real fallbackX: primaryScreen ? primaryScreen.virtualX : Screen.virtualX
    readonly property real fallbackY: primaryScreen ? primaryScreen.virtualY : Screen.virtualY
    readonly property real areaX: workArea && workArea.width ? workArea.x / dpr : fallbackX
    readonly property real areaY: workArea && workArea.height ? workArea.y / dpr : fallbackY
    readonly property real areaW: workArea && workArea.width ? workArea.width / dpr : availW
    readonly property real areaH: workArea && workArea.height ? workArea.height / dpr : availH

    // Which edge of the screen (#472): "top" or "bottom". Plain Wayland keeps top so a dragged spot isn't fought.
    readonly property bool atBottom: !inMenuBar && Preferences.nectarIslandEdge === "bottom"
        && (!onWayland || layerShellActive || placedByHyprland)
    readonly property int dropInFrom: atBottom ? 18 : -18
    // Where it sits along that edge (#472): "left", "center" or "right".
    readonly property string position: inMenuBar ? "center" : Preferences.nectarIslandPosition
    // Always dark, or the app's own light or dark (#325).
    readonly property bool light: Preferences.nectarIslandLook === "theme" && !Theme.dark
    readonly property color ink: light ? Theme.surfaceContent : "#FFFFFF"
    // The app's accent, or its dark-mode accent on the dark pill, so icons,
    // rings and percentages still show when the app is light.
    readonly property color accent: light ? Theme.primary : Theme.primaryOnDark
    readonly property color accentContent: light ? Theme.primaryContent : Theme.primaryContentOnDark
    // Errors (a muted microphone, a failed transfer) in the theme's red for
    // the pill's own lightness.
    readonly property color danger: light ? Theme.error : Tokens.data.themes.bloom.status.dark.error
    // Icons on the dark pill get the lighter grade (light ink looks heavier).
    readonly property real iconGrade: light ? Theme.iconGradeLight : Theme.iconGradeDark
    function wash(alpha) { return light ? Qt.rgba(0, 0, 0, alpha * 0.7) : Qt.rgba(1, 1, 1, alpha) }

    // ---- Track active media across all rows of MediaList (Phone + This PC) ----
    property string mediaDeviceId: ""
    property string mediaPlayerId: ""
    property string mediaApp: ""
    property string mediaTitle: ""
    property string mediaArtist: ""
    property string mediaArt: ""
    property bool mediaPlaying: false
    property bool mediaCanPlay: true
    property bool mediaCanPause: true
    property bool mediaCanNext: true
    property bool mediaCanPrev: true
    property real mediaDuration: 0
    property real mediaPosition: 0
    // When mediaPosition was current, as JavaScript time.
    property real mediaPositionAt: 0
    // Phones only report the position when it jumps, so it's counted forward here.
    property real mediaNow: Date.now()
    readonly property real mediaPositionNow: mediaPosition
        + (mediaPlaying ? Math.max(0, mediaNow - mediaPositionAt) : 0)

    Timer {
        interval: 1000
        repeat: true
        running: islandWin.visible && islandWin.expanded
            && islandWin.mediaPlaying && islandWin.mediaDuration > 0 && islandWin.mode === "media"
        onRunningChanged: if (running) islandWin.mediaNow = Date.now()
        onTriggered: islandWin.mediaNow = Date.now()
    }

    // ---- Track active file transfer ----
    property string activeTransferId: ""
    property string activeTransferTitle: ""
    // The last one's title and saved file, kept for "Transfer complete": its row
    // can go before the count of active transfers drops.
    property string finishedTransferTitle: ""
    property string finishedTransferId: ""
    property bool finishedTransferIncoming: false
    property string finishedTransferSavedPath: ""
    property real activeTransferProgress: 0
    property real activeTransferRate: 0
    property bool activeTransferIncoming: false
    property bool transferJustFinished: false
    property bool transferFailed: false
    readonly property color transferEndColor: transferFailed ? danger : accent
    // Transfer IDs hidden from the Island without cancelling them.
    property var dismissedTransfers: ({})
    property bool allTransfersDismissed: false

    // ---- Transient notification toast (only when a new phone notification arrives) ----
    property bool notificationToastActive: false
    property int notificationToastMs: 4200
    property int transferDoneMs: 3200
    // Shorter than awayToYieldMs (500 ms), so leaving hover dismisses cleanly
    // before step-aside shrinks the pill to a small dot.
    property int toastLeaveMs: 400
    property bool notificationToastExpired: false
    property bool transferDoneExpired: false
    // Pointer is on the Island: hovered, menu open, claimed over a window, or resting to claim it.
    readonly property bool pointerOnPill: pillHover.hovered
        || islandMenu.opened
        || (claimed && awayMs === 0)
        || (yielding && restedMs > 0)
    // Taken once, not bound: a binding could catch up before onAlertRevisionChanged
    // runs, and the first notification after starting wouldn't show.
    property int lastNotificationAlertRevision: 0
    Timer {
        id: notificationToastTimer
        interval: islandWin.notificationToastMs
        repeat: false
        onTriggered: {
            if (islandWin.pointerOnPill)
                islandWin.notificationToastExpired = true
            else
                islandWin.notificationToastActive = false
        }
    }
    Timer {
        id: toastLeaveTimer
        interval: islandWin.toastLeaveMs
        repeat: false
        onTriggered: {
            if (islandWin.pointerOnPill)
                return
            if (islandWin.notificationToastExpired) {
                islandWin.notificationToastActive = false
                islandWin.notificationToastExpired = false
            }
            if (islandWin.transferDoneExpired) {
                islandWin.clearTransferDone()
            }
        }
    }
    onPointerOnPillChanged: {
        if (pointerOnPill) {
            toastLeaveTimer.stop()
        } else if ((notificationToastActive && notificationToastExpired)
                   || (transferJustFinished && transferDoneExpired)) {
            toastLeaveTimer.restart()
        }
    }
    Connections {
        target: NotificationList
        function onAlertRevisionChanged() {
            const cur = NotificationList.alertRevision
            if (cur !== islandWin.lastNotificationAlertRevision
                && NotificationList.alertCount > 0
                && Preferences.nectarIslandNotifications
                && !AppController.notificationsPaused) {
                islandWin.notificationToastExpired = false
                islandWin.notificationToastActive = true
                notificationToastTimer.restart()
                islandWin.peek()
            }
            islandWin.lastNotificationAlertRevision = cur
        }
        function onAlertCountChanged() {
            if (NotificationList.alertCount === 0) {
                notificationToastTimer.stop()
                islandWin.notificationToastExpired = false
                islandWin.notificationToastActive = false
            }
        }
    }

    // QSG_RENDER_LOOP=basic advances QML's animation clock only while a window
    // renders; with the main window closed (App.qml) the Island is alone, so
    // its clock freezes. A wall-clock timer repaints each frame to re-advance
    // it, but only while something is really moving: the scrolling title or a
    // transition. A still pill is left alone, and so is the equalizer, which
    // runs on its own clock (eqClock).
    readonly property bool animating:
        compactTitleClip.shouldMarquee
        || transitionSettle.running

    // The main window, while it's open (App.qml). Its frames move the same clock,
    // so while it draws, the Island has no need to repaint on its own: two windows
    // presenting on one thread at different rates would beat against each other.
    property var mainWindow: null
    property int mainFrames: 0
    property int mainFramesSeen: -1
    Connections {
        target: islandWin.mainWindow
        enabled: islandWin.visible && islandWin.animating
        function onFrameSwapped() { islandWin.mainFrames = (islandWin.mainFrames + 1) % 1000000 }
    }

    // Holds `animating` true through the drop-in and expand/collapse Behaviors,
    // which would otherwise snap while the clock is frozen.
    Timer {
        id: transitionSettle
        interval: 320
        repeat: false
    }
    onExpandedChanged: {
        if (!Theme.reduceMotion)
            transitionSettle.restart()
        // The part that takes clicks grows with the pill at once, and shrinks
        // once the pill has (#840): its moving edge never lets a click through.
        if (expanded || Theme.reduceMotion) {
            inputShrink.stop()
            inputOpen = expanded
        } else {
            inputShrink.restart()
        }
    }

    Timer {
        running: islandWin.visible && islandWin.animating
        interval: 16
        repeat: true
        onTriggered: if (islandWin.repaintDue()) islandWin.update()
    }
    // Whether the main window drew nothing since the last time this was asked.
    function repaintDue() {
        const due = mainFrames === mainFramesSeen
        mainFramesSeen = mainFrames
        return due
    }

    // The media equalizer's bars, stepped at 30 fps like Hive's comb: plain
    // bindings on this clock, so music playing doesn't keep the Island presenting
    // at the display's rate. It stops while the pill is hidden (behind a
    // full-screen app, say) or open.
    readonly property bool eqRunning: visible && !briefHidden && !islandHidden && mode === "media" && !expanded && mediaPlaying
        && !Theme.reduceMotion
    // Milliseconds since the bars started rising.
    property real eqTime: 0
    Timer {
        id: eqClock
        interval: 33
        repeat: true
        running: islandWin.eqRunning
        property double since: 0
        onRunningChanged: {
            if (running) {
                since = Date.now()
                islandWin.eqTime = 0
            }
        }
        onTriggered: islandWin.eqTime = Date.now() - since
    }
    // Bar `index`'s height `t` ms in: up from 3 px to its peak, then back down,
    // each way on a sine ease, round and round.
    function eqHeight(index, t) {
        const peak = index === 1 ? 12 : (index === 0 ? 9 : 10)
        const up = 240 + index * 80
        const down = 220 + index * 70
        const p = t % (up + down)
        const ease = f => (1 - Math.cos(Math.PI * f)) / 2
        return p < up ? 3 + (peak - 3) * ease(p / up)
                      : peak - (peak - 3) * ease((p - up) / down)
    }

    function clearTransferDone() {
        transferDoneTimer.stop()
        transferDoneExpired = false
        transferJustFinished = false
        transferFailed = false
        finishedTransferTitle = ""
        finishedTransferId = ""
        finishedTransferIncoming = false
        finishedTransferSavedPath = ""
    }

    Timer {
        id: transferDoneTimer
        interval: islandWin.transferDoneMs
        repeat: false
        onTriggered: {
            if (islandWin.pointerOnPill)
                islandWin.transferDoneExpired = true
            else
                islandWin.clearTransferDone()
        }
    }

    // Rows change before `active` does, so by the time this runs every transfer
    // that just ended has been through noteTransferEnded(). Nothing is shown when
    // they were all cancelled.
    property int lastActiveTransfers: TransferList.active
    onLastActiveTransfersChanged: {
        if (lastActiveTransfers > 0) {
            // A new transfer replaces a banner still showing, and starts afresh.
            if (transferJustFinished)
                clearTransferDone()
            return
        }
        if (finishedTransferTitle.length > 0) {
            transferDoneExpired = false
            transferJustFinished = true
            transferDoneTimer.restart()
        }
    }

    function noteTransferEnded(id, status, title, incoming, savedPath) {
        if (id && dismissedTransfers[id])
            return
        if (status === "failed") {
            transferFailed = true
            finishedTransferTitle = title
            finishedTransferId = id || ""
            finishedTransferIncoming = Boolean(incoming)
            finishedTransferSavedPath = savedPath || ""
        } else if (status === "done" && !transferFailed) {
            finishedTransferTitle = title
            finishedTransferId = id || ""
            finishedTransferIncoming = Boolean(incoming)
            finishedTransferSavedPath = savedPath || ""
        }
    }

    // Hides a live transfer from the Island without cancelling it.
    function dismissTransfer(id) {
        const target = id !== undefined ? id : activeTransferId
        if (!target || target.length === 0)
            return
        const next = Object.assign({}, dismissedTransfers)
        next[target] = true
        dismissedTransfers = next
        recomputeTransfer()
    }

    function openTransferCloseMenu(sceneX, sceneY) {
        const id = activeTransferId
        if (id.length === 0)
            return
        const action = AppController.showIslandTransferMenu(Math.round(sceneX), Math.round(sceneY))
        if (action === "hide")
            dismissTransfer(id)
        else if (action === "cancel")
            TransferList.cancel(id)
    }

    // The source picked with the switch button (#472), as "device|player".
    property string mediaPick: ""
    // True when `mediaPick` was chosen while paused via the switch button (#1574),
    // so recomputeMedia() keeps showing it until the user resumes it, switches
    // away, or its session closes.
    property bool mediaPickAllowsPaused: false
    // How many sources are available in the switcher (playing + recently paused).
    property int mediaSources: 0
    // Whether at least one eligible, visible source is currently playing.
    property bool hasPlayingMedia: false
    // Sessions that were playing on the last recompute ("device|player": true),
    // so pausing retains them in the switcher while their session stays open (#1574).
    property var lastPlayingMedia: ({})
    // Recently paused sessions that were playing ("device|player": { seq }),
    // ordered most recently paused first and capped at `maxPausedMedia` (#1574).
    property var recentPausedMedia: ({})
    property int pausedMediaSeq: 0
    property int maxPausedMedia: 5
    // Sessions dismissed from the Island ("device|player": { pausedSince }),
    // kept hidden through brief pauses until they leave MediaList or play
    // again after `pausedKeepMs` (#876).
    property var dismissedMedia: ({})
    // Track hidden from the Island until the song or player changes (#1507):
    // `{ key, title, artist }` or null.
    property var hiddenMediaTrack: null
    property int pausedKeepMs: 5 * 60 * 1000

    function isHiddenTrack(item) {
        return hiddenMediaTrack !== null
            && mediaKey(item) === hiddenMediaTrack.key
            && item.title === hiddenMediaTrack.title
            && item.artist === hiddenMediaTrack.artist
    }

    function isEligibleMedia(item) {
        if (!item) return false
        if (item.deviceId === "local" && !Preferences.nectarIslandPcMedia) return false
        return true
    }

    // Playing players: phones', and this PC's own when that's on (#472).
    function playingMedia() {
        const playing = []
        for (let i = 0; i < mediaRepeater.count; i++) {
            const item = mediaRepeater.itemAt(i)
            if (!isEligibleMedia(item) || !item.playing) continue
            playing.push(item)
        }
        return playing
    }

    function mediaKey(item) { return item.deviceId + "|" + item.playerId }

    function visiblePlayingMedia(allPlaying) {
        const list = allPlaying !== undefined ? allPlaying : playingMedia()
        return list.filter(item => !dismissedMedia[mediaKey(item)] && !isHiddenTrack(item))
    }

    // Recently paused sessions that still exist in MediaList, most recently paused first (#1574).
    function visiblePausedMedia(byKey) {
        const entries = []
        for (const k in recentPausedMedia) {
            const item = byKey ? byKey[k] : pausedMedia(k)
            if (!isEligibleMedia(item) || item.playing || item.title.length === 0)
                continue
            if (dismissedMedia[k] || isHiddenTrack(item))
                continue
            entries.push({ item: item, seq: recentPausedMedia[k].seq || 0 })
        }
        entries.sort((a, b) => b.seq - a.seq)
        return entries.map(e => e.item)
    }

    // Switchable sources in order: playing first, then most recently paused (#1574).
    function switchableMedia(playing, byKey) {
        const active = playing !== undefined ? playing : visiblePlayingMedia()
        const paused = visiblePausedMedia(byKey)
        return active.concat(paused)
    }

    function removeFromMediaHistory(key) {
        if (lastPlayingMedia[key]) {
            const nextPlaying = Object.assign({}, lastPlayingMedia)
            delete nextPlaying[key]
            lastPlayingMedia = nextPlaying
        }
        if (recentPausedMedia[key]) {
            const nextPaused = Object.assign({}, recentPausedMedia)
            delete nextPaused[key]
            recentPausedMedia = nextPaused
        }
    }

    // Hides only the current song until the next song plays or another player starts (#1507).
    function hideUntilNextSong() {
        if (mode !== "media" || inMenuBar) return
        const key = mediaDeviceId + "|" + mediaPlayerId
        hiddenMediaTrack = { key: key, title: mediaTitle, artist: mediaArtist }
        if (mediaPick === key) {
            mediaPick = ""
            mediaPickAllowsPaused = false
        }
        removeFromMediaHistory(key)
        pausedKeep.stop()
        hasPlayingMedia = false
        mediaTitle = ""
        mediaPlaying = false
        recomputeMedia()
    }

    // Hides only the current media session from the Island without pausing it (#876).
    function dismissMedia() {
        if (mode !== "media") return
        const key = mediaDeviceId + "|" + mediaPlayerId
        if (mediaDeviceId.length > 0 || mediaPlayerId.length > 0) {
            const next = Object.assign({}, dismissedMedia)
            next[key] = { pausedSince: mediaPlaying ? 0 : Date.now() }
            dismissedMedia = next
            removeFromMediaHistory(key)
        }
        if (mediaPick === key) {
            mediaPick = ""
            mediaPickAllowsPaused = false
        }
        pausedKeep.stop()
        hasPlayingMedia = false
        mediaTitle = ""
        mediaPlaying = false
        recomputeMedia()
    }

    // A song paused (here, on headphones or on the phone) stays on the Island
    // with Play for a while, rather than taking the button away (#516).
    Timer {
        id: pausedKeep
        interval: islandWin.pausedKeepMs
        onTriggered: {
            islandWin.recentPausedMedia = ({})
            islandWin.mediaPick = ""
            islandWin.mediaPickAllowsPaused = false
            islandWin.recomputeMedia()
        }
    }
    Timer {
        id: dismissExpireTimer
        onTriggered: islandWin.recomputeMedia()
    }
    Connections {
        target: MediaList
        function onUpdatingChanged() {
            if (!MediaList.updating)
                islandWin.recomputeMedia()
        }
    }
    function pausedMedia(key) {
        for (let i = 0; i < mediaRepeater.count; i++) {
            const item = mediaRepeater.itemAt(i)
            if (item && !item.playing && mediaKey(item) === key && item.title.length > 0) return item
        }
        return null
    }

    // Shows the next source (playing first, then recently paused, #1574).
    function nextMediaSource() {
        const sources = switchableMedia()
        if (sources.length < 2) return
        const at = sources.findIndex(item => mediaKey(item) === mediaDeviceId + "|" + mediaPlayerId)
        const next = sources[(at + 1) % sources.length]
        mediaPick = mediaKey(next)
        mediaPickAllowsPaused = !next.playing
        recomputeMedia()
    }

    function recomputeMedia() {
        if (MediaList.updating)
            return
        const now = Date.now()
        const byKey = {}
        for (let i = 0; i < mediaRepeater.count; i++) {
            const item = mediaRepeater.itemAt(i)
            if (!item) continue
            byKey[mediaKey(item)] = item
        }
        if (hiddenMediaTrack !== null) {
            const hiddenItem = byKey[hiddenMediaTrack.key]
            if (!hiddenItem || hiddenItem.title !== hiddenMediaTrack.title || hiddenItem.artist !== hiddenMediaTrack.artist) {
                hiddenMediaTrack = null
            }
        }
        let changed = false
        let nextExpiryMs = null
        const kept = {}
        for (const k in dismissedMedia) {
            const item = byKey[k]
            if (!item) {
                changed = true
                continue
            }
            const entry = dismissedMedia[k]
            const pausedSince = entry && entry.pausedSince ? entry.pausedSince : 0
            if (item.playing) {
                if (pausedSince > 0 && now - pausedSince >= islandWin.pausedKeepMs) {
                    changed = true
                    continue
                }
                kept[k] = { pausedSince: 0 }
                if (pausedSince > 0) changed = true
            } else {
                const since = pausedSince > 0 ? pausedSince : now
                const remaining = islandWin.pausedKeepMs - (now - since)
                if (remaining <= 0) {
                    changed = true
                    continue
                }
                kept[k] = { pausedSince: since }
                if (pausedSince === 0) changed = true
                if (nextExpiryMs === null || remaining < nextExpiryMs)
                    nextExpiryMs = remaining
            }
        }
        if (changed)
            dismissedMedia = kept
        if (nextExpiryMs !== null) {
            dismissExpireTimer.interval = Math.max(1, nextExpiryMs)
            dismissExpireTimer.restart()
        } else {
            dismissExpireTimer.stop()
        }

        // Track playing -> paused transitions for eligible live sessions (#1574).
        const nextPlaying = {}
        const nextPaused = {}
        for (const k in byKey) {
            const item = byKey[k]
            if (!isEligibleMedia(item))
                continue
            if (item.playing) {
                if (!dismissedMedia[k] && !isHiddenTrack(item))
                    nextPlaying[k] = true
            } else if (item.title.length > 0 && !dismissedMedia[k] && !isHiddenTrack(item)) {
                if (lastPlayingMedia[k]) {
                    pausedMediaSeq += 1
                    nextPaused[k] = { seq: pausedMediaSeq }
                } else if (recentPausedMedia[k]) {
                    nextPaused[k] = recentPausedMedia[k]
                }
            }
        }
        // Cap retained paused sessions so long-dead ones don't pile up.
        const maxPaused = Math.max(0, islandWin.maxPausedMedia)
        const pausedKeys = Object.keys(nextPaused)
        if (pausedKeys.length > maxPaused) {
            pausedKeys.sort((a, b) => (nextPaused[b].seq || 0) - (nextPaused[a].seq || 0))
            for (let i = maxPaused; i < pausedKeys.length; i++)
                delete nextPaused[pausedKeys[i]]
        }
        lastPlayingMedia = nextPlaying
        recentPausedMedia = nextPaused

        const allPlaying = playingMedia()
        const playing = visiblePlayingMedia(allPlaying)
        const paused = visiblePausedMedia(byKey)
        const sources = playing.concat(paused)
        const wasPlayingAny = hasPlayingMedia
        hasPlayingMedia = playing.length > 0

        // Playing first (keeping an explicit paused pick), then most recently paused.
        let best = null
        if (playing.length > 0) {
            pausedKeep.stop()
            const picked = sources.find(item => mediaKey(item) === mediaPick)
            if (picked && (picked.playing || mediaPickAllowsPaused)) {
                best = picked
                if (picked.playing)
                    mediaPickAllowsPaused = false
            } else {
                if (mediaPick.length > 0) {
                    mediaPick = ""
                    mediaPickAllowsPaused = false
                }
                best = playing.find(item => item.deviceId !== "local")
                    || playing[0]
                    || null
            }
        } else if (paused.length > 0 && (wasPlayingAny || mediaPlaying || pausedKeep.running)) {
            if (wasPlayingAny || mediaPlaying)
                pausedKeep.restart()
            const picked = paused.find(item => mediaKey(item) === mediaPick)
            if (picked && mediaPickAllowsPaused) {
                best = picked
            } else {
                if (mediaPick.length > 0) {
                    mediaPick = ""
                    mediaPickAllowsPaused = false
                }
                best = paused[0] || null
            }
        } else {
            pausedKeep.stop()
            if (mediaPick.length > 0) {
                mediaPick = ""
                mediaPickAllowsPaused = false
            }
            if (Object.keys(recentPausedMedia).length > 0)
                recentPausedMedia = ({})
        }

        mediaSources = best ? sources.length : 0
        if (best) {
            mediaDeviceId = best.deviceId
            mediaPlayerId = best.playerId
            mediaApp = best.app
            mediaTitle = best.title
            mediaArtist = best.artist
            mediaArt = best.art
            mediaPlaying = best.playing
            mediaCanPlay = best.canPlay
            mediaCanPause = best.canPause
            mediaCanNext = best.canNext
            mediaCanPrev = best.canPrevious
            mediaDuration = best.duration
            mediaPosition = best.position
            mediaPositionAt = best.positionAt
            mediaNow = Date.now()
        } else {
            mediaDeviceId = ""
            mediaPlayerId = ""
            mediaApp = ""
            mediaTitle = ""
            mediaArtist = ""
            mediaArt = ""
            mediaPlaying = false
        }
    }

    function recomputeTransfer() {
        let found = null
        let activeCount = 0
        const activeIds = {}
        const count = transferRepeater.count
        for (let i = 0; i < count; i++) {
            const item = transferRepeater.itemAt(i)
            if (!item) continue
            if (item.status === "running" || item.status === "waiting" || item.status === "requested" || item.status === "paused") {
                activeCount++
                if (item.transferId)
                    activeIds[item.transferId] = true
                if (!found && !dismissedTransfers[item.transferId])
                    found = item
            }
        }
        let changed = false
        const kept = {}
        for (const id in dismissedTransfers) {
            if (activeIds[id])
                kept[id] = true
            else
                changed = true
        }
        if (changed)
            dismissedTransfers = kept
        allTransfersDismissed = activeCount > 0 && found === null

        if (found) {
            activeTransferId = found.transferId
            activeTransferTitle = found.title
            activeTransferProgress = Math.max(0, Math.min(1, found.progress || 0))
            activeTransferRate = found.rate || 0
            activeTransferIncoming = found.incoming
        } else if (!transferJustFinished) {
            activeTransferId = ""
            activeTransferTitle = ""
            activeTransferProgress = 0
            activeTransferRate = 0
        }
    }

    function formatRate(bytesPerSec) {
        const b = Number(bytesPerSec) || 0
        if (b <= 0) return ""
        if (b < 1024 * 1024)
            return Math.round(b / 1024) + " KB/s"
        return Qt.locale().toString(b / (1024 * 1024), "f", 1) + " MB/s"
    }

    readonly property bool hasMediaCandidate: mediaTitle.length > 0 && (mediaPlaying || hasPlayingMedia || pausedKeep.running)
    readonly property string mode: {
        if (Preferences.nectarIslandCalls && PhoneCall.active && !callHidden) return "call"
        if (Preferences.nectarIslandTransfers && ((TransferList.active > 0 && !allTransfersDismissed) || transferJustFinished)) return "transfer"
        if (Preferences.nectarIslandMedia && hasMediaCandidate) return "media"
        // In the menu bar notifications stay banners.
        if (Preferences.nectarIslandNotifications && !inMenuBar && notificationToastActive && NotificationList.alertCount > 0) return "notification"
        if (Preferences.nectarIslandTransfers && TransferList.waitingCount > 0) return "waiting"
        // Set to show always (#1310): the pill waits with the phone's name.
        if (showWhen === "always") return "ready"
        return "idle"
    }

    // ---- Hiding from the context menu (#1507) ----
    // In-memory hides: "Hide during this call" suppresses the active call;
    // "Hide for 1 hour" hides the whole Island until the timer runs out or
    // "Show Nectar Island" is picked from the tray. A new incoming ringing
    // call always shows again so a call is never lost silently.
    property bool callHidden: false
    property bool timedHidden: false
    property bool ringingOverride: false
    property int hideDurationMs: 60 * 60 * 1000
    property bool menuHeldExpanded: false
    readonly property bool islandHidden: !inMenuBar && timedHidden && !ringingOverride
    readonly property bool canUnhide: !inMenuBar && Preferences.nectarIsland
        && (timedHidden || callHidden || hiddenMediaTrack !== null
            || Object.keys(dismissedMedia).length > 0
            || Object.keys(dismissedTransfers).length > 0)
    onCanUnhideChanged: AppController.setIslandHidden(canUnhide)

    Timer {
        id: hideTimer
        interval: islandWin.hideDurationMs
        repeat: false
        onTriggered: {
            islandWin.timedHidden = false
            islandWin.ringingOverride = false
            if (islandWin.hasActivity)
                islandWin.peek()
        }
    }

    function hideForCurrentCall() {
        if (!PhoneCall.active || inMenuBar)
            return
        callHidden = true
        ringingOverride = false
    }

    function hideForOneHour() {
        if (inMenuBar)
            return
        timedHidden = true
        ringingOverride = false
        if (PhoneCall.active)
            callHidden = true
        hideTimer.restart()
    }

    function unhideIsland() {
        hideTimer.stop()
        timedHidden = false
        callHidden = false
        ringingOverride = false
        hiddenMediaTrack = null
        dismissedMedia = ({})
        dismissedTransfers = ({})
        allTransfersDismissed = false
        recomputeMedia()
        recomputeTransfer()
        if (hasActivity)
            peek()
    }

    Connections {
        target: PhoneCall
        function onActiveChanged() {
            if (!PhoneCall.active) {
                islandWin.callHidden = false
                islandWin.ringingOverride = false
            }
        }
        function onCallerChanged() {
            if (islandWin.ringing && PhoneCall.caller.length > 0) {
                islandWin.callHidden = false
                if (islandWin.timedHidden)
                    islandWin.ringingOverride = true
            }
        }
    }
    Connections {
        target: AppController
        function onIslandShowRequested() {
            islandWin.unhideIsland()
        }
    }

    function openIslandSettings() {
        closePanel()
        AppController.activateRequested()
        AppController.triggerHighlight("settings:general:island")
    }

    function menuEntries() {
        const items = []
        if (mode === "media") {
            items.push({
                key: "media:playPause",
                label: mediaPlaying ? qsTr("Pause") : qsTr("Play"),
                icon: mediaPlaying ? Icons.pause : Icons.play,
                enabled: mediaPlaying ? mediaCanPause : mediaCanPlay
            })
            if (mediaCanNext) {
                items.push({
                    key: "media:next",
                    label: qsTr("Next track"),
                    icon: Icons.skipNext
                })
            }
            items.push({
                key: "media:openNowPlaying",
                label: qsTr("Open Now playing"),
                icon: Icons.music
            })
            if (mediaDeviceId === "local") {
                if (DeviceList.count > 0 || Preferences.streamPcAudioToPhone) {
                    items.push({
                        key: "media:phoneAsSpeaker",
                        label: qsTr("Phone as speaker"),
                        icon: Icons.speaker,
                        checked: Preferences.streamPcAudioToPhone
                    })
                }
            } else if (mediaDeviceId.length > 0) {
                const soundState = MediaList.revision >= 0 ? MediaList.phoneSoundState(mediaDeviceId) : "off"
                const soundAvail = soundState !== "off"
                    || (AppController.capsRevision >= 0
                        && AppController.featureState(mediaDeviceId, "mirroring.sound").state === "available")
                if (soundAvail) {
                    items.push({
                        key: "media:phoneSoundOnPc",
                        label: qsTr("Phone sound on this PC"),
                        icon: Icons.speaker,
                        checked: soundState !== "off"
                    })
                }
            }
            if (!inMenuBar) {
                items.push({ separator: true })
                items.push({
                    key: "media:hideUntilNext",
                    label: qsTr("Hide until the next song"),
                    icon: Icons.eyeOff
                })
            } else if (items.length > 0) {
                items.push({ separator: true })
            }
        } else if (mode === "call") {
            if (PhoneCall.ringing) {
                if (PhoneCall.canEnd) {
                    items.push({
                        key: "call:answer",
                        label: qsTr("Answer call"),
                        icon: Icons.call
                    })
                }
                if (!PhoneCall.silenced && PhoneCall.app.length === 0) {
                    items.push({
                        key: "call:silence",
                        label: qsTr("Silence"),
                        icon: Icons.soundOff
                    })
                }
                if (PhoneCall.canEnd) {
                    items.push({
                        key: "call:end",
                        label: qsTr("Decline call"),
                        icon: Icons.callEnd,
                        danger: true
                    })
                }
            } else {
                if (PhoneCall.controls) {
                    items.push({
                        key: "call:mute",
                        label: PhoneCall.muted ? qsTr("Unmute microphone") : qsTr("Mute microphone"),
                        icon: PhoneCall.muted ? Icons.micOff : Icons.mic
                    })
                }
                if (PhoneCall.callAudioAvailable) {
                    items.push({
                        key: "call:audio",
                        label: PhoneCall.callAudio ? qsTr("Back to phone") : qsTr("On PC"),
                        icon: PhoneCall.callAudio ? Icons.phone : Icons.desktop
                    })
                }
                if (PhoneCall.canEnd) {
                    items.push({
                        key: "call:end",
                        label: qsTr("End call"),
                        icon: Icons.callEnd,
                        danger: true
                    })
                }
            }
            if (items.length > 0)
                items.push({ separator: true })
            if (!inMenuBar) {
                items.push({
                    key: "call:hide",
                    label: qsTr("Hide during this call"),
                    icon: Icons.eyeOff
                })
            }
        } else if (mode === "transfer") {
            if (transferJustFinished && TransferList.active === 0) {
                if (!transferFailed && finishedTransferIncoming && finishedTransferSavedPath.length > 0
                        && finishedTransferId.length > 0) {
                    items.push({
                        key: "transfer:open",
                        label: qsTr("Open"),
                        icon: Icons.openExternal
                    })
                    items.push({
                        key: "transfer:showInFolder",
                        label: qsTr("Show in folder"),
                        icon: Icons.folder
                    })
                }
                if (!inMenuBar) {
                    items.push({
                        key: "transfer:hideDone",
                        label: qsTr("Hide"),
                        icon: Icons.eyeOff
                    })
                }
            } else if (activeTransferId.length > 0) {
                items.push({
                    key: "transfer:cancel",
                    label: qsTr("Cancel transfer"),
                    icon: Icons.close,
                    danger: true
                })
                if (!inMenuBar) {
                    items.push({
                        key: "transfer:hide",
                        label: qsTr("Hide"),
                        icon: Icons.eyeOff
                    })
                }
            }
            if (items.length > 0)
                items.push({ separator: true })
        } else if (mode === "notification") {
            items.push({
                key: "notification:open",
                label: qsTr("Open"),
                icon: Icons.bell
            })
            items.push({
                key: "notification:dismiss",
                label: qsTr("Dismiss"),
                icon: Icons.close
            })
            items.push({ separator: true })
        } else {
            items.push({
                key: "app:open",
                label: qsTr("Open NectarLink"),
                icon: Icons.openExternal
            })
            if (mode === "ready") {
                items.push({
                    key: "app:toggleNotifications",
                    label: AppController.notificationsPaused
                        ? qsTr("Resume phone notifications")
                        : qsTr("Pause phone notifications"),
                    icon: AppController.notificationsPaused ? Icons.bell : Icons.soundOff
                })
            }
            items.push({ separator: true })
        }

        if (!inMenuBar) {
            items.push({
                key: "island:hideHour",
                label: qsTr("Hide for 1 hour"),
                icon: Icons.eyeOff
            })
        }
        items.push({
            key: "island:settings",
            label: qsTr("Island settings…"),
            icon: Icons.settings
        })
        return items
    }

    function runMenuAction(key) {
        if (key === "media:playPause") {
            MediaList.command(mediaDeviceId, mediaPlayerId, mediaPlaying ? "pause" : "play", 0)
        } else if (key === "media:next") {
            MediaList.command(mediaDeviceId, mediaPlayerId, "next", 0)
        } else if (key === "media:openNowPlaying") {
            closePanel()
            AppController.openNowPlaying()
        } else if (key === "media:phoneAsSpeaker") {
            Preferences.streamPcAudioToPhone = !Preferences.streamPcAudioToPhone
        } else if (key === "media:phoneSoundOnPc") {
            const soundState = MediaList.phoneSoundState(mediaDeviceId)
            MediaList.setPhoneSound(mediaDeviceId, soundState === "off")
        } else if (key === "media:hideUntilNext") {
            hideUntilNextSong()
        } else if (key === "call:answer") {
            PhoneCall.answer()
        } else if (key === "call:silence") {
            PhoneCall.silence()
        } else if (key === "call:mute") {
            PhoneCall.setMute(!PhoneCall.muted)
        } else if (key === "call:audio") {
            PhoneCall.moveCallAudio(!PhoneCall.callAudio)
        } else if (key === "call:end") {
            PhoneCall.end()
        } else if (key === "call:hide") {
            hideForCurrentCall()
        } else if (key === "transfer:open") {
            if (finishedTransferId.length > 0)
                TransferList.open(finishedTransferId)
        } else if (key === "transfer:showInFolder") {
            if (finishedTransferId.length > 0)
                TransferList.showInFolder(finishedTransferId)
        } else if (key === "transfer:cancel") {
            if (activeTransferId.length > 0)
                TransferList.cancel(activeTransferId)
        } else if (key === "transfer:hide") {
            dismissTransfer()
        } else if (key === "transfer:hideDone") {
            clearTransferDone()
        } else if (key === "notification:open") {
            if (NotificationList.latestDevice.length > 0 && NotificationList.latestKey.length > 0)
                NotificationList.markSeen(NotificationList.latestDevice, NotificationList.latestKey)
            notificationToastActive = false
            closePanel()
            AppController.activateRequested()
            AppController.triggerHighlight("notifications:main")
        } else if (key === "notification:dismiss") {
            if (NotificationList.latestDevice.length > 0 && NotificationList.latestKey.length > 0)
                NotificationList.dismiss(NotificationList.latestDevice, NotificationList.latestKey)
            notificationToastActive = false
        } else if (key === "app:open") {
            closePanel()
            AppController.activateRequested()
        } else if (key === "app:toggleNotifications") {
            AppController.toggleNotificationsPaused()
        } else if (key === "island:hideHour") {
            hideForOneHour()
        } else if (key === "island:settings") {
            openIslandSettings()
        }
    }

    function openContextMenu(sceneX, sceneY, fromKeyboard) {
        if (!hasActivity || islandHidden)
            return
        menuHeldExpanded = expanded
        islandMenu.openAt(sceneX, sceneY, menuEntries(), Boolean(fromKeyboard))
    }

    function handlePillKey(key, modifiers) {
        if (key === Qt.Key_Menu || (key === Qt.Key_F10 && (modifiers & Qt.ShiftModifier))) {
            const pt = pillBg.mapToItem(null, pillBg.width / 2, atBottom ? 0 : pillBg.height)
            openContextMenu(pt.x, pt.y, true)
            return true
        }
        return false
    }

    readonly property alias contextMenuWindow: islandMenu
    IslandMenu {
        id: islandMenu
        objectName: "islandMenu"
        ownerWindow: islandWin
        atBottom: islandWin.atBottom
        onWayland: islandWin.onWayland
        areaX: islandWin.areaX
        areaY: islandWin.areaY
        areaW: islandWin.areaW
        areaH: islandWin.areaH
        onOpenedChanged: if (!opened) islandWin.menuHeldExpanded = false
        onChosen: (key) => islandWin.runMenuAction(key)
    }

    readonly property bool hasActivity: mode !== "idle"
    // Set by the QML tests, which run on any system.
    property bool onMac: Qt.platform.os === "osx"

    // One surface per notification (macOS): while a new phone notification
    // would show here, its banner is left out. Calls, transfers and media
    // come first, so then the banner still shows.
    readonly property bool takesAlerts: onMac && Preferences.nectarIsland && !islandHidden
        && Preferences.nectarIslandNotifications
        && (mode === "idle" || mode === "ready" || mode === "notification" || mode === "waiting")
    onTakesAlertsChanged: AppController.setIslandTakesAlerts(takesAlerts)
    Component.onDestruction: {
        islandMenu.close()
        AppController.setIslandTakesAlerts(false)
        AppController.setIslandHidden(false)
        if (onMac) {
            AppController.setMenuBarLive("idle", "", -1, 0, false, "")
            AppController.setMenuBarPanelShown(false)
        }
    }

    // ---- In the menu bar (macOS) ----
    // Like the Mac's own Live Activities: NectarLink's menu bar item shows
    // what's live (a call's time, a transfer's percentage, a badge for media),
    // and this window is the card that opens under it, from a click on the
    // item, or by itself while a call rings and the item can be seen. The
    // floating pill is the other style, chosen in Settings. Notifications stay
    // banners here.
    readonly property bool inMenuBar: onMac && !Preferences.nectarIsland && Preferences.menuBarStatus
    // On in either style, the pill or the menu bar item: it follows transfers
    // and media either way.
    readonly property bool following: Preferences.nectarIsland || inMenuBar

    // ---- When it shows (#1310) ----
    // "always": with nothing on, it waits with the phone's name (mode "ready").
    // "activity": while something's on, as it always did.
    // "brief": for a few seconds when something starts (a call, a song, a
    // transfer, a notification) or ends, then out of sight until the next
    // thing; a call stays shown all through. The pointer resting on it keeps
    // it until the pointer leaves. The menu bar card opens on its own terms.
    readonly property string showWhen: inMenuBar ? "activity"
        : (Preferences.nectarIslandShow === "always" || Preferences.nectarIslandShow === "brief"
            ? Preferences.nectarIslandShow : "activity")
    property bool briefShown: false
    property int briefMs: 5000
    readonly property bool briefHidden: showWhen === "brief" && !briefShown && mode !== "call"
    function showBriefly() {
        if (showWhen !== "brief")
            return
        briefShown = true
        briefTimer.restart()
    }
    Timer {
        id: briefTimer
        interval: islandWin.briefMs
        onTriggered: {
            // Not while it's in use: looked at again once the pointer has gone.
            if (islandWin.pointerOnPill)
                restart()
            else
                islandWin.briefShown = false
        }
    }
    // Picking "Briefly" shows it once, so the choice is seen to take.
    onShowWhenChanged: {
        briefTimer.stop()
        briefShown = false
        showBriefly()
    }
    // A song starting again after a pause shows it too.
    onMediaPlayingChanged: if (mediaPlaying && Preferences.nectarIslandMedia) showBriefly()
    // Opened from the item, and opened for a ringing call.
    property bool panelOpen: false
    property bool panelForRing: false
    // Where the card opens, under the item.
    property point panelAt: Qt.point(0, 0)

    function placePanel() {
        const pos = AppController.menuBarPanelPosition(width, height)
        panelAt = pos && pos.x !== undefined
            ? Qt.point(pos.x, pos.y)
            : Qt.point(areaX + areaW - width - 6, areaY + 2)
    }
    function openPanel() {
        placePanel()
        panelOpen = true
    }
    function closePanel() {
        panelOpen = false
        panelForRing = false
    }
    onInMenuBarChanged: closePanel()
    onRingingChanged: {
        if (ringing) {
            // A new incoming call always shows again, even while hidden (#1507).
            callHidden = false
            if (timedHidden)
                ringingOverride = true
        }
        if (inMenuBar) {
            if (!ringing) {
                panelForRing = false
            } else if (AppController.menuBarItemShown()) {
                placePanel()
                panelForRing = true
            }
            return
        }
        // Answered while the pointer is on the call pill over a window: claim it so
        // controls stay clickable until the pointer leaves instead of going click-through
        // under the cursor (#1507).
        if (!ringing && stepAside && cover === 1
            && (pillHover.hovered || pointerIn(toWindow(pillInputRect(position, baseSize.width, baseSize.height, true, atBottom)), 12))) {
            awayMs = 0
            restedMs = 0
            claimed = true
        }
        if (islandReady && visible && anchoredPosition) {
            driftRetries = 0
            Qt.callLater(restorePosition)
        }
    }
    Connections {
        target: AppController
        enabled: islandWin.inMenuBar
        function onIslandPanelToggled() {
            if (islandWin.panelOpen || islandWin.panelForRing)
                islandWin.closePanel()
            else if (islandWin.hasActivity)
                islandWin.openPanel()
        }
        function onIslandPanelDismissed() { islandWin.closePanel() }
    }
    readonly property bool panelShown: inMenuBar && visible
    onPanelShownChanged: AppController.setMenuBarPanelShown(panelShown)

    // What the item shows: nothing live, a ringing or answered call, a
    // transfer and how it ended, or media.
    readonly property string menuBarKind: {
        if (!inMenuBar)
            return "idle"
        if (mode === "call")
            return PhoneCall.ringing ? "ringing" : "call"
        if (mode === "transfer")
            return transferJustFinished && TransferList.active === 0 ? "done" : "transfer"
        if (mode === "media")
            return "media"
        return "idle"
    }
    readonly property int menuBarSeconds: mode === "call" && PhoneCall.since > 0
        ? Math.max(0, Math.floor((callNow - PhoneCall.since) / 1000)) : -1
    readonly property var menuBarState: [menuBarKind, PhoneCall.caller, menuBarSeconds,
        Math.round(activeTransferProgress * 100), transferFailed,
        menuBarKind === "idle" ? "" : primaryLabel + " · " + secondaryLabel]
    onMenuBarStateChanged: pushMenuBar()
    function pushMenuBar() {
        if (onMac)
            AppController.setMenuBarLive(menuBarState[0], menuBarState[1], menuBarState[2],
                                         menuBarState[3], menuBarState[4], menuBarState[5])
    }
    readonly property bool onWayland: Qt.platform.pluginName.startsWith("wayland")
    // Wayland lets the Island be dragged, but a window that hides comes back
    // wherever the compositor puts it. So after activity it stays, empty and
    // letting clicks through, for a while: a song paused and played again keeps
    // its spot. Then it hides, out of the window switcher.
    property bool keptForMinutes: false
    onLayerShellActiveChanged: {
        if (layerShellActive) {
            keepTimer.stop()
            keptForMinutes = false
        }
    }
    onHasActivityChanged: {
        if (!hasActivity)
            closePanel()
        if (hasActivity) {
            keepTimer.stop()
            // Coming back while kept: the window is already up, so drop in here.
            if (keptForMinutes && visible && !Theme.reduceMotion) {
                dropInAnim.restart()
                transitionSettle.restart()
            }
            // Not on Niri or layer-shell: on Niri an empty window still catches clicks (D511),
            // and layer-shell restores its anchored position natively on every show.
            keptForMinutes = onWayland && !AppController.onNiri && !placedByHyprland && !layerShellActive
        } else if (keptForMinutes) {
            keepTimer.restart()
        }
    }
    Timer {
        id: keepTimer
        interval: 10 * 60 * 1000
        onTriggered: islandWin.keptForMinutes = false
    }
    // Hyprland tiles a window that no layer-shell places, so the app floats,
    // pins and places the Island there, and again each time it grows or
    // shrinks with what it shows, so it stays centered on its edge.
    readonly property bool placedByHyprland: onWayland && AppController.onHyprland && !layerShellActive
        && !AppController.layerShellSupported
    // The size it is meant to have: the window itself takes whatever size Hyprland tiles it at
    // until it is floated, so that isn't what to place by.
    readonly property int wantedWidth: Math.round(baseSize.width * islandScale)
    readonly property int wantedHeight: Math.round(baseSize.height * islandScale)
    function placeOnHyprland() {
        if (placedByHyprland && visible)
            hyprlandPlace.restart()
    }
    Timer {
        id: hyprlandPlace
        interval: 30
        onTriggered: AppController.placeIslandOnHyprland(islandWin.title, islandWin.wantedWidth,
                                                         islandWin.wantedHeight, Preferences.nectarIslandEdge,
                                                         Preferences.nectarIslandPosition)
    }
    onWantedWidthChanged: placeOnHyprland()
    onWantedHeightChanged: placeOnHyprland()
    Connections {
        target: Preferences
        function onNectarIslandEdgeChanged() { islandWin.placeOnHyprland() }
        function onNectarIslandPositionChanged() { islandWin.placeOnHyprland() }
    }
    // Plain Wayland puts a window that shows again wherever it likes, so while
    // "brief" keeps it out of sight it stays up there, empty and letting clicks
    // through, like keptForMinutes.
    readonly property bool keepsPlace: onWayland && !AppController.onNiri && !placedByHyprland
        && !layerShellActive
    visible: inMenuBar
        ? hasActivity && (panelOpen || panelForRing)
        : Preferences.nectarIsland && (hasActivity || keptForMinutes) && !behindFullScreen
            && (!briefHidden || keepsPlace) && (!islandHidden || keepsPlace)

    onVisibleChanged: {
        if (!visible) {
            islandMenu.close()
            keepTimer.stop()
            keptForMinutes = false
            dropInAnim.stop()
            dropSlide.y = 0
        }
        if (visible) {
            if (anchoredPosition) {
                driftRetries = 0
                refreshWorkArea()
                restorePosition()
                Qt.callLater(restorePosition)
            }
            Qt.callLater(() => AppController.styleShelfWindow())
            placeOnHyprland()
            if (!Theme.reduceMotion) {
                dropInAnim.restart()
                transitionSettle.restart()
            } else {
                dropSlide.y = 0
            }
        }
    }
    onFlagsChanged: {
        if (islandReady && visible && anchoredPosition) {
            driftRetries = 0
            Qt.callLater(() => {
                if (islandWin.visible && islandWin.anchoredPosition) {
                    islandWin.restorePosition()
                    AppController.styleShelfWindow()
                }
            })
        }
    }
    onScreenChanged: {
        if (!islandReady)
            return
        scheduleWorkAreaRefresh()
        if (anchoredPosition) {
            driftRetries = 0
            Qt.callLater(restorePosition)
        }
    }
    Connections {
        target: Qt.application
        function onScreensChanged() {
            if (!islandWin.islandReady)
                return
            islandWin.scheduleWorkAreaRefresh()
            if (islandWin.anchoredPosition) {
                islandWin.driftRetries = 0
                Qt.callLater(islandWin.restorePosition)
            }
        }
    }

    Component.onCompleted: {
        islandReady = true
        if (anchoredPosition && !onPrimaryScreen())
            screen = primaryScreen
        AppController.styleShelfWindow()
        lastNotificationAlertRevision = NotificationList.alertRevision
        AppController.setIslandTakesAlerts(takesAlerts)
        pushMenuBar()
        Qt.callLater(() => {
            recomputeMedia()
            recomputeTransfer()
            if (islandWin.anchoredPosition) {
                islandWin.refreshWorkArea()
                islandWin.restorePosition()
            }
            AppController.styleShelfWindow()
        })
    }

    Connections {
        target: Preferences
        function onNectarIslandChanged() {
            if (Preferences.nectarIsland) {
                Qt.callLater(() => AppController.styleShelfWindow())
            }
        }
        function onNectarIslandPcMediaChanged() { islandWin.recomputeMedia() }
    }

    // ---- Keeping out of the way (#949) ----
    // Like the Dynamic Island, it never stands between you and your work. With an
    // app window under it, the pill shrinks to a small one and lets clicks through,
    // so the buttons at the top of that window still work. Resting the pointer on
    // it for a moment makes it whole and clickable until the pointer leaves. A new
    // call, song, transfer or notification shows it whole for a few seconds, still
    // letting clicks through. In front of a full-screen app it hides, except for a
    // call. Windows only: elsewhere nothing reports what's under it.
    readonly property bool stepAside: Preferences.nectarIslandStepAside && AppController.islandAware()
    // What's under the closed pill: 0 nothing, 1 an app window, 2 a full-screen app.
    property int cover: 0
    // The pointer rested on it: whole and clickable until the pointer leaves.
    property bool claimed: false
    // Showing something new for a moment.
    property bool peeking: false
    property int peekMs: 3000
    readonly property bool ringing: Preferences.nectarIslandCalls && PhoneCall.active && PhoneCall.ringing
    readonly property bool behindFullScreen: stepAside && cover === 2 && mode !== "call"
    readonly property bool yielding: stepAside && cover === 1 && !claimed && !ringing
    // Small all the time (#1310), on any system: what's on, without the words
    // and buttons, taking clicks as usual; the pointer on it opens it whole.
    readonly property bool smallAlways: Preferences.nectarIslandSmall && !inMenuBar && !ringing
    readonly property bool small: (yielding || smallAlways) && !peeking
    onSmallChanged: {
        if (visible && hasActivity && !Theme.reduceMotion)
            transitionSettle.restart()
    }
    onCoverChanged: if (cover !== 1) claimed = false

    // How long the pointer has rested on the yielding pill, or been away from a
    // claimed one, in milliseconds.
    property int restedMs: 0
    property int awayMs: 0
    readonly property int restToClaimMs: 300
    readonly property int awayToYieldMs: 500

    Timer {
        id: lookAroundTimer
        interval: 120
        repeat: true
        triggeredOnStart: true
        // Not tied to `visible`: hidden behind a full-screen app, it still has to
        // notice when that app goes.
        running: islandWin.stepAside && Preferences.nectarIsland && !islandWin.briefHidden && !islandWin.islandHidden
            && (islandWin.hasActivity || islandWin.keptForMinutes)
        // Keep the last cover for peek() until the first fresh answer.
        onRunningChanged: if (!running && !islandWin.briefHidden) islandWin.cover = 0
        onTriggered: islandWin.lookAround()
    }

    Connections {
        target: AppController
        // An answer that comes after the looking stopped is left out.
        function onIslandCoverFound(found) {
            if (lookAroundTimer.running)
                islandWin.cover = found
        }
    }

    // A rect in this window, in logical pixels, on the screen in physical ones.
    function onScreen(r) {
        return Qt.rect(Math.round((x + r.x) * dpr), Math.round((y + r.y) * dpr),
                       Math.round(r.width * dpr), Math.round(r.height * dpr))
    }

    function pointerIn(r, margin) {
        const a = onScreen(r)
        const m = Math.round(margin * dpr)
        return AppController.pointerInside(a.x - m, a.y - m, a.width + 2 * m, a.height + 2 * m)
    }

    function lookAround() {
        // Asked about the closed pill's place whatever size it is now, so the
        // answer doesn't change as it shrinks.
        const area = onScreen(toWindow(pillInputRect(position, baseSize.width, baseSize.height, false, atBottom)))
        // Answered off the UI thread, in onIslandCoverFound below.
        AppController.lookUnderIsland(area.x, area.y, area.width, area.height)
        const step = lookAroundTimer.interval
        if (yielding) {
            awayMs = 0
            restedMs = pointerIn(pillCut, 0) ? restedMs + step : 0
            if (restedMs >= restToClaimMs) {
                restedMs = 0
                claimed = true
            }
        } else if (claimed) {
            restedMs = 0
            // The open pill's place and a little more, so a quick move to its
            // buttons doesn't let go of it.
            awayMs = (islandMenu.opened || pointerIn(toWindow(pillInputRect(position, baseSize.width, baseSize.height, true, atBottom)), 12))
                ? 0 : awayMs + step
            if (awayMs >= awayToYieldMs) {
                awayMs = 0
                claimed = false
            }
        } else {
            restedMs = 0
            awayMs = 0
        }
    }

    function peek() {
        showBriefly()
        if (!smallAlways && (!stepAside || cover !== 1))
            return
        peeking = true
        peekTimer.restart()
    }
    Timer {
        id: peekTimer
        interval: islandWin.peekMs
        onTriggered: islandWin.peeking = false
    }
    onModeChanged: {
        if (islandMenu.opened)
            islandMenu.close()
        if (mode !== "idle" && mode !== "ready")
            peek()
        if (islandReady && visible && anchoredPosition) {
            driftRetries = 0
            Qt.callLater(restorePosition)
        }
    }
    onMediaTitleChanged: if (mode === "media" && mediaTitle.length > 0) peek()
    onTransferJustFinishedChanged: if (transferJustFinished) peek()
    onNotificationToastActiveChanged: {
        if (notificationToastActive) {
            peek()
        } else {
            notificationToastTimer.stop()
            notificationToastExpired = false
        }
    }

    // A click-through yielding pill cannot take hover events; gate pillHover.hovered
    // so toggling WindowTransparentForInput while hovered never leaves it stuck open (#1507).
    readonly property bool expanded: ((pillHover.hovered || (islandMenu.opened && menuHeldExpanded)) && !yielding) || ringing || inMenuBar
    readonly property size closedPill: Qt.size(340, 40)
    readonly property size openPill: Qt.size(380, 88)
    // Small while it makes way: what's on, without the words and buttons.
    readonly property size smallPill: Qt.size(124, 30)
    readonly property real pillWidth: expanded ? openPill.width : (small ? smallPill.width : closedPill.width)
    readonly property real pillHeight: expanded ? openPill.height : (small ? smallPill.height : closedPill.height)

    // Island size (#785), on top of App size: the content is laid out at its
    // design size (baseSize) and scaled; the window is that times the scale.
    readonly property real islandScale: Preferences.nectarIslandSize > 0 ? Preferences.nectarIslandSize / 100 : 1
    readonly property size baseSize: Qt.size(400, 104)
    // Its text keeps the design size whatever Text size says (#733), and
    // draws as curves while scaled, which stay crisp under the scale.
    readonly property bool fixedText: true
    readonly property int textRenderType: islandScale !== 1 ? Text.CurveRendering : Theme.textRenderType
    // A rect in the content's coordinates, in the window's: rounded out, and
    // no further right or down than the window (rounded, it can be a pixel
    // smaller than the scaled content).
    function toWindow(r) {
        const x0 = Math.floor(r.x * islandScale)
        const y0 = Math.floor(r.y * islandScale)
        const x1 = Math.min(width, Math.ceil((r.x + r.width) * islandScale))
        const y1 = Math.min(height, Math.ceil((r.y + r.height) * islandScale))
        return Qt.rect(x0, y0, x1 - x0, y1 - y0)
    }
    property bool islandReady: false
    property int positionRevision: 0
    property bool correctingPosition: false
    property int driftRetries: 0
    readonly property int targetX: Math.round(inMenuBar ? panelAt.x
        : position === "left" ? areaX + 6
        : (position === "right" ? areaX + areaW - width - 6 : areaX + Math.round((areaW - width) / 2)))
    readonly property int targetY: Math.round(inMenuBar ? panelAt.y
        : atBottom ? areaY + areaH - height - 8 : areaY + 8)

    function onPrimaryScreen() {
        return !primaryScreen || !screen || screen.name === primaryScreen.name
    }

    // Re-assert the anchored spot if the OS or Qt moves the native window without
    // changing any QML binding input (#1507). Bumping positionRevision re-evaluates
    // the x/y bindings without breaking them or triggering the slide Behavior.
    function restorePosition() {
        if (!anchoredPosition || slideXAnim.running || correctingPosition)
            return
        if (!onPrimaryScreen()) {
            screen = primaryScreen
            refreshWorkArea()
        }
        if (x === targetX && y === targetY) {
            driftRetries = 0
            return
        }
        if (driftRetries >= 4)
            return
        driftRetries++
        correctingPosition = true
        try {
            positionRevision++
        } finally {
            correctingPosition = false
        }
    }

    onTargetXChanged: driftRetries = 0
    onTargetYChanged: driftRetries = 0
    onXChanged: {
        if (islandReady && anchoredPosition && !slideXAnim.running && !correctingPosition && x !== targetX)
            Qt.callLater(restorePosition)
    }
    onYChanged: {
        if (islandReady && anchoredPosition && !correctingPosition && y !== targetY)
            Qt.callLater(restorePosition)
    }

    width: Math.round(baseSize.width * islandScale)
    height: Math.round(baseSize.height * islandScale)
    x: positionRevision >= 0 ? targetX : targetX
    y: positionRevision >= 0 ? targetY : targetY
    onPositionChanged: {
        if (layerShellActive)
            AppController.styleShelfWindow()
        if (visible && hasActivity && !Theme.reduceMotion && !onWayland)
            transitionSettle.restart()
    }
    onAtBottomChanged: {
        if (layerShellActive)
            AppController.styleShelfWindow()
        if (visible && hasActivity && !Theme.reduceMotion) {
            transitionSettle.restart()
            Qt.callLater(() => {
                if (islandWin.visible && islandWin.hasActivity && !Theme.reduceMotion)
                    dropInAnim.restart()
            })
        }
    }
    Behavior on x {
        enabled: !Theme.reduceMotion && islandWin.visible && islandWin.hasActivity && !islandWin.onWayland
            && !islandWin.inMenuBar && !islandWin.correctingPosition
        NumberAnimation {
            id: slideXAnim
            duration: 280
            easing.type: Easing.OutCubic
            onRunningChanged: if (!running && islandWin.anchoredPosition) Qt.callLater(islandWin.restorePosition)
        }
    }

    // The window has room for the open pill. Only the pill takes the pointer;
    // the clear rest lets clicks through to the apps under it (#840).
    property bool inputOpen: expanded
    Timer {
        id: inputShrink
        // The size Behaviors (220 ms) and a little more.
        interval: 260
        onTriggered: islandWin.inputOpen = islandWin.expanded
    }
    readonly property rect inputRect: toWindow(pillInputRect(position, baseSize.width, baseSize.height, inputOpen, atBottom,
                                                             small && !yielding && !inputOpen))

    // Where the pill and its halo are, closed or open, at the top or the
    // bottom, in the content at its design size (baseSize; toWindow scales
    // it). Open, it also has room for the bounce as the pill grows past its size.
    // `shrunk` is the small pill, closed, kept small by the Small pill setting
    // (#1310); while it makes way it lets every click through anyway.
    function pillInputRect(where, winW, winH, open, bottom, shrunk) {
        const w = open ? openPill.width : (shrunk ? smallPill.width : closedPill.width)
        const h = open ? openPill.height : (shrunk ? smallPill.height : closedPill.height)
        // The pill's margins in the window (pillBg's x and y).
        const left = where === "left" ? 10 : (where === "right" ? winW - 10 - w : (winW - w) / 2)
        const top = bottom ? winH - 2 - h : 2
        // The halo is 3 px out; OutBack overshoots by up to a tenth of the change.
        const pad = open ? 10 : 5
        const x0 = Math.max(0, Math.floor(left - pad))
        const y0 = Math.max(0, Math.floor(top - pad))
        const x1 = Math.min(winW, Math.ceil(left + w + pad))
        const y1 = Math.min(winH, Math.ceil(top + h + pad))
        return Qt.rect(x0, y0, x1 - x0, y1 - y0)
    }

    // On Windows the window is cut tightly to the pill, following it as it
    // grows, shrinks and drops in. Some PCs draw a window's clear parts black,
    // so any clear margin around the pill would show as a black border, and
    // what's cut away can't show at all. Elsewhere clear stays clear, so the
    // window keeps the steadier rectangle and the outer halo.
    // The pill exactly, not rounded to whole pixels: InputRegion makes the
    // cut in the screen's own pixels, with room for the pill's smooth edge,
    // so the edge stays smooth at any display scale (#1349).
    readonly property bool cutToPill: Qt.platform.os === "windows"
    readonly property rect pillCut: Qt.rect(pillBg.x * islandScale, (pillBg.y + dropSlide.y) * islandScale,
                                            pillBg.width * islandScale, pillBg.height * islandScale)

    InputRegion {
        id: inputRegion
        window: islandWin
        rect: islandWin.cutToPill ? islandWin.pillCut : islandWin.inputRect
        radius: islandWin.cutToPill ? islandWin.pillCut.height / 2 : 0
    }

    readonly property string primaryLabel: {
        if (mode === "call")
            return PhoneCall.caller.length > 0 ? PhoneCall.caller : qsTr("Phone call")
        if (mode === "transfer") {
            if (transferJustFinished && TransferList.active === 0)
                return transferFailed ? qsTr("Transfer failed") : qsTr("Transfer complete")
            return activeTransferTitle.length > 0
                ? activeTransferTitle
                : qsTr("Transferring %1 file(s)…").arg(TransferList.active)
        }
        if (mode === "media")
            return mediaTitle.length > 0 ? mediaTitle : (mediaApp.length > 0 ? mediaApp : qsTr("Now playing"))
        if (mode === "notification")
            return NotificationList.latestTitle.length > 0
                ? NotificationList.latestTitle
                : (NotificationList.latestApp.length > 0
                    ? NotificationList.latestApp
                    : qsTr("%1 phone notification(s)").arg(NotificationList.alertCount))
        if (mode === "waiting")
            return qsTr("%1 waiting").arg(TransferList.waitingCount)
        return DeviceList.count > 0
            ? qsTr("Nectar Island · %1").arg(DeviceList.deviceNameAt(0))
            : qsTr("Nectar Island · Ready")
    }

    // The call's clock, ticking once a second while a call is shown.
    property real callNow: Date.now()
    Timer {
        interval: 1000
        repeat: true
        // In the menu bar the item shows the time with the card closed.
        running: (islandWin.visible || islandWin.inMenuBar) && islandWin.mode === "call" && PhoneCall.since > 0
        triggeredOnStart: true
        onTriggered: islandWin.callNow = Date.now()
    }
    readonly property string callClock: {
        if (PhoneCall.since <= 0) return ""
        const s = Math.max(0, Math.floor((callNow - PhoneCall.since) / 1000))
        const h = Math.floor(s / 3600)
        const m = Math.floor((s % 3600) / 60)
        const ss = String(s % 60).padStart(2, "0")
        return h > 0 ? h + ":" + String(m).padStart(2, "0") + ":" + ss : m + ":" + ss
    }

    readonly property string secondaryLabel: {
        if (mode === "call") {
            if (PhoneCall.ringing) return qsTr("Incoming call")
            // How long, where the sound is, and whether the other side hears this end.
            const parts = []
            if (callClock.length > 0) parts.push(callClock)
            if (PhoneCall.held) parts.push(qsTr("On hold"))
            if (PhoneCall.app.length > 0) parts.push(PhoneCall.app)
            parts.push(PhoneCall.callAudio ? qsTr("On PC") : qsTr("On phone"))
            if (PhoneCall.controls) parts.push(PhoneCall.muted ? qsTr("Mic off") : qsTr("Mic on"))
            return parts.join(" · ")
        }
        if (mode === "transfer") {
            if (transferJustFinished && TransferList.active === 0)
                return finishedTransferTitle
            const pct = Math.round(activeTransferProgress * 100) + "%"
            const spd = formatRate(activeTransferRate)
            const base = spd.length > 0 ? (pct + " · " + spd) : pct
            return TransferList.waitingCount > 0
                ? (base + " · " + qsTr("%1 waiting").arg(TransferList.waitingCount))
                : base
        }
        if (mode === "media") {
            const src = mediaDeviceId === "local" ? qsTr("This PC") : qsTr("Phone")
            const base = mediaArtist.length > 0
                ? (mediaArtist + " · " + src)
                : (mediaApp.length > 0 ? (mediaApp + " · " + src) : src)
            return TransferList.waitingCount > 0
                ? (base + " · " + qsTr("%1 waiting").arg(TransferList.waitingCount))
                : base
        }
        if (mode === "notification") {
            if (NotificationList.latestApp.length === 0)
                return qsTr("Click to view in NectarLink")
            return NotificationList.alertCount > 1
                ? qsTr("%1 · %n notification(s)", "", NotificationList.alertCount).arg(NotificationList.latestApp)
                : NotificationList.latestApp
        }
        if (mode === "waiting") {
            return DeviceList.count > 0
                ? qsTr("Will send when %1 is back").arg(DeviceList.deviceNameAt(0))
                : qsTr("Will send when connected")
        }
        return qsTr("Live calls, transfers & media")
    }

    Item {
        id: root
        // Laid out at the design size, scaled to the Island size (the
        // transform below).
        width: islandWin.baseSize.width
        height: islandWin.baseSize.height
        visible: islandWin.hasActivity && !islandWin.briefHidden && !islandWin.islandHidden

        // Hidden repeaters inside Item scope so QtQuick instantiates delegates cleanly
        Repeater {
            id: mediaRepeater
            model: islandWin.following ? MediaList : null
            onItemAdded: islandWin.recomputeMedia()
            onItemRemoved: islandWin.recomputeMedia()
            delegate: Item {
                required property int index
                required property string deviceId
                required property string playerId
                required property string app
                required property string title
                required property string artist
                required property string art
                required property bool playing
                required property bool canPlay
                required property bool canPause
                required property bool canNext
                required property bool canPrevious
                required property real duration
                required property real position
                required property real positionAt
                visible: false
                onPlayingChanged: islandWin.recomputeMedia()
                onTitleChanged: islandWin.recomputeMedia()
                onArtistChanged: islandWin.recomputeMedia()
                onArtChanged: islandWin.recomputeMedia()
                onDeviceIdChanged: islandWin.recomputeMedia()
                onPositionChanged: islandWin.recomputeMedia()
                onDurationChanged: islandWin.recomputeMedia()
                onCanPlayChanged: islandWin.recomputeMedia()
                onCanPauseChanged: islandWin.recomputeMedia()
                onCanNextChanged: islandWin.recomputeMedia()
                onCanPreviousChanged: islandWin.recomputeMedia()
            }
        }

        Repeater {
            id: transferRepeater
            model: islandWin.following ? TransferList : null
            onItemAdded: islandWin.recomputeTransfer()
            onItemRemoved: islandWin.recomputeTransfer()
            delegate: Item {
                required property int index
                required property string transferId
                required property string title
                required property real progress
                required property real rate
                required property bool incoming
                required property string status
                required property string savedPath
                visible: false
                // Creating a row sets its status too, and an old row says nothing new.
                property bool created: false
                Component.onCompleted: created = true
                onStatusChanged: {
                    if (created)
                        islandWin.noteTransferEnded(transferId, status, title, incoming, savedPath)
                    islandWin.recomputeTransfer()
                }
                onSavedPathChanged: {
                    if (created && savedPath.length > 0 && transferId === islandWin.finishedTransferId)
                        islandWin.finishedTransferSavedPath = savedPath
                }
                onProgressChanged: islandWin.recomputeTransfer()
                onRateChanged: islandWin.recomputeTransfer()
                onTitleChanged: islandWin.recomputeTransfer()
            }
        }

        // The drop-in slide first, so it's scaled with the rest and the
        // window's cut (pillCut) follows it at any size.
        transform: [
            Translate {
                id: dropSlide
                y: 0
            },
            Scale {
                xScale: islandWin.islandScale
                yScale: islandWin.islandScale
            }
        ]

        NumberAnimation {
            id: dropInAnim
            target: dropSlide
            property: "y"
            from: islandWin.dropInFrom
            to: 0
            duration: 240
            easing.type: Easing.OutBack
        }

        // Subtle outer ambient halo around the Dynamic Island capsule.
        // Hidden on Windows where the window mask cuts tight to the pill
        // so clear pixels outside the pill cannot show as a black ring.
        Rectangle {
            objectName: "islandHalo"
            visible: !islandWin.cutToPill
            anchors.centerIn: pillBg
            width: pillBg.width + 6
            height: pillBg.height + 6
            radius: height / 2
            color: "transparent"
            border.width: 1.5
            border.color: islandWin.mode === "call"
                ? Qt.rgba(0.29, 0.87, 0.50, 0.32)
                : Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.24)
        }

        Rectangle {
            id: pillBg
            objectName: "islandPill"
            x: islandWin.position === "left" ? 10
                : (islandWin.position === "right" ? parent.width - width - 10 : Math.round((parent.width - width) / 2))
            y: islandWin.atBottom ? parent.height - height - 2 : 2
            width: islandWin.pillWidth
            height: islandWin.pillHeight
            radius: height / 2
            // Authentic deep Dynamic Island obsidian surface with crisp specular glass border.
            // Solid on Windows, where the window is cut to it: its own rounded
            // edge is the Island's edge there (#1349).
            color: islandWin.light
                ? Theme.surfaceContainerHigh
                : Qt.rgba(0.05, 0.055, 0.075, islandWin.cutToPill ? 1 : (Theme.glass ? 0.92 : 0.96))
            border.width: islandWin.cutToPill && islandWin.mode === "call" ? 1.5 : 1
            border.color: islandWin.mode === "call"
                ? Qt.rgba(0.29, 0.87, 0.50, 0.55)
                : islandWin.wash(0.18)
            clip: true

            Behavior on width {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 220; easing.type: Easing.OutBack }
            }
            Behavior on height {
                enabled: !Theme.reduceMotion
                NumberAnimation { duration: 220; easing.type: Easing.OutBack }
            }

            HoverHandler {
                id: pillHover
                cursorShape: Qt.PointingHandCursor
            }

            // Wayland ignores where we ask to put the window, so let it be dragged
            // unless wlr-layer-shell anchors it to the chosen screen edge.
            DragHandler {
                target: null
                enabled: Qt.platform.pluginName === "wayland" && !islandWin.layerShellActive
                onActiveChanged: if (active) islandWin.startSystemMove()
            }

            TapHandler {
                onTapped: (eventPoint) => {
                    if (!islandWin.expanded && compactMediaControls.visible) {
                        const p1 = compactMediaControls.mapFromItem(pillBg, eventPoint.position)
                        if (p1.x >= 0 && p1.y >= 0 && p1.x <= compactMediaControls.width && p1.y <= compactMediaControls.height)
                            return
                    }
                    if (islandWin.expanded && expandedControlsRow.visible) {
                        const p2 = expandedControlsRow.mapFromItem(pillBg, eventPoint.position)
                        if (p2.x >= 0 && p2.y >= 0 && p2.x <= expandedControlsRow.width && p2.y <= expandedControlsRow.height)
                            return
                    }
                    islandWin.closePanel()
                    AppController.activateRequested()
                }
            }

            TapHandler {
                acceptedButtons: Qt.MiddleButton
                gesturePolicy: TapHandler.ReleaseWithinBounds
                enabled: islandWin.mode === "media"
                onTapped: islandWin.dismissMedia()
            }

            // Right-click (or Shift+F10 / Menu key when focused): styled context
            // menu tailored to what the pill is showing (#1507).
            focus: true
            Keys.onPressed: (event) => {
                if (islandWin.handlePillKey(event.key, event.modifiers))
                    event.accepted = true
            }
            TapHandler {
                acceptedButtons: Qt.RightButton
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: (eventPoint) => islandWin.openContextMenu(
                    eventPoint.scenePosition.x, eventPoint.scenePosition.y, false)
            }

            // ================================================================
            // COMPACT PILL VIEW (340×40px)
            // ================================================================
            Item {
                id: compactView
                objectName: "compactView"
                anchors.fill: parent
                anchors.leftMargin: islandWin.small ? 4 : 8
                anchors.rightMargin: islandWin.small ? 8 : 10
                visible: !islandWin.expanded || opacity > 0.01
                enabled: !islandWin.expanded
                opacity: islandWin.expanded ? 0.0 : 1.0
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 140 } }

                // Left slot: Album Art / Progress Ring / Call Pulse / Brand Badge
                Item {
                    id: compactLeftSlot
                    objectName: "compactLeftSlot"
                    width: islandWin.small ? 22 : 28
                    height: width
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter

                    // 1. Media album art squircle (round in small pill to stay concentric with its cap)
                    Rectangle {
                        anchors.fill: parent
                        radius: islandWin.small ? Math.round(width / 2) : 8
                        visible: islandWin.mode === "media"
                        color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.24)
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: islandWin.small ? 13 : 16
                            visible: !(islandWin.mediaArt.length > 0 && compactArtImg.status === Image.Ready)
                            name: Icons.music
                            color: islandWin.accent
                        }
                        RoundedImage {
                            id: compactArtImg
                            anchors.fill: parent
                            radius: parent.radius
                            source: islandWin.mode === "media" ? islandWin.mediaArt : ""
                            sourceSize: Qt.size(64, 64)
                        }
                    }

                    // 2. Live file transfer circular progress ring
                    Item {
                        anchors.fill: parent
                        visible: islandWin.mode === "transfer"

                        Shape {
                            anchors.fill: parent
                            preferredRendererType: Shape.CurveRenderer

                            ShapePath {
                                strokeColor: islandWin.wash(0.16)
                                fillColor: "transparent"
                                strokeWidth: islandWin.small ? 2.2 : 2.6
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: compactLeftSlot.width / 2; centerY: compactLeftSlot.height / 2
                                    radiusX: compactLeftSlot.width / 2 - 2.5; radiusY: compactLeftSlot.height / 2 - 2.5
                                    startAngle: 0; sweepAngle: 360
                                }
                            }
                            ShapePath {
                                strokeColor: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                                fillColor: "transparent"
                                strokeWidth: islandWin.small ? 2.2 : 2.6
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: compactLeftSlot.width / 2; centerY: compactLeftSlot.height / 2
                                    radiusX: compactLeftSlot.width / 2 - 2.5; radiusY: compactLeftSlot.height / 2 - 2.5
                                    startAngle: -90
                                    sweepAngle: 360 * (islandWin.transferJustFinished ? 1.0 : Math.max(0.06, islandWin.activeTransferProgress))
                                }
                            }
                        }

                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: islandWin.small ? 12 : 16
                            name: !islandWin.transferJustFinished ? Icons.send
                                : (islandWin.transferFailed ? Icons.close : Icons.check)
                            color: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.ink
                        }
                    }

                    // 3. Call / Notification / Waiting / Ready badge
                    Rectangle {
                        anchors.fill: parent
                        radius: Math.round(width / 2)
                        visible: islandWin.mode === "call" || islandWin.mode === "notification" || islandWin.mode === "waiting" || islandWin.mode === "ready"
                        color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.22)
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            visible: !(islandWin.mode === "notification" && appIcon14.status === Image.Ready)
                                && !(islandWin.mode === "call" && callPhoto14.status === Image.Ready)
                            size: islandWin.small ? 13 : 16
                            name: islandWin.mode === "call"
                                ? Icons.call
                                : (islandWin.mode === "notification"
                                    ? Icons.bell
                                    : (islandWin.mode === "waiting" ? Icons.send : Icons.phone))
                            filled: islandWin.mode === "call"
                            color: islandWin.accent
                        }
                        RoundedImage {
                            id: callPhoto14
                            anchors.fill: parent
                            radius: parent.radius
                            visible: islandWin.mode === "call" && status === Image.Ready
                            source: islandWin.mode === "call" ? (PhoneCall.callerPhoto || "") : ""
                            sourceSize: Qt.size(96, 96)
                        }
                        RoundedImage {
                            id: appIcon14
                            anchors.fill: parent
                            radius: parent.radius
                            visible: islandWin.mode === "notification" && status === Image.Ready
                            source: islandWin.mode === "notification" ? NotificationList.latestIcon : ""
                            sourceSize: Qt.size(96, 96)
                        }
                    }
                }

                // Right slot: Equalizer + inline quick transport controls (or % badge)
                Row {
                    id: compactMediaControls
                    anchors.right: parent.right
                    // Media controls keep their order in a right-to-left language.
                    layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4

                    // A call in progress: where its sound is, the microphone, and how long.
                    Row {
                        id: compactCallStatus
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 6
                        visible: islandWin.mode === "call" && !PhoneCall.ringing
                        Accessible.role: Accessible.StaticText
                        Accessible.name: islandWin.secondaryLabel
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: PhoneCall.callAudio ? Icons.desktop : Icons.phone
                            filled: PhoneCall.callAudio
                            color: PhoneCall.callAudio ? islandWin.accent : islandWin.wash(0.7)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            visible: PhoneCall.controls
                            anchors.verticalCenter: parent.verticalCenter
                            size: 16
                            name: PhoneCall.muted ? Icons.micOff : Icons.mic
                            filled: PhoneCall.muted
                            color: PhoneCall.muted ? islandWin.danger : islandWin.wash(0.7)
                        }
                        Txt {
                            visible: text.length > 0
                            anchors.verticalCenter: parent.verticalCenter
                            role: "label"
                            size: 12
                            color: PhoneCall.held ? "#FBBF24" : islandWin.wash(0.85)
                            text: islandWin.callClock
                        }
                    }

                    // Animated 3-bar equalizer in media mode
                    Row {
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 1.8
                        height: 12
                        visible: islandWin.mode === "media"
                        Repeater {
                            model: 3
                            delegate: Rectangle {
                                id: cEqBar
                                required property int index
                                width: 2.2
                                radius: 1.1
                                anchors.bottom: parent.bottom
                                color: islandWin.accent
                                // Held where it was while the clock rests (the pill opening).
                                height: islandWin.mediaPlaying && !Theme.reduceMotion
                                    ? islandWin.eqHeight(cEqBar.index, islandWin.eqTime)
                                    : (islandWin.mediaPlaying ? 8 : 3)
                            }
                        }
                    }

                    // Quick Play/Pause button right in the compact pill
                    Rectangle {
                        objectName: "compactMediaPlayPauseButton"
                        visible: islandWin.mode === "media" && !islandWin.small
                        width: 28; height: 28
                        radius: 14
                        anchors.verticalCenter: parent.verticalCenter
                        color: cPlayHover.hovered ? islandWin.wash(0.18) : islandWin.wash(0.08)
                        Accessible.role: Accessible.Button
                        Accessible.name: islandWin.mediaPlaying ? qsTr("Pause") : qsTr("Play")
                        Accessible.onPressAction: {
                            if (visible && !islandWin.expanded) {
                                MediaList.command(
                                    islandWin.mediaDeviceId,
                                    islandWin.mediaPlayerId,
                                    islandWin.mediaPlaying ? "pause" : "play",
                                    0
                                )
                            }
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconXs
                            name: islandWin.mediaPlaying ? Icons.pause : Icons.play
                            filled: true
                            color: islandWin.ink
                        }
                        HoverHandler { id: cPlayHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: MediaList.command(
                                islandWin.mediaDeviceId,
                                islandWin.mediaPlayerId,
                                islandWin.mediaPlaying ? "pause" : "play",
                                0
                            )
                        }
                    }

                    // Quick Next Track button right in the compact pill
                    Rectangle {
                        objectName: "compactMediaNextButton"
                        visible: islandWin.mode === "media" && islandWin.mediaCanNext && !islandWin.small
                        width: 28; height: 28
                        radius: 14
                        anchors.verticalCenter: parent.verticalCenter
                        color: cNextHover.hovered ? islandWin.wash(0.18) : "transparent"
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Next track")
                        Accessible.onPressAction: {
                            if (visible && !islandWin.expanded)
                                MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconXs
                            name: Icons.skipNext
                            filled: true
                            color: islandWin.wash(0.85)
                        }
                        HoverHandler { id: cNextHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
                        }
                    }

                    // Transfer percentage pill
                    Txt {
                        visible: islandWin.mode === "transfer" && !islandWin.transferJustFinished
                        anchors.verticalCenter: parent.verticalCenter
                        role: "caption"
                        size: 11
                        weight: Font.Bold
                        color: islandWin.accent
                        text: Math.round(islandWin.activeTransferProgress * 100) + "%"
                    }
                }

                // Center slot: Scrolling / crisp title + subtle artist/subtitle
                Item {
                    id: compactTitleClip
                    objectName: "compactTitleClip"
                    anchors.left: compactLeftSlot.right
                    anchors.leftMargin: islandWin.small ? 6 : 9
                    anchors.right: compactMediaControls.left
                    anchors.rightMargin: islandWin.small ? 6 : 8
                    anchors.verticalCenter: parent.verticalCenter
                    height: 24
                    clip: true
                    // In the small pill, keep a calm single-line label whenever there's room
                    // (active calls use the space for their audio/mic/time status instead).
                    opacity: !islandWin.small || width >= 24 ? 1 : 0
                    visible: opacity > 0
                    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120 } }

                    readonly property bool shouldMarquee: compactTitleMetrics.width > compactTitleClip.width
                        && islandWin.visible && !islandWin.expanded && !islandWin.small
                        && compactTitleClip.visible && !Theme.reduceMotion

                    TextMetrics {
                        id: compactTitleMetrics
                        font: compactTitleTxt.font
                        text: islandWin.small
                            ? islandWin.primaryLabel
                            : islandWin.primaryLabel + (islandWin.mediaArtist.length > 0 && islandWin.mode === "media" ? "  ·  " + islandWin.mediaArtist : "")
                    }

                    Txt {
                        id: compactTitleTxt
                        objectName: "compactTitleTxt"
                        anchors.verticalCenter: parent.verticalCenter
                        width: compactTitleClip.shouldMarquee ? compactTitleMetrics.width : compactTitleClip.width
                        role: "label"
                        size: islandWin.small ? 11 : 12
                        weight: Font.DemiBold
                        color: islandWin.ink
                        elide: compactTitleClip.shouldMarquee ? Text.ElideNone : Text.ElideRight
                        text: compactTitleMetrics.text

                        property real travel: 0
                        x: LayoutMirroring.enabled ? compactTitleClip.width - width + travel : -travel
                        SequentialAnimation on travel {
                            running: compactTitleClip.shouldMarquee && islandWin.visible && !islandWin.expanded
                                     && !Theme.reduceMotion
                            onRunningChanged: if (!running) compactTitleTxt.travel = 0
                            loops: Animation.Infinite
                            PauseAnimation { duration: 1200 }
                            NumberAnimation {
                                from: 0
                                to: Math.max(0, compactTitleMetrics.width - compactTitleClip.width + 12)
                                duration: Math.max(1800, (compactTitleMetrics.width - compactTitleClip.width) * 28)
                                easing.type: Easing.InOutSine
                            }
                            PauseAnimation { duration: 900 }
                            NumberAnimation {
                                to: 0
                                duration: 900
                                easing.type: Easing.OutCubic
                            }
                        }
                        onTextChanged: travel = 0
                    }
                }
            }

            // ================================================================
            // EXPANDED PILL VIEW (380×88px on hover or incoming call)
            // ================================================================
            Item {
                id: expandedView
                objectName: "expandedView"
                anchors.fill: parent
                anchors.leftMargin: 14
                anchors.rightMargin: 14
                anchors.topMargin: 12
                anchors.bottomMargin: 12
                visible: islandWin.expanded || opacity > 0.01
                enabled: islandWin.expanded
                opacity: islandWin.expanded ? 1.0 : 0.0
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 160 } }

                // Left cover / artwork / progress dial (48×48px)
                Item {
                    id: expLeftSlot
                    width: 48
                    height: 48
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter

                    Rectangle {
                        anchors.fill: parent
                        radius: 12
                        visible: islandWin.mode === "media"
                        color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.24)
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: 24
                            visible: !(islandWin.mediaArt.length > 0 && expArtImg.status === Image.Ready)
                            name: Icons.music
                            color: islandWin.accent
                        }
                        RoundedImage {
                            id: expArtImg
                            anchors.fill: parent
                            radius: 12
                            source: islandWin.mode === "media" ? islandWin.mediaArt : ""
                            sourceSize: Qt.size(112, 112)
                        }
                    }

                    Item {
                        anchors.fill: parent
                        visible: islandWin.mode === "transfer"

                        Shape {
                            anchors.fill: parent
                            preferredRendererType: Shape.CurveRenderer
                            ShapePath {
                                strokeColor: islandWin.wash(0.16)
                                fillColor: "transparent"
                                strokeWidth: 3.4
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: 24; centerY: 24
                                    radiusX: 19; radiusY: 19
                                    startAngle: 0; sweepAngle: 360
                                }
                            }
                            ShapePath {
                                strokeColor: islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                                fillColor: "transparent"
                                strokeWidth: 3.4
                                capStyle: ShapePath.RoundCap
                                PathAngleArc {
                                    centerX: 24; centerY: 24
                                    radiusX: 19; radiusY: 19
                                    startAngle: -90
                                    sweepAngle: 360 * (islandWin.transferJustFinished ? 1.0 : Math.max(0.06, islandWin.activeTransferProgress))
                                }
                            }
                        }

                        Txt {
                            anchors.centerIn: parent
                            size: 10
                            weight: Font.Bold
                            color: islandWin.ink
                            text: islandWin.transferJustFinished
                                ? (islandWin.transferFailed ? "!" : "100%")
                                : (Math.round(islandWin.activeTransferProgress * 100) + "%")
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        radius: 24
                        visible: islandWin.mode === "call" || islandWin.mode === "notification" || islandWin.mode === "waiting" || islandWin.mode === "ready"
                        color: Qt.rgba(islandWin.accent.r, islandWin.accent.g, islandWin.accent.b, 0.22)
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            visible: !(islandWin.mode === "notification" && appIcon22.status === Image.Ready)
                                && !(islandWin.mode === "call" && callPhoto22.status === Image.Ready)
                            size: 24
                            name: islandWin.mode === "call"
                                ? Icons.call
                                : (islandWin.mode === "notification"
                                    ? Icons.bell
                                    : (islandWin.mode === "waiting" ? Icons.send : Icons.phone))
                            filled: islandWin.mode === "call"
                            color: islandWin.accent
                        }
                        RoundedImage {
                            id: callPhoto22
                            anchors.fill: parent
                            radius: 24
                            visible: islandWin.mode === "call" && status === Image.Ready
                            source: islandWin.mode === "call" ? (PhoneCall.callerPhoto || "") : ""
                            sourceSize: Qt.size(96, 96)
                        }
                        RoundedImage {
                            id: appIcon22
                            anchors.fill: parent
                            radius: 24
                            visible: islandWin.mode === "notification" && status === Image.Ready
                            source: islandWin.mode === "notification" ? NotificationList.latestIcon : ""
                            sourceSize: Qt.size(96, 96)
                        }
                    }
                }

                // Center title + subtitle + thin progress bar
                Column {
                    anchors.left: expLeftSlot.right
                    anchors.leftMargin: 12
                    anchors.right: expandedControlsRow.left
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 3

                    Txt {
                        width: parent.width
                        role: "title"
                        size: 13
                        weight: Font.DemiBold
                        color: islandWin.ink
                        elide: Text.ElideRight
                        text: islandWin.primaryLabel
                    }

                    Txt {
                        width: parent.width
                        role: "caption"
                        size: 11
                        color: islandWin.wash(0.68)
                        elide: Text.ElideRight
                        text: islandWin.secondaryLabel
                    }

                    // Sleek progress bar for media or transfer
                    Rectangle {
                        visible: (islandWin.mode === "media" && islandWin.mediaDuration > 0) || islandWin.mode === "transfer"
                        width: parent.width
                        height: 3.5
                        radius: 1.75
                        color: islandWin.wash(0.16)

                        Rectangle {
                            height: parent.height
                            radius: parent.radius
                            color: islandWin.mode === "transfer" && islandWin.transferJustFinished ? islandWin.transferEndColor : islandWin.accent
                            width: {
                                if (islandWin.mode === "transfer")
                                    return parent.width * (islandWin.transferJustFinished ? 1.0 : Math.max(0.04, islandWin.activeTransferProgress))
                                if (islandWin.mediaDuration > 0)
                                    return parent.width * Math.max(0, Math.min(1, islandWin.mediaPositionNow / islandWin.mediaDuration))
                                return 0
                            }
                            Behavior on width { enabled: !Theme.reduceMotion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                        }
                    }
                }

                // Right action buttons in expanded pill
                Row {
                    id: expandedControlsRow
                    anchors.right: parent.right
                    // Media controls keep their order in a right-to-left language.
                    layoutDirection: LayoutMirroring.enabled ? Qt.RightToLeft : Qt.LeftToRight
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6

                    // ---- Call controls: Answer (when ringing), Mute, Speaker, Hang up ----
                    Rectangle {
                        objectName: "islandAnswer"
                        visible: islandWin.mode === "call" && PhoneCall.ringing && PhoneCall.canEnd
                        width: 40; height: 40; radius: 20
                        anchors.verticalCenter: parent.verticalCenter
                        color: Theme.callAccept
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Answer call")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                PhoneCall.answer()
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconLg
                            name: Icons.call
                            filled: true
                            color: Theme.callAcceptContent
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: PhoneCall.answer() }
                    }

                    // Silence: the ring stops here and on the phone; the call still rings for the caller.
                    Rectangle {
                        objectName: "islandSilence"
                        visible: islandWin.mode === "call" && PhoneCall.ringing && !PhoneCall.silenced && PhoneCall.app.length === 0
                        width: 36; height: 36; radius: 18
                        anchors.verticalCenter: parent.verticalCenter
                        color: islandWin.wash(0.12)
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Silence")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                PhoneCall.silence()
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: Icons.soundOff
                            color: islandWin.ink
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: PhoneCall.silence() }
                    }

                    Rectangle {
                        objectName: "islandMute"
                        visible: islandWin.mode === "call" && !PhoneCall.ringing && PhoneCall.controls
                        width: 36; height: 36; radius: 18
                        anchors.verticalCenter: parent.verticalCenter
                        color: PhoneCall.muted ? islandWin.wash(0.26) : islandWin.wash(0.12)
                        Accessible.role: Accessible.Button
                        Accessible.name: PhoneCall.muted ? qsTr("Unmute microphone") : qsTr("Mute microphone")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                PhoneCall.setMute(!PhoneCall.muted)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: PhoneCall.muted ? Icons.micOff : Icons.mic
                            filled: PhoneCall.muted
                            color: islandWin.ink
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: PhoneCall.setMute(!PhoneCall.muted) }
                    }

                    // The call's sound on this PC (call.audio), lit while it's here.
                    Rectangle {
                        objectName: "islandCallAudio"
                        visible: islandWin.mode === "call" && !PhoneCall.ringing && PhoneCall.callAudioAvailable
                        width: 36; height: 36; radius: 18
                        anchors.verticalCenter: parent.verticalCenter
                        color: PhoneCall.callAudio ? islandWin.wash(0.26) : islandWin.wash(0.12)
                        Accessible.role: Accessible.Button
                        Accessible.name: PhoneCall.callAudio ? qsTr("Back to phone") : qsTr("On PC")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                PhoneCall.moveCallAudio(!PhoneCall.callAudio)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: Icons.desktop
                            filled: PhoneCall.callAudio
                            color: islandWin.ink
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: PhoneCall.moveCallAudio(!PhoneCall.callAudio) }
                    }

                    Rectangle {
                        objectName: "islandEndCall"
                        visible: islandWin.mode === "call" && PhoneCall.canEnd
                        width: 40; height: 40; radius: 20
                        anchors.verticalCenter: parent.verticalCenter
                        color: Theme.callEnd
                        Accessible.role: Accessible.Button
                        Accessible.name: PhoneCall.ringing ? qsTr("Decline call") : qsTr("End call")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                PhoneCall.end()
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconLg
                            name: Icons.callEnd
                            filled: true
                            color: Theme.callEndContent
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: PhoneCall.end() }
                    }

                    // ---- Media controls: Switch source, Previous, Play/Pause, Next ----
                    Rectangle {
                        objectName: "islandSwitchSource"
                        visible: islandWin.mode === "media" && islandWin.mediaSources > 1
                        width: 32; height: 32; radius: 16
                        anchors.verticalCenter: parent.verticalCenter
                        color: expSwitchHover.hovered ? islandWin.wash(0.20) : "transparent"
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Switch to the next player")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                islandWin.nextMediaSource()
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: islandWin.mediaDeviceId === "local" ? Icons.phone : Icons.desktop
                            color: islandWin.wash(0.85)
                        }
                        HoverHandler { id: expSwitchHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: islandWin.nextMediaSource() }
                    }

                    Rectangle {
                        objectName: "expandedMediaPrevButton"
                        visible: islandWin.mode === "media" && islandWin.mediaCanPrev
                        width: 32; height: 32; radius: 16
                        anchors.verticalCenter: parent.verticalCenter
                        color: expPrevHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.08)
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Previous track")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "previous", 0)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: Icons.skipPrevious
                            filled: true
                            color: islandWin.ink
                        }
                        HoverHandler { id: expPrevHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "previous", 0)
                        }
                    }

                    Rectangle {
                        objectName: "expandedMediaPlayPauseButton"
                        visible: islandWin.mode === "media"
                        width: 40; height: 40; radius: 20
                        anchors.verticalCenter: parent.verticalCenter
                        color: islandWin.accent
                        Accessible.role: Accessible.Button
                        Accessible.name: islandWin.mediaPlaying ? qsTr("Pause") : qsTr("Play")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded) {
                                MediaList.command(
                                    islandWin.mediaDeviceId,
                                    islandWin.mediaPlayerId,
                                    islandWin.mediaPlaying ? "pause" : "play",
                                    0
                                )
                            }
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconLg
                            name: islandWin.mediaPlaying ? Icons.pause : Icons.play
                            filled: true
                            // Play's weight sits left of its box: nudge it to look centred.
                            opticalX: islandWin.mediaPlaying ? 0 : 1
                            color: islandWin.accentContent
                        }
                        HoverHandler { cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: MediaList.command(
                                islandWin.mediaDeviceId,
                                islandWin.mediaPlayerId,
                                islandWin.mediaPlaying ? "pause" : "play",
                                0
                            )
                        }
                    }

                    Rectangle {
                        objectName: "expandedMediaNextButton"
                        visible: islandWin.mode === "media" && islandWin.mediaCanNext
                        width: 32; height: 32; radius: 16
                        anchors.verticalCenter: parent.verticalCenter
                        color: expNextHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.08)
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Next track")
                        Accessible.onPressAction: {
                            if (visible && islandWin.expanded)
                                MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconMd
                            name: Icons.skipNext
                            filled: true
                            color: islandWin.ink
                        }
                        HoverHandler { id: expNextHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            onTapped: MediaList.command(islandWin.mediaDeviceId, islandWin.mediaPlayerId, "next", 0)
                        }
                    }

                    Rectangle {
                        objectName: "mediaDismissButton"
                        visible: islandWin.mode === "media"
                        width: 32; height: 32; radius: 16
                        anchors.verticalCenter: parent.verticalCenter
                        color: expDismissHover.hovered ? islandWin.wash(0.20) : "transparent"
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Hide media")
                        Accessible.onPressAction: islandWin.dismissMedia()
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconSm
                            name: Icons.close
                            color: expDismissHover.hovered ? islandWin.ink : islandWin.wash(0.68)
                        }
                        HoverHandler { id: expDismissHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: islandWin.dismissMedia()
                        }
                    }

                    // ---- Transfer close button (hide from Island or cancel transfer) ----
                    Rectangle {
                        id: transferCloseButton
                        objectName: "transferCloseButton"
                        visible: islandWin.mode === "transfer" && !islandWin.transferJustFinished && islandWin.activeTransferId.length > 0
                        width: 32; height: 32; radius: 16
                        anchors.verticalCenter: parent.verticalCenter
                        color: expCancelHover.hovered ? islandWin.wash(0.20) : islandWin.wash(0.10)
                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Transfer options")
                        Accessible.onPressAction: {
                            const pt = transferCloseButton.mapToItem(null, transferCloseButton.width / 2, transferCloseButton.height / 2)
                            islandWin.openTransferCloseMenu(pt.x, pt.y)
                        }
                        Icon {
                            grade: islandWin.iconGrade
                            anchors.centerIn: parent
                            size: Theme.iconSm
                            name: Icons.close
                            color: islandWin.ink
                        }
                        HoverHandler { id: expCancelHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler {
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: (eventPoint) => islandWin.openTransferCloseMenu(
                                eventPoint.scenePosition.x, eventPoint.scenePosition.y)
                        }
                    }
                }
            }
        }
    }
}
