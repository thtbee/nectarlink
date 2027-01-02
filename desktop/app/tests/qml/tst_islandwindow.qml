// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The island says how transfers really ended: "complete" only for one that
// finished, "failed" for one that didn't, and nothing for a cancelled one.
Item {
    id: root
    width: 480
    height: 120

    IslandWindow {
        id: island
    }

    Component { id: islandComponent; IslandWindow {} }
    SignalSpy { id: activateSpy; target: AppController; signalName: "activateRequested" }

    // Stands in for the main window: only its frames matter to the Island.
    QtObject {
        id: fakeMain
        signal frameSwapped()
    }

    // Walk visual children from `contentItem`: QML children of `Window` are
    // QObject-parented to the Window rather than `contentItem` (#876).
    function findByObjectName(item, name) {
        if (!item)
            return null
        if (item.objectName === name)
            return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const found = findByObjectName(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "IslandWindow"
        when: windowShown

        function unfinished() {
            let n = 0
            for (let i = 0; i < TransferList.count; i++) {
                const s = TransferList.get(i).status
                if (s !== "done" && s !== "failed" && s !== "cancelled")
                    n++
            }
            return n
        }

        function start(id, title, incoming, savedPath) {
            TransferList.append({
                transferId: id,
                title: title,
                progress: 0.5,
                rate: 1000,
                incoming: Boolean(incoming),
                status: "running",
                savedPath: savedPath || ""
            })
            TransferList.active = unfinished()
            return TransferList.count - 1
        }

        function setStatus(row, status) {
            TransferList.setProperty(row, "status", status)
            TransferList.active = unfinished()
        }

        // The area is read again when the scale changes, but not from within the
        // first reading of the scale itself.
        function test_making_it_with_a_work_area_is_no_binding_loop() {
            failOnWarning(/Binding loop/)
            const before = AppController.workAreaForTest
            AppController.workAreaForTest = { x: 0, y: 40, width: 1920, height: 1000 }
            const made = createTemporaryObject(islandComponent, root)
            compare(made.areaY, 40 / made.dpr)
            AppController.workAreaForTest = { x: 0, y: 80, width: 1920, height: 960 }
            made.scheduleWorkAreaRefresh()
            compare(made.areaY, 80 / made.dpr, "once it's there, a change counts")
            AppController.workAreaForTest = before
        }

        // Windows draws a square shadow around a popup, past the menu's round corners.
        function test_the_menu_has_no_shadow_of_the_systems() {
            verify((island.contextMenuWindow.flags & Qt.NoDropShadowWindowHint) !== 0)
        }

        function init() {
            island.contextMenuWindow.close()
            island.hideDurationMs = 60 * 60 * 1000
            island.unhideIsland()
            // Going active and back clears a banner and its timer from the last test.
            TransferList.active = 1
            TransferList.clear()
            island.transferJustFinished = false
            island.transferFailed = false
            island.finishedTransferTitle = ""
            island.finishedTransferId = ""
            island.finishedTransferIncoming = false
            island.finishedTransferSavedPath = ""
            TransferList.active = 0
            TransferList.waitingCount = 0
            TransferList.openedIds = []
            TransferList.shownInFolderIds = []
            MediaList.clear()
            MediaList.updating = false
            MediaList.lastCommands = []
            MediaList.phoneSoundStates = ({})
            MediaList.lastPhoneSound = null
            island.mediaPick = ""
            island.mediaPickAllowsPaused = false
            island.lastPlayingMedia = ({})
            island.recentPausedMedia = ({})
            island.pausedMediaSeq = 0
            island.maxPausedMedia = 5
            island.pausedKeepMs = 5 * 60 * 1000
            island.dismissedMedia = ({})
            island.hiddenMediaTrack = null
            island.recomputeMedia()
            Agents.islandStatuses = "[]"
            Agents.calls = []
            island.statusPick = 0
            Preferences.nectarIslandPcMedia = false
            Preferences.streamPcAudioToPhone = false
            NotificationList.reset()
            island.lastNotificationAlertRevision = 0
            AppController.highlightTarget = ""
            ClipboardOverlays.openNowPlayingCalls = 0
            AppController.featureStates = ({})
            AppController.notificationsPaused = false
            Preferences.nectarIslandEdge = "top"
            Preferences.nectarIslandPosition = "center"
            Preferences.nectarIslandSize = 100
            Preferences.textSize = 100
            Preferences.nectarIslandStepAside = true
            Preferences.nectarIslandShow = "activity"
            Preferences.nectarIslandSmall = false
            island.briefMs = 5000
            island.briefShown = false
            island.workAreaSettleMs = 300
            AppController.workAreaForTest = null
            island.workArea = AppController.workArea()
            AppController.islandAwareForTest = false
            AppController.islandCoverForTest = 0
            AppController.pointerInsideForTest = false
            AppController.lastIslandCoverArea = null
            island.cover = 0
            island.claimed = false
            island.peeking = false
            island.peekMs = 3000
            island.notificationToastMs = 4200
            island.transferDoneMs = 3200
            island.toastLeaveMs = 400
            island.notificationToastActive = false
            island.notificationToastExpired = false
            island.transferDoneExpired = false
            island.dismissedTransfers = ({})
            island.allTransfersDismissed = false
            island.recomputeTransfer()
            TransferList.cancelledIds = []
            AppController.islandTransferMenuAt = null
            AppController.islandTransferMenuAction = ""
            ring(false)
            activateSpy.clear()
            island.onMac = false
            Preferences.nectarIsland = true
            Preferences.nectarIslandNotifications = true
            Preferences.menuBarStatus = true
            island.closePanel()
            AppController.menuBarItemShownForTest = true
            AppController.menuBarPanelAt = ({ x: 1030, y: 39 })
            PhoneCall.caller = ""
            PhoneCall.since = 0
            PhoneCall.answers = 0
            PhoneCall.ends = 0
            PhoneCall.silences = 0
            PhoneCall.lastMuteSet = null
            PhoneCall.lastCallAudioSet = null
            PhoneCall.controls = false
            PhoneCall.callAudio = false
            PhoneCall.callAudioAvailable = false
            PhoneCall.canEnd = false
            PhoneCall.muted = false
            PhoneCall.silenced = false
            PhoneCall.app = ""
            AppController.menuBarLive = null
            AppController.islandHiddenForTray = false
        }

        // What programs show (#1506), the newest first as the app has them.
        function programs(...list) {
            Agents.islandStatuses = JSON.stringify(list.map((s, i) => Object.assign({
                program: "CC Switch", start: 10 - i, icon: "sparkle", text: "62% left", value: 62,
                endsAt: null, resetsAt: null, lines: []
            }, s)))
        }
        function part(name) { return findByObjectName(island.contentItem, name) }

        function test_a_programs_status_shows_after_everything_of_nectarlinks() {
            programs({})
            compare(island.mode, "status")
            verify(island.visible)
            MediaList.append({ deviceId: "a", playerId: "p", app: "Music", title: "Song", artist: "", art: "",
                               playing: true, canPlay: true, canPause: true, canNext: true, canPrevious: true,
                               duration: 0, position: 0, positionAt: 0 })
            tryCompare(island, "mode", "media")
            start("t", "holiday.mp4")
            compare(island.mode, "transfer")
            ring(true)
            compare(island.mode, "call")
            ring(false)
            setStatus(0, "cancelled")
            MediaList.clear()
            tryCompare(island, "mode", "status")
            TransferList.waitingCount = 2
            compare(island.mode, "waiting")
            TransferList.waitingCount = 0
            programs()
            Agents.islandStatuses = "[]"
            compare(island.mode, "idle")
        }

        function test_a_program_is_always_named_with_what_it_says() {
            failOnWarning(/Binding loop/)
            programs({ text: "a long text that can't all fit in the pill beside the program's name" })
            const name = part("compactTitleTxt")
            const text = part("compactStatusText")
            compare(name.text, "CC Switch")
            verify(!name.truncated, "the text gives way")
            verify(text.visible && text.truncated)
            verify(!part("compactTitleClip").shouldMarquee, "nothing scrolls the name away")
            compare(part("compactStatusValue").text, "62%")
            Preferences.nectarIslandSmall = true
            island.peeking = false
            tryVerify(() => !text.visible)
            compare(name.text, "CC Switch")
            verify(!part("compactStatusValue").visible)
        }

        function test_what_a_program_says_is_drawn_as_its_written() {
            programs({ program: "Build", text: "<a href='https://a.b'>Click</a>",
                       lines: [{ label: "<b>x</b>", value: "<img src='file:///c:/a.png'>" }] })
            const details = part("islandStatusDetails")
            const all = []
            const walk = item => {
                if (item.textFormat !== undefined && item.text.length > 0) all.push(item)
                for (const child of item.children) walk(child)
            }
            walk(details)
            walk(part("compactTitleClip"))
            verify(all.length >= 5)
            for (const t of all) compare(t.textFormat, Text.PlainText, t.text)
        }

        function test_the_opened_island_has_a_programs_lines_and_time() {
            const soon = new Date()
            soon.setHours(23, 59, 59, 0)
            programs({ resetsAt: Math.floor(soon.getTime() / 1000),
                       lines: [{ label: "Session", value: "62%" }, { label: "Week", value: "80%" }] })
            const details = part("islandStatusDetails")
            compare(details.rows.length, 3)
            verify(details.time.indexOf("Resets: ") === 0, details.time)
            verify(!details.roomy && part("islandStatusBeside").text === "62% left")
            verify(details.height <= 64, "it fits the pill: " + details.height)
            const name = part("islandStatusName")
            compare(name.x, 0)
            island.LayoutMirroring.enabled = true
            compare(Math.round(name.x + name.width), Math.round(details.width), "right-to-left, it starts at the right")
            island.LayoutMirroring.enabled = false
            programs({ endsAt: Math.floor(Date.now() / 1000) - 60 })
            island.statusNow = Date.now()
            compare(details.time, "", "over")
            verify(details.roomy)
        }

        function test_programs_take_turns_and_can_be_hidden_until_they_start_again() {
            programs({ program: "Build" }, { program: "CC Switch" })
            compare(island.primaryLabel, "Build")
            verify(part("statusNextButton").visible || !island.expanded)
            island.nextStatus()
            compare(island.primaryLabel, "CC Switch")
            programs({ program: "Build" }, { program: "CC Switch", text: "61% left" })
            compare(island.secondaryLabel, "61% left", "a change keeps the one picked")
            island.dismissStatus()
            compare(island.primaryLabel, "Build")
            verify(island.canUnhide)
            island.runMenuAction("status:hide")
            compare(island.mode, "idle")
            programs({ program: "Build", start: 11 }, { program: "Old", start: 10 }, { program: "CC Switch", start: 9 })
            compare(island.primaryLabel, "Build", "started again, it shows")
            island.unhideIsland()
            compare(island.visibleStatuses.length, 3)
        }

        function test_a_program_can_be_turned_off_from_the_island() {
            programs({})
            const entries = island.menuEntries()
            compare(entries.find(e => e.key === "status:off").label, "Turn off for CC Switch")
            verify(!entries.some(e => e.key === "app:open"))
            island.runMenuAction("status:off")
            compare(Agents.calls, [["allowIslandProgram", "CC Switch", false]])
        }

        // The menu says "Turn off for CC Switch": it may not stay open over another program.
        function test_the_menu_closes_when_another_program_shows() {
            programs({ start: 5 })
            island.contextMenuWindow.openAt(10, 10, island.menuEntries(), false)
            verify(island.contextMenuWindow.opened)
            programs({ start: 5, text: "61% left" })
            verify(island.contextMenuWindow.opened, "a new text of the same one leaves it open")
            programs({ program: "Build", start: 6 }, { start: 5 })
            compare(island.primaryLabel, "Build")
            verify(!island.contextMenuWindow.opened)
            compare(Agents.calls, [])
        }

        function test_in_the_menu_bar_programs_show_nothing() {
            inTheMenuBar()
            programs({})
            compare(island.mode, "idle")
        }

        // The Island in the macOS menu bar: the item shows what's live, and
        // the window is the card under it.
        function inTheMenuBar() {
            island.onMac = true
            Preferences.nectarIsland = false
        }

        function test_only_hyprland_gets_a_fixed_size_window() {
            // Hyprland floats a window whose smallest and largest sizes match;
            // anywhere else the Island's window keeps its sizes free.
            compare(island.placedByHyprland, false)
            compare(island.minimumWidth, 0)
            compare(island.minimumHeight, 0)
            verify(island.maximumWidth > 100000)
            verify(island.maximumHeight > 100000)
        }

        function test_on_a_mac_the_island_lives_in_the_menu_bar_unless_the_pill_is_chosen() {
            island.onMac = true
            verify(!island.inMenuBar, "the floating pill is on")
            Preferences.nectarIsland = false
            verify(island.inMenuBar)
            Preferences.menuBarStatus = false
            verify(!island.inMenuBar, "the Island is off")
            Preferences.menuBarStatus = true
            island.onMac = false
            verify(!island.inMenuBar, "only on a Mac")
        }

        function test_in_the_menu_bar_the_item_shows_a_transfer_and_the_card_waits_for_a_click() {
            inTheMenuBar()
            start("a", "holiday.mp4")
            compare(island.mode, "transfer")
            compare(AppController.menuBarLive.kind, "transfer")
            compare(AppController.menuBarLive.percent, 50)
            compare(AppController.menuBarLive.tooltip, island.primaryLabel + " · " + island.secondaryLabel)
            verify(!island.visible, "no card until the item is clicked")
            AppController.islandPanelToggled()
            verify(island.visible)
            verify(island.expanded, "the card is the open Island")
            compare(island.x, 1030)
            compare(island.y, 39)
            verify(AppController.menuBarPanelShown)
            AppController.islandPanelToggled()
            verify(!island.visible, "a second click closes it")
            verify(!AppController.menuBarPanelShown)
        }

        function test_a_click_outside_closes_the_card_and_so_does_the_end_of_whats_live() {
            inTheMenuBar()
            const row = start("a", "holiday.mp4")
            AppController.islandPanelToggled()
            verify(island.visible)
            AppController.islandPanelDismissed()
            verify(!island.visible)
            AppController.islandPanelToggled()
            verify(island.visible)
            setStatus(row, "cancelled")
            compare(island.mode, "idle")
            verify(!island.visible)
            verify(!island.panelOpen, "it doesn't come back with the next transfer")
            compare(AppController.menuBarLive.kind, "idle")
        }

        function test_a_ringing_call_opens_the_card_by_itself_when_the_item_can_be_seen() {
            inTheMenuBar()
            PhoneCall.caller = "Ana"
            ring(true)
            try {
                compare(AppController.menuBarLive.kind, "ringing")
                compare(AppController.menuBarLive.caller, "Ana")
                verify(island.visible)
            } finally {
                ring(false)
            }
            verify(!island.visible, "answered or over: the card goes")
        }

        function test_with_the_item_out_of_sight_a_ringing_call_leaves_the_card_closed() {
            inTheMenuBar()
            AppController.menuBarItemShownForTest = false
            ring(true)
            try {
                verify(!island.visible, "the banner rings instead")
                compare(AppController.menuBarLive.kind, "ringing")
            } finally {
                ring(false)
            }
        }

        function test_a_ringing_call_can_be_silenced_from_the_island_until_it_is() {
            PhoneCall.caller = "Ana"
            PhoneCall.silences = 0
            ring(true)
            try {
                tryVerify(() => island.visible)
                tryCompare(island, "expanded", true, 1500)
                waitForRendering(island.contentItem, 500)
                const silence = root.findByObjectName(island.contentItem, "islandSilence")
                verify(silence, "a Silence button beside Answer")
                tryVerify(() => silence.visible && silence.width > 0)
                compare(silence.Accessible.name, "Silence")
                waitForRendering(silence, 500)
                mouseClick(silence)
                compare(PhoneCall.silences, 1)
                // Silenced here or on the phone: still ringing for the caller, nothing more to silence.
                PhoneCall.silenced = true
                verify(!silence.visible)
                PhoneCall.silenced = false
                // A call in an app rings with the app's own sound, which the phone can't silence.
                PhoneCall.app = "WhatsApp"
                verify(!silence.visible)
            } finally {
                PhoneCall.app = ""
                PhoneCall.silenced = false
                ring(false)
            }
        }

        function test_an_answered_call_shows_its_time_on_the_item() {
            inTheMenuBar()
            PhoneCall.caller = "Ana"
            PhoneCall.since = Date.now() - 65000
            PhoneCall.active = true
            try {
                island.callNow = Date.now()
                compare(AppController.menuBarLive.kind, "call")
                verify(AppController.menuBarLive.seconds >= 65)
            } finally {
                PhoneCall.active = false
            }
        }

        function postAlert(app, title, alertCount, totalCount) {
            NotificationList.latestApp = app
            NotificationList.latestTitle = title
            NotificationList.latestDevice = "phone"
            NotificationList.latestKey = app
            const regular = alertCount !== undefined ? alertCount : Math.max(1, NotificationList.alertCount + 1)
            NotificationList.alertCount = regular
            NotificationList.count = totalCount !== undefined ? totalCount : Math.max(regular, NotificationList.count)
            NotificationList.alertRevision += 1
        }

        function test_in_the_menu_bar_notifications_stay_banners() {
            inTheMenuBar()
            postAlert("Signal", "Lunch?", 1, 1)
            compare(island.mode, "idle")
            verify(!island.takesAlerts)
            verify(!AppController.islandTakesAlerts)
        }

        function test_the_floating_pill_leaves_the_menu_bar_item_alone() {
            island.onMac = true
            start("a", "holiday.mp4")
            compare(island.mode, "transfer")
            compare(AppController.menuBarLive.kind, "idle")
        }

        function test_on_a_mac_new_notifications_are_left_to_the_pill_while_it_shows_them() {
            island.onMac = true
            compare(island.mode, "idle")
            verify(AppController.islandTakesAlerts)
            Preferences.nectarIslandNotifications = false
            verify(!AppController.islandTakesAlerts, "the pill doesn't show alerts")
            Preferences.nectarIslandNotifications = true
            verify(AppController.islandTakesAlerts)
            // A transfer comes first, so a new notification gets its banner.
            start("a", "holiday.mp4")
            compare(island.mode, "transfer")
            verify(!AppController.islandTakesAlerts)
        }

        function test_elsewhere_notifications_keep_their_banners() {
            compare(island.mode, "idle")
            verify(!island.takesAlerts)
            verify(!AppController.islandTakesAlerts)
        }

        function test_a_finished_transfer_says_complete() {
            setStatus(start("a", "holiday.mp4"), "done")
            compare(island.mode, "transfer")
            compare(island.primaryLabel, "Transfer complete")
            compare(island.secondaryLabel, "holiday.mp4")
        }

        function test_a_failed_transfer_says_failed() {
            setStatus(start("a", "holiday.mp4"), "failed")
            compare(island.mode, "transfer")
            compare(island.primaryLabel, "Transfer failed")
            compare(island.secondaryLabel, "holiday.mp4")
        }

        function test_a_cancelled_transfer_says_nothing() {
            setStatus(start("a", "holiday.mp4"), "cancelled")
            compare(island.mode, "idle")
        }

        function test_one_failure_in_a_batch_is_not_hidden_by_a_later_success() {
            const a = start("a", "bad.bin")
            const b = start("b", "good.bin")
            setStatus(a, "failed")
            compare(island.transferJustFinished, false, "the other is still going")
            setStatus(b, "done")
            compare(island.primaryLabel, "Transfer failed")
            compare(island.secondaryLabel, "bad.bin")
        }

        function test_a_paused_transfer_keeps_its_name() {
            const a = start("a", "holiday.mp4")
            setStatus(a, "paused")
            compare(island.mode, "transfer")
            compare(island.primaryLabel, "holiday.mp4")
            compare(island.activeTransferId, "a")
        }

        function test_a_new_transfer_replaces_a_failed_banner_and_starts_afresh() {
            setStatus(start("a", "bad.bin"), "failed")
            const b = start("b", "good.bin")
            compare(island.primaryLabel, "good.bin")
            compare(island.transferJustFinished, false)
            setStatus(b, "done")
            compare(island.primaryLabel, "Transfer complete")
            compare(island.secondaryLabel, "good.bin")
        }

        function test_an_old_failure_in_the_list_does_not_colour_a_new_transfer() {
            TransferList.append({
                transferId: "old", title: "old.bin", progress: 0, rate: 0, incoming: false, status: "failed", savedPath: ""
            })
            setStatus(start("a", "holiday.mp4"), "done")
            compare(island.primaryLabel, "Transfer complete")
        }

        function player(device, id, title, isPlaying) {
            MediaList.append({
                deviceId: device, playerId: id, app: id, title: title, artist: "", art: "",
                playing: isPlaying === undefined ? true : Boolean(isPlaying),
                canPlay: true, canPause: true, canNext: true, canPrevious: true,
                duration: 0, position: 0, positionAt: 0
            })
        }

        function test_the_pcs_own_players_show_only_when_asked_and_switch_with_a_phones() {
            MediaList.clear()
            island.mediaPick = ""
            player("local", "spotify", "On the PC")
            compare(island.mode, "idle", "the PC's own players are off by default")
            Preferences.nectarIslandPcMedia = true
            compare(island.mode, "media")
            compare(island.primaryLabel, "On the PC")
            player("phone1", "music", "On the phone")
            compare(island.mediaSources, 2)
            compare(island.primaryLabel, "On the phone", "a phone's comes first")
            island.nextMediaSource()
            compare(island.primaryLabel, "On the PC")
            island.nextMediaSource()
            compare(island.primaryLabel, "On the phone")
            // The one picked stops: the other shows.
            island.nextMediaSource()
            MediaList.setProperty(0, "playing", false)
            compare(island.primaryLabel, "On the phone")
            Preferences.nectarIslandPcMedia = false
            MediaList.clear()
        }

        function test_it_sits_left_center_or_right() {
            const center = island.x
            Preferences.nectarIslandPosition = "left"
            verify(island.x < center)
            Preferences.nectarIslandPosition = "right"
            verify(island.x > center)
            Preferences.nectarIslandPosition = "center"
            compare(island.x, center)
        }

        function test_it_sits_at_the_top_or_bottom() {
            const topY = island.y
            compare(island.atBottom, false)
            compare(island.dropInFrom, -18)

            Preferences.nectarIslandEdge = "bottom"
            if (!island.onWayland) {
                compare(island.atBottom, true)
                compare(island.dropInFrom, 18)
                verify(island.y > topY)
                compare(island.y + island.height, Math.round(island.areaY + island.areaH - 8),
                        "8 px above the bottom of the work area")

                // With an OS work area shorter than the screen (taskbar/Dock/panel at the bottom),
                // the window bottom sits 8 px above the work area's bottom.
                const dpr = island.dpr
                AppController.workAreaForTest = {
                    x: 0,
                    y: 0,
                    width: Math.round(1920 * dpr),
                    height: Math.round(1032 * dpr)
                }
                island.workArea = AppController.workArea()
                compare(island.y + island.height, 1032 - 8, "stays above the taskbar")
                AppController.workAreaForTest = null
                island.workArea = AppController.workArea()
            } else {
                compare(island.atBottom, false, "Wayland keeps the top edge")
                compare(island.dropInFrom, -18)
                compare(island.y, topY)
            }

            Preferences.nectarIslandEdge = "top"
            compare(island.y, topY)
            compare(island.dropInFrom, -18)
        }

        function test_left_center_right_hold_at_the_bottom() {
            Preferences.nectarIslandEdge = "bottom"
            const center = island.x
            Preferences.nectarIslandPosition = "left"
            verify(island.x < center)
            Preferences.nectarIslandPosition = "right"
            verify(island.x > center)
            Preferences.nectarIslandPosition = "center"
            compare(island.x, center)
        }

        function test_changing_position_keeps_collapsed_pill_size_and_inside_input_region() {
            start("t1", "video.mp4")
            tryVerify(() => island.visible)
            compare(island.expanded, false)
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            verify(pill !== null)

            for (const where of ["center", "left", "right", "left", "center", "right", "center"]) {
                Preferences.nectarIslandPosition = where
                compare(pill.width, island.closedPill.width, where + ": width stays collapsed")
                compare(pill.height, island.closedPill.height, where + ": height stays collapsed")
                const expectedX = where === "left" ? 10
                    : (where === "right" ? island.width - pill.width - 10 : Math.round((island.width - pill.width) / 2))
                compare(pill.x, expectedX, where + ": pill x")
                verify(containsRect(island.inputRect, pill.x - 3, pill.y - 2, pill.width + 6, pill.height + 4),
                       where + ": inside input region")
            }
        }

        function test_changing_position_slides_horizontally_when_motion_is_on() {
            Preferences.nectarIslandPosition = "left"
            const leftX = island.x
            Preferences.nectarIslandPosition = "center"
            const centerX = island.x
            verify(leftX < centerX)

            Appearance.reduceMotion = false
            try {
                start("t1", "video.mp4")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)

                Preferences.nectarIslandPosition = "left"
                if (!island.onWayland) {
                    compare(island.animating, true, "restarts repaint clock during slide")
                    tryCompare(island, "x", leftX, 2000)
                }
                compare(pill.width, island.closedPill.width)
            } finally {
                Appearance.reduceMotion = true
                Preferences.nectarIslandPosition = "center"
            }
        }

        // Music playing: the bars step on their own 30 fps clock, and the
        // Island has nothing else to repaint for.
        function test_the_equalizer_runs_on_its_own_clock_while_music_plays() {
            Appearance.reduceMotion = false
            try {
                player("phone", "spotify", "Song")
                island.recomputeMedia()
                tryVerify(() => island.visible)
                tryCompare(island, "eqRunning", true)
                tryCompare(island, "animating", false, 2000, "no 16 ms repaints for the bars alone, once dropped in")
                verify(island.eqRunning)
                const t0 = island.eqTime
                tryVerify(() => island.eqTime > t0 + 60, 2000, "the bars' clock moves")
                MediaList.setProperty(0, "playing", false)
                island.recomputeMedia()
                tryCompare(island, "eqRunning", false)
                const held = island.eqTime
                wait(120)
                compare(island.eqTime, held, "paused, the clock rests")
            } finally {
                Appearance.reduceMotion = true
            }
        }

        function test_the_bars_rise_and_fall_as_they_did() {
            for (let i = 0; i < 3; i++) {
                const peak = i === 1 ? 12 : (i === 0 ? 9 : 10)
                const up = 240 + i * 80
                const down = 220 + i * 70
                compare(island.eqHeight(i, 0), 3, "bar " + i + " starts low")
                fuzzyCompare(island.eqHeight(i, up), peak, 0.001, "bar " + i + " peaks")
                fuzzyCompare(island.eqHeight(i, up / 2), (3 + peak) / 2, 0.001, "halfway up")
                fuzzyCompare(island.eqHeight(i, up + down), 3, 0.001, "and back down, round again")
                fuzzyCompare(island.eqHeight(i, 2 * (up + down) + up), peak, 0.001, "on the next round too")
            }
        }

        function test_with_reduced_motion_the_bars_keep_still() {
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            tryVerify(() => island.visible)
            compare(island.eqRunning, false)
        }

        // While the main window draws, its frames move the clock: the Island
        // doesn't repaint on its own timer as well.
        function test_the_island_leaves_repainting_to_the_main_window_while_it_draws() {
            Appearance.reduceMotion = false
            island.mainWindow = fakeMain
            try {
                start("t1", "video.mp4")
                tryVerify(() => island.visible)
                if (island.onWayland)
                    return
                Preferences.nectarIslandPosition = "left"
                verify(island.animating, "sliding over")
                island.repaintDue()
                compare(island.repaintDue(), true, "the main window drew nothing: the Island repaints")
                fakeMain.frameSwapped()
                compare(island.repaintDue(), false, "the main window drew: its frame moved the clock")
                compare(island.repaintDue(), true, "and once it stops, the Island repaints again")
                island.mainWindow = null
                compare(island.repaintDue(), true, "with the main window closed, it repaints on its own")
            } finally {
                island.mainWindow = null
                Preferences.nectarIslandPosition = "center"
                // The next test starts from a pill at rest.
                tryCompare(island, "animating", false, 2000)
                Appearance.reduceMotion = true
            }
        }

        function test_a_notification_says_which_app_it_is_from() {
            postAlert("Signal", "Sam", 1, 1)
            compare(island.mode, "notification")
            compare(island.primaryLabel, "Sam")
            compare(island.secondaryLabel, "Signal")
            postAlert("Signal", "Sam", 3, 3)
            compare(island.secondaryLabel, "Signal · 3 notifications")
            NotificationList.alertCount = 0
            NotificationList.count = 0
            NotificationList.latestApp = ""
            NotificationList.latestTitle = ""
            compare(island.mode, "idle")
        }

        function contains(r, x, y) {
            return x >= r.x && y >= r.y && x <= r.x + r.width && y <= r.y + r.height
        }

        function containsRect(outer, x, y, w, h) {
            return contains(outer, x, y) && contains(outer, x + w, y + h)
        }

        // Only the pill takes clicks (#840): the clear room around it, kept
        // for the open pill, lets them through.
        function test_only_the_closed_pill_takes_clicks() {
            for (const where of ["left", "center", "right"]) {
                const r = island.pillInputRect(where, 400, 104, false)
                const left = where === "left" ? 10 : (where === "right" ? 50 : 30)
                verify(containsRect(r, left - 3, 0, 346, 45), where + ": the pill and its halo")
                verify(r.height <= 48, where + ": not the open pill's height")
                verify(r.width <= 352, where + ": not the open pill's width")
                verify(!contains(r, 200, 60), where + ": under the pill")
                verify(!contains(r, where === "left" ? 395 : 5, 20), where + ": beside the pill")
            }
        }

        function test_the_open_pill_takes_clicks_with_room_for_its_bounce() {
            for (const where of ["left", "center", "right"]) {
                const r = island.pillInputRect(where, 400, 104, true)
                verify(containsRect(r, 4, 0, 392, 96), where + ": the open pill, halo and bounce")
                verify(r.x >= 0 && r.y >= 0 && r.x + r.width <= 400 && r.y + r.height <= 104,
                       where + ": inside the window")
            }
        }

        function test_at_the_bottom_only_the_pill_takes_clicks() {
            for (const where of ["left", "center", "right"]) {
                const r = island.pillInputRect(where, 400, 104, false, true)
                const left = where === "left" ? 10 : (where === "right" ? 50 : 30)
                verify(containsRect(r, left - 3, 59, 346, 45), where + ": the closed pill and its halo at the bottom")
                verify(r.height <= 48, where + ": not the open pill's height")
                verify(r.width <= 352, where + ": not the open pill's width")
                verify(!contains(r, 200, 20), where + ": clear room above the pill")
                verify(!contains(r, where === "left" ? 395 : 5, 82), where + ": beside the pill")
            }
        }

        function test_at_the_bottom_the_open_pill_grows_up() {
            for (const where of ["left", "center", "right"]) {
                const r = island.pillInputRect(where, 400, 104, true, true)
                verify(containsRect(r, 4, 104 - 96, 392, 96), where + ": the open pill, halo and upward bounce")
                verify(r.x >= 0 && r.y >= 0 && r.x + r.width <= 400 && r.y + r.height <= 104,
                       where + ": inside the window")
            }
        }

        function test_at_the_bottom_the_pill_grows_upward_and_keeps_size_when_switching_edges() {
            start("t1", "video.mp4")
            tryVerify(() => island.visible)
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            verify(pill !== null)
            compare(pill.y, 2)
            compare(pill.height, island.closedPill.height)

            Preferences.nectarIslandEdge = "bottom"
            if (!island.onWayland) {
                compare(pill.width, island.closedPill.width, "width stays collapsed")
                compare(pill.height, island.closedPill.height, "height stays collapsed")
                compare(pill.y, island.height - pill.height - 2, "sits at the window's bottom")
                const bottomEdge = pill.y + pill.height
                verify(containsRect(island.inputRect, pill.x - 3, pill.y - 2, pill.width + 6, pill.height + 4),
                       "closed bottom pill inside input region")
                compare(island.pillCut.y, pill.y, "Windows pill cut follows bottom pill")

                ring(true)
                try {
                    compare(pill.height, island.openPill.height)
                    compare(pill.y + pill.height, bottomEdge, "bottom edge stays put while growing upward")
                    compare(pill.y, island.height - island.openPill.height - 2)
                    verify(containsRect(island.inputRect, pill.x - 3, pill.y - 2, pill.width + 6, pill.height + 4),
                           "open bottom pill inside input region")
                } finally {
                    ring(false)
                }
            }

            Preferences.nectarIslandEdge = "top"
            compare(pill.height, island.closedPill.height)
            compare(pill.y, 2)
        }

        function regionOf(win) {
            for (let i = 0; i < win.data.length; ++i) {
                const o = win.data[i]
                if (o && o.window === win && o.rect !== undefined && o.radius !== undefined)
                    return o
            }
            return null
        }

        // On Windows the window is cut tight to the pill (no clear halo band
        // around it), so a PC that draws clear pixels black shows no ring.
        // The pill itself is solid there, so its own smooth edge is the
        // Island's edge (#1349).
        function test_the_window_is_cut_to_the_pill_on_windows() {
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            const halo = root.findByObjectName(island.contentItem, "islandHalo")
            const region = regionOf(island)
            verify(region, "the InputRegion")
            verify(halo !== null)
            verify(root.findByObjectName(island.contentItem, "islandBack") === null,
                   "no square backing behind the pill to show past its round ends")
            for (const open of [false, true]) {
                ring(open)
                const cut = island.pillCut
                compare(cut.x, pill.x)
                compare(cut.y, pill.y)
                compare(cut.width, pill.width)
                compare(cut.height, pill.height)
                if (Qt.platform.os === "windows") {
                    compare(region.rect, cut, "follows the pill, open: " + open)
                    compare(region.radius, cut.height / 2, "a pill's round ends")
                    verify(!halo.visible, "outer clear halo is hidden on Windows")
                    compare(pill.color.a, 1, "the pill is solid where the window is cut to it")
                } else {
                    compare(region.rect, island.inputRect)
                    compare(region.radius, 0)
                    if (open)
                        verify(halo.visible)
                }
            }
            ring(false)
        }

        function ring(on) {
            PhoneCall.active = on
            PhoneCall.ringing = on
        }

        function test_clicks_follow_the_pill_open_and_closed() {
            Appearance.reduceMotion = false
            try {
                compare(island.inputOpen, false)
                compare(island.inputRect, island.pillInputRect("center", 400, 104, false))
                ring(true)
                compare(island.expanded, true)
                compare(island.inputOpen, true, "takes the open pill's room as it starts to grow")
                compare(island.inputRect, island.pillInputRect("center", 400, 104, true))
                ring(false)
                compare(island.expanded, false)
                compare(island.inputOpen, true, "keeps it while the pill shrinks")
                tryCompare(island, "inputOpen", false, 2000)
                compare(island.inputRect, island.pillInputRect("center", 400, 104, false))
            } finally {
                ring(false)
                Appearance.reduceMotion = true
            }
        }

        // Island size (#785): the window and where it takes clicks are the
        // design-size ones times the size, rounded out, so the click-through
        // around the pill (#840) stays exact.
        function test_island_size_scales_the_window_and_where_it_takes_clicks() {
            for (const size of [85, 125]) {
                Preferences.nectarIslandSize = size
                const s = size / 100
                fuzzyCompare(island.islandScale, s, 0.0001)
                compare(island.width, Math.round(400 * s), size + ": width")
                compare(island.height, Math.round(104 * s), size + ": height")
                for (const where of ["left", "center", "right"]) {
                    Preferences.nectarIslandPosition = where
                    for (const open of [false, true]) {
                        const base = island.pillInputRect(where, 400, 104, open)
                        const r = island.toWindow(base)
                        const tag = size + " " + where + (open ? " open" : " closed")
                        compare(r.x, Math.floor(base.x * s), tag + ": x")
                        compare(r.y, Math.floor(base.y * s), tag + ": y")
                        compare(r.x + r.width, Math.min(island.width, Math.ceil((base.x + base.width) * s)), tag + ": right")
                        compare(r.y + r.height, Math.min(island.height, Math.ceil((base.y + base.height) * s)), tag + ": bottom")
                        verify(r.x >= 0 && r.y >= 0 && r.x + r.width <= island.width && r.y + r.height <= island.height,
                               tag + ": inside the window")
                    }
                    compare(island.inputRect, island.toWindow(island.pillInputRect(where, 400, 104, false)),
                            size + " " + where + ": the closed pill at rest")
                }
                Preferences.nectarIslandPosition = "right"
                compare(island.x, island.areaX + island.areaW - island.width - 6, size + ": still hugs the right edge")
                Preferences.nectarIslandPosition = "left"
                compare(island.x, island.areaX + 6, size + ": still hugs the left edge")
            }
            Preferences.nectarIslandSize = 100
            Preferences.nectarIslandPosition = "center"
            compare(island.width, 400)
            compare(island.height, 104)
            compare(island.inputRect, island.pillInputRect("center", 400, 104, false), "unchanged at Normal")
        }

        function test_a_larger_island_keeps_the_pill_inside_its_click_area_and_cut() {
            start("t1", "video.mp4")
            tryVerify(() => island.visible)
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            verify(pill !== null)
            for (const size of [85, 125]) {
                Preferences.nectarIslandSize = size
                for (const where of ["left", "center", "right"]) {
                    Preferences.nectarIslandPosition = where
                    const tl = pill.mapToItem(island.contentItem, 0, 0)
                    const br = pill.mapToItem(island.contentItem, pill.width, pill.height)
                    const tag = size + " " + where
                    fuzzyCompare(br.x - tl.x, pill.width * size / 100, 0.01, tag + ": the pill is scaled")
                    verify(containsRect(island.inputRect, tl.x, tl.y, br.x - tl.x, br.y - tl.y), tag + ": takes clicks")
                    // Exactly the scaled pill, not rounded out to whole
                    // pixels: the cut leaves room for its smooth edge in the
                    // screen's own pixels (#1349).
                    const cut = island.pillCut
                    fuzzyCompare(cut.x, tl.x, 0.001, tag + ": cut at the pill's left")
                    fuzzyCompare(cut.y, tl.y, 0.001, tag + ": cut at the pill's top")
                    fuzzyCompare(cut.width, br.x - tl.x, 0.001, tag + ": cut to the pill's width")
                    fuzzyCompare(cut.height, br.y - tl.y, 0.001, tag + ": cut to the pill's height")
                }
            }
        }

        function test_island_text_keeps_its_size_and_draws_crisp_when_scaled() {
            compare(island.fixedText, true, "Text size leaves the Island alone")
            compare(island.textRenderType, Theme.textRenderType, "drawn like the rest at Normal")
            Preferences.nectarIslandSize = 125
            compare(island.textRenderType, Text.CurveRendering, "curves stay crisp under the scale")
            Preferences.nectarIslandSize = 85
            compare(island.textRenderType, Text.CurveRendering)
        }

        function test_with_less_motion_clicks_follow_the_pill_at_once() {
            try {
                ring(true)
                compare(island.inputOpen, true)
                ring(false)
                compare(island.inputOpen, false, "the pill doesn't animate, so nothing to wait for")
            } finally {
                ring(false)
            }
        }

        // A window under it (#949): the tests stand in for Windows saying so.
        function underAWindow() {
            AppController.islandAwareForTest = true
            AppController.islandCoverForTest = 1
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            tryVerify(() => island.visible)
            tryCompare(island, "cover", 1)
        }

        function passesClicks() {
            return (island.flags & Qt.WindowTransparentForInput) !== 0
        }

        function test_with_a_window_under_it_it_goes_small_and_lets_clicks_through() {
            underAWindow()
            verify(island.small)
            verify(passesClicks(), "the window's buttons under it still take clicks")
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            compare(pill.width, island.smallPill.width)
            compare(pill.height, island.smallPill.height)
            AppController.islandCoverForTest = 0
            tryCompare(island, "small", false)
            verify(!passesClicks(), "with nothing under it, it takes clicks again")
            compare(pill.width, island.closedPill.width)
        }

        function test_resting_the_pointer_on_it_makes_it_whole_until_the_pointer_leaves() {
            underAWindow()
            AppController.pointerInsideForTest = true
            tryCompare(island, "claimed", true, 2000)
            verify(!island.small)
            verify(!passesClicks(), "claimed, it takes clicks")
            AppController.pointerInsideForTest = false
            tryCompare(island, "claimed", false, 2000)
            verify(island.small)
            verify(passesClicks())
        }

        function test_a_quick_pass_over_it_doesnt_claim_it() {
            underAWindow()
            AppController.pointerInsideForTest = true
            wait(150)
            AppController.pointerInsideForTest = false
            wait(500)
            verify(!island.claimed, "passing over it on the way to the window's buttons")
            verify(passesClicks())
        }

        function test_a_new_song_shows_it_whole_for_a_moment_still_letting_clicks_through() {
            underAWindow()
            island.peekMs = 300
            verify(island.small)
            MediaList.setProperty(0, "title", "Next Song")
            island.recomputeMedia()
            compare(island.peeking, true)
            verify(!island.small)
            verify(passesClicks(), "showing, not in the way")
            tryCompare(island, "small", true, 2000)
        }

        function test_a_ringing_call_always_shows_whole_and_takes_clicks() {
            underAWindow()
            ring(true)
            try {
                verify(!island.small)
                verify(island.expanded)
                verify(!passesClicks(), "Answer and Hang up must work")
            } finally {
                ring(false)
            }
        }

        function test_a_full_screen_app_hides_it_but_not_a_call() {
            underAWindow()
            AppController.islandCoverForTest = 2
            tryCompare(island, "visible", false)
            ring(true)
            try {
                tryCompare(island, "visible", true)
            } finally {
                ring(false)
            }
            AppController.islandCoverForTest = 0
            tryCompare(island, "visible", true)
        }

        // Shown even for a moment, it sends a full-screen game to the taskbar (#1861).
        function test_with_a_full_screen_app_in_front_something_new_never_shows_it() {
            AppController.islandAwareForTest = true
            AppController.islandCoverForTest = 2
            let shown = 0
            const count = () => { if (island.visible) shown++ }
            island.visibleChanged.connect(count)
            try {
                for (const show of ["activity", "brief"]) {
                    Preferences.nectarIslandShow = show
                    const looks = AppController.lookUnderIslandCalls
                    player("phone", "spotify", "Song")
                    island.recomputeMedia()
                    tryVerify(() => AppController.lookUnderIslandCalls > looks + 1, 2000, show)
                    compare(shown, 0, show)
                    MediaList.clear()
                    island.recomputeMedia()
                    tryCompare(island, "coverKnown", false)
                }
                Preferences.nectarIslandShow = "activity"
                AppController.islandCoverForTest = 0
                player("phone", "spotify", "Song")
                island.recomputeMedia()
                tryCompare(island, "visible", true)
            } finally {
                island.visibleChanged.disconnect(count)
            }
        }

        function test_it_comes_back_after_the_compositor_closed_it_with_its_monitor() {
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            tryCompare(island, "visible", true)
            island.layerShellActive = true
            island.comeBackMs = 100
            island.close()
            compare(island.dismissed, true)
            compare(island.visible, false)
            compare(island.comeBackMs, 200, "later the next time")
            tryCompare(island, "visible", true)
            compare(island.dismissed, false)

            AppController.quitting = true
            island.close()
            compare(island.dismissed, false, "quitting closes it for good")
            AppController.quitting = false
            island.layerShellActive = false
            island.comeBackMs = 1000
            island.show()
        }

        function test_turned_off_or_unsupported_it_stays_as_it_was() {
            underAWindow()
            Preferences.nectarIslandStepAside = false
            tryCompare(island, "small", false)
            verify(!passesClicks())
            Preferences.nectarIslandStepAside = true
            tryCompare(island, "small", true)
            AppController.islandAwareForTest = false
            tryCompare(island, "small", false)
            compare(island.cover, 0, "nothing asks what's under it")
        }

        function test_keep_out_of_the_way_checks_the_bottom_pill_area_when_at_the_bottom() {
            Preferences.nectarIslandEdge = "bottom"
            underAWindow()
            if (!island.onWayland) {
                const expected = island.onScreen(island.pillInputRect("center", island.width, island.height, false, true))
                compare(AppController.lastIslandCoverArea, expected, "asks about the bottom pill's screen rect")
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                compare(pill.y, island.height - island.smallPill.height - 2, "small pill stays at the bottom")
            }
        }

        function test_the_banner_goes_away() {
            setStatus(start("a", "holiday.mp4"), "failed")
            tryCompare(island, "mode", "idle", 5000)
            compare(island.transferFailed, false)
        }

        function test_dismiss_button_hides_media_without_pausing_and_keeps_hidden_across_short_pause() {
            player("phone1", "spotify", "First Song")
            try {
                compare(island.mode, "media")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseMove(pill, 2, 2)
                mouseMove(pill, pill.width / 2, pill.height / 2)
                tryCompare(island, "expanded", true, 1500)

                const dismissBtn = root.findByObjectName(island.contentItem, "mediaDismissButton")
                tryVerify(() => dismissBtn !== null && dismissBtn.visible && dismissBtn.width > 0)
                waitForRendering(dismissBtn, 500)
                mouseClick(dismissBtn)

                compare(island.mode, "idle")
                compare(MediaList.lastCommands.length, 0, "dismissing does not pause playback")
                compare(activateSpy.count, 0, "clicking dismiss does not open NectarLink")

                // Another track from the same session stays hidden while playback continues.
                MediaList.setProperty(0, "title", "Next Song")
                compare(island.mode, "idle")

                // A brief pause and resume keeps that session hidden.
                MediaList.setProperty(0, "playing", false)
                wait(50)
                compare(island.mode, "idle")
                MediaList.setProperty(0, "playing", true)
                compare(island.mode, "idle")
            } finally {
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_dismissed_media_returns_after_paused_window_expires_or_session_leaves() {
            island.pausedKeepMs = 80
            player("phone1", "spotify", "First Song")
            island.dismissMedia()
            compare(island.mode, "idle")

            // After pausing past the Island's paused window, playing again brings it back.
            MediaList.setProperty(0, "playing", false)
            wait(140)
            compare(island.mode, "idle", "stays hidden while still paused")
            MediaList.setProperty(0, "playing", true)
            compare(island.mode, "media")
            compare(island.primaryLabel, "First Song")

            // Leaving MediaList clears the dismiss too.
            island.dismissMedia()
            compare(island.mode, "idle")
            MediaList.remove(0)
            player("phone1", "spotify", "Back Again")
            compare(island.mode, "media")
            compare(island.primaryLabel, "Back Again")
        }

        function test_middle_click_dismisses_media_and_a_different_player_brings_island_back() {
            player("phone1", "spotify", "Phone Song")
            try {
                compare(island.mode, "media")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseClick(pill, pill.width / 2, pill.height / 2, Qt.MiddleButton)

                compare(island.mode, "idle")
                compare(MediaList.lastCommands.length, 0)
                compare(activateSpy.count, 0)

                // A different player starting shows right away.
                Preferences.nectarIslandPcMedia = true
                player("local", "chrome", "Browser Video")
                compare(island.mode, "media")
                compare(island.primaryLabel, "Browser Video")
                compare(island.mediaSources, 1)
            } finally {
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_right_click_opens_the_menu_where_it_was_clicked() {
            player("phone1", "spotify", "Phone Song")
            try {
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                verify(!island.contextMenuWindow.opened)
                mouseClick(pill, pill.width / 2, pill.height / 2, Qt.RightButton)
                verify(island.contextMenuWindow.opened, "the menu opens")
                const at = pill.mapToItem(island.contentItem, pill.width / 2, pill.height / 2)
                compare(island.contextMenuWindow.anchorScene.x, Math.round(at.x))
                compare(island.contextMenuWindow.anchorScene.y, Math.round(at.y))
                compare(island.mode, "media", "it doesn't dismiss the media")
                compare(activateSpy.count, 0, "nor open the app")
            } finally {
                island.contextMenuWindow.close()
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_dismissing_paused_media_hides_it_through_short_pause_until_window_runs_out() {
            island.pausedKeepMs = 80
            player("phone1", "spotify", "Paused Song")
            compare(island.mode, "media")
            MediaList.setProperty(0, "playing", false)
            compare(island.mode, "media", "paused track stays on the Island briefly")

            island.dismissMedia()
            compare(island.mode, "idle")
            MediaList.setProperty(0, "title", "Updated Title")
            MediaList.setProperty(0, "playing", true)
            compare(island.mode, "idle", "resuming right away keeps it hidden")

            MediaList.setProperty(0, "playing", false)
            wait(140)
            MediaList.setProperty(0, "playing", true)
            compare(island.mode, "media")
            compare(island.primaryLabel, "Updated Title")
        }

        function test_calls_transfers_and_notifications_still_show_while_media_is_dismissed() {
            player("phone1", "spotify", "Playing Song")
            island.dismissMedia()
            compare(island.mode, "idle")

            const t = start("t1", "photo.jpg")
            compare(island.mode, "transfer")
            tryVerify(() => island.visible)
            waitForRendering(island.contentItem, 500)
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            verify(pill !== null)
            mouseClick(pill, pill.width / 2, pill.height / 2, Qt.MiddleButton)
            compare(island.mode, "transfer", "middle-click only dismisses media")
            setStatus(t, "cancelled")
            compare(island.mode, "idle")

            ring(true)
            compare(island.mode, "call")
            mouseClick(pill, pill.width / 2, pill.height / 2, Qt.MiddleButton)
            compare(island.mode, "call")
            ring(false)
            compare(island.mode, "idle")

            postAlert("Signal", "Sam", 1, 1)
            compare(island.mode, "notification")
            NotificationList.alertCount = 0
            NotificationList.count = 0
            compare(island.mode, "idle")
        }

        // Relative luminance, for WCAG contrast.
        function luminance(c) {
            const ch = (v) => v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
            return 0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        }

        // A light app keeps the dark pill's accent readable: the dark
        // variant's, not the deep light one.
        function test_accent_shows_on_the_dark_pill_in_light_mode() {
            verify(!Theme.dark)
            Preferences.nectarIslandLook = "dark"
            verify(!island.light)
            compare(island.accent, Theme.primaryOnDark)
            compare(island.accentContent, Theme.primaryContentOnDark)
            const pill = luminance(Qt.rgba(0.05, 0.055, 0.075, 1))
            const contrast = (luminance(island.accent) + 0.05) / (pill + 0.05)
            verify(contrast >= 3, "accent on the pill: " + contrast.toFixed(2) + ":1")

            Preferences.nectarIslandLook = "theme"
            verify(island.light)
            compare(island.accent, Theme.primary)
            compare(island.accentContent, Theme.primaryContent)
            Preferences.nectarIslandLook = "dark"
        }

        function test_transfer_close_button_menu_hide_keeps_transfer_running_and_shows_new_transfer() {
            const row1 = start("t1", "video.mp4")
            try {
                compare(island.mode, "transfer")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseMove(pill, 2, 2)
                mouseMove(pill, pill.width / 2, pill.height / 2)
                tryCompare(island, "expanded", true, 1500)

                const closeBtn = root.findByObjectName(island.contentItem, "transferCloseButton")
                tryVerify(() => closeBtn !== null && closeBtn.visible && closeBtn.width > 0)
                waitForRendering(closeBtn, 500)

                // Dismissing the menu leaves both the transfer and the pill alone.
                AppController.islandTransferMenuAction = ""
                mouseClick(closeBtn)
                verify(AppController.islandTransferMenuAt !== null, "menu opens at the button")
                const at = closeBtn.mapToItem(island.contentItem, closeBtn.width / 2, closeBtn.height / 2)
                compare(AppController.islandTransferMenuAt.x, Math.round(at.x))
                compare(AppController.islandTransferMenuAt.y, Math.round(at.y))
                compare(island.mode, "transfer")
                compare(TransferList.cancelledIds.length, 0)
                compare(activateSpy.count, 0)

                // Choosing Hide hides the transfer from the Island without cancelling it.
                AppController.islandTransferMenuAction = "hide"
                mouseClick(closeBtn)
                compare(island.mode, "idle")
                compare(TransferList.cancelledIds.length, 0)
                compare(activateSpy.count, 0)

                // Media still shows while the transfer is hidden.
                player("phone1", "spotify", "Playing Song")
                compare(island.mode, "media")
                MediaList.clear()
                compare(island.mode, "idle")

                // Another transfer starting shows right away.
                const row2 = start("t2", "notes.pdf")
                compare(island.mode, "transfer")
                compare(island.primaryLabel, "notes.pdf")

                // Finishing the hidden transfer doesn't disturb the second or pop a banner.
                setStatus(row1, "done")
                compare(island.mode, "transfer")
                compare(island.primaryLabel, "notes.pdf")

                island.dismissTransfer("t2")
                compare(island.mode, "idle")
                setStatus(row2, "done")
                compare(island.mode, "idle", "no banner for a hidden transfer")
            } finally {
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_transfer_close_button_menu_cancel_cancels_the_active_transfer() {
            start("t1", "archive.zip")
            try {
                compare(island.mode, "transfer")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseMove(pill, 2, 2)
                mouseMove(pill, pill.width / 2, pill.height / 2)
                tryCompare(island, "expanded", true, 1500)

                const closeBtn = root.findByObjectName(island.contentItem, "transferCloseButton")
                tryVerify(() => closeBtn !== null && closeBtn.visible && closeBtn.width > 0)
                waitForRendering(closeBtn, 500)

                AppController.islandTransferMenuAction = "cancel"
                mouseClick(closeBtn)
                compare(TransferList.cancelledIds, ["t1"])
                compare(activateSpy.count, 0)
            } finally {
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_expanding_and_collapsing_never_leaves_the_pill_blank() {
            start("t1", "package.apk")
            tryVerify(() => island.visible)
            const compact = root.findByObjectName(island.contentItem, "compactView")
            const expanded = root.findByObjectName(island.contentItem, "expandedView")
            verify(compact !== null && expanded !== null)

            // Under Reduced motion, switching views snaps with no blank frame.
            compare(Appearance.reduceMotion, true)
            ring(true)
            compare(expanded.visible, true)
            compare(expanded.opacity, 1)
            compare(compact.visible, false)
            compare(compact.opacity, 0)
            ring(false)
            compare(compact.visible, true)
            compare(compact.opacity, 1)
            compare(expanded.visible, false)
            compare(expanded.opacity, 0)

            // With motion on, the outgoing view stays visible while fading out.
            Appearance.reduceMotion = false
            try {
                waitForRendering(island.contentItem, 500)
                ring(true)
                verify(compact.visible, "compact view stays visible while fading out")
                verify(compact.opacity + expanded.opacity > 0.5, "expanding never drops both views at once")
                compare(island.animating, true)
                tryCompare(expanded, "opacity", 1, 2000)
                tryCompare(compact, "visible", false, 2000)

                ring(false)
                verify(expanded.visible, "expanded view stays visible while fading out")
                verify(compact.opacity + expanded.opacity > 0.5, "collapsing never drops both views at once")
                compare(island.animating, true)
                tryCompare(compact, "opacity", 1, 2000)
                tryCompare(expanded, "visible", false, 2000)
            } finally {
                Appearance.reduceMotion = true
                ring(false)
                // The part that takes clicks shrinks a moment after the pill;
                // the next test starts from the closed pill.
                tryCompare(island, "inputOpen", false, 2000)
            }
        }

        function test_step_aside_small_change_restarts_repaint_clock_when_motion_is_on() {
            Appearance.reduceMotion = false
            try {
                AppController.islandAwareForTest = true
                AppController.islandCoverForTest = 0
                start("t1", "a.zip")
                tryVerify(() => island.visible)
                island.peeking = false
                tryCompare(island, "animating", false, 2000)

                AppController.islandCoverForTest = 1
                island.lookAround()
                // The answer comes back from the worker thread a moment later.
                tryCompare(island, "cover", 1)
                compare(island.small, true)
                compare(island.animating, true, "shrinking to small restarts repaint clock")

                tryCompare(island, "animating", false, 2000)
                AppController.islandCoverForTest = 0
                island.lookAround()
                tryCompare(island, "cover", 0)
                compare(island.small, false)
                compare(island.animating, true, "expanding from small restarts repaint clock")
            } finally {
                Appearance.reduceMotion = true
            }
        }

        function test_hovering_a_notification_holds_it_until_the_pointer_leaves() {
            island.notificationToastMs = 80
            island.toastLeaveMs = 60
            postAlert("WhatsApp", "Alice", 1, 1)
            try {
                compare(island.mode, "notification")
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseMove(pill, 2, 2)
                mouseMove(pill, pill.width / 2, pill.height / 2)
                tryCompare(island, "expanded", true, 1500)

                tryCompare(island, "notificationToastExpired", true, 1500)
                compare(island.mode, "notification", "notification stays while hovered")

                // Leaving hover dismisses it cleanly after the short leave grace.
                mouseMove(island.contentItem, 0, 0)
                tryCompare(island, "mode", "idle", 1500)
            } finally {
                mouseMove(island.contentItem, 0, 0)
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_hovering_a_finished_transfer_holds_it_until_the_pointer_leaves() {
            island.transferDoneMs = 80
            island.toastLeaveMs = 60
            const row = start("t1", "report.pdf")
            try {
                setStatus(row, "done")
                compare(island.mode, "transfer")
                verify(island.transferJustFinished)
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                mouseMove(pill, 2, 2)
                mouseMove(pill, pill.width / 2, pill.height / 2)
                tryCompare(island, "expanded", true, 1500)

                tryCompare(island, "transferDoneExpired", true, 1500)
                compare(island.mode, "transfer", "finished transfer banner stays while hovered")

                mouseMove(island.contentItem, 0, 0)
                tryCompare(island, "mode", "idle", 1500)
                verify(!island.transferJustFinished)
            } finally {
                mouseMove(island.contentItem, 0, 0)
            }
        }

        function test_a_second_notification_re_peeks_under_step_aside() {
            AppController.islandAwareForTest = true
            AppController.islandCoverForTest = 1
            island.peekMs = 80
            island.notificationToastMs = 4000
            postAlert("WhatsApp", "First", 1, 1)
            try {
                tryCompare(island, "cover", 1)
                island.peek()
                compare(island.peeking, true)
                tryCompare(island, "small", true, 1000)

                // Second notification arrives while the first toast is still active: peeks again.
                postAlert("WhatsApp", "Second", 2, 2)
                compare(island.peeking, true, "second notification peeks again")
                verify(!island.small)
            } finally {
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_rtl_marquee_starts_at_the_right_edge() {
            island.LayoutMirroring.enabled = true
            Appearance.reduceMotion = false
            try {
                player("phone", "spotify", "Song ".repeat(30))
                island.recomputeMedia()
                const title = root.findByObjectName(island.contentItem, "compactTitleTxt")
                tryVerify(() => title.parent.shouldMarquee && title.parent.width > 0)
                fuzzyCompare(title.x + title.width, title.parent.width, 1)
                tryVerify(() => title.x + title.width > title.parent.width + 1, 4000)
            } finally {
                island.LayoutMirroring.enabled = Qt.application.layoutDirection === Qt.RightToLeft
                Appearance.reduceMotion = true
            }
        }

        // At rest it names the phone and its battery, not itself, and an
        // answered call has the plain hairline: green is for the ring.
        function test_the_ring_is_green_only_while_the_phone_rings() {
            ring(true)
            verify(island.callRings)
            PhoneCall.ringing = false
            verify(!island.callRings, "answered")
            ring(false)
        }

        function test_small_pill_uses_a_concentric_icon_and_shows_a_label_when_it_fits() {
            underAWindow()
            verify(island.small)
            waitForRendering(island.contentItem, 500)

            const pill = root.findByObjectName(island.contentItem, "islandPill")
            const slot = root.findByObjectName(island.contentItem, "compactLeftSlot")
            const titleClip = root.findByObjectName(island.contentItem, "compactTitleClip")
            const titleTxt = root.findByObjectName(island.contentItem, "compactTitleTxt")
            verify(pill !== null && slot !== null && titleClip !== null && titleTxt !== null)

            // 22x22 icon centered with 4 px padding on left/top/bottom inside the 30 px pill.
            compare(slot.width, 22)
            compare(slot.height, 22)
            const slotPos = slot.mapToItem(pill, 0, 0)
            compare(slotPos.x, 4)
            compare(slotPos.y, 4)

            // Media shows its short song title calmly in the middle instead of blank space.
            verify(titleClip.visible && titleClip.width >= 24)
            compare(titleTxt.text, "Song")
            verify(!titleClip.shouldMarquee, "no marquee in small pill")

            // Notification shows its title in the small pill too.
            MediaList.clear()
            island.recomputeMedia()
            island.peekMs = 50
            island.notificationToastMs = 15000
            postAlert("WhatsApp", "Alice", 1, 1)
            try {
                compare(island.mode, "notification")
                tryCompare(island, "small", true, 2000)
                tryVerify(() => island.visible && titleClip.visible && titleClip.width >= 24, 2000)
                compare(titleTxt.text, "Alice")
            } finally {
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_live_updates_do_not_flash_blank_or_stale_notification_toasts() {
            island.notificationToastMs = 60
            // A Live Update increases total feed count without bumping alertCount or alertRevision.
            NotificationList.count = 1
            compare(island.mode, "idle", "live update alone never flashes a blank notification toast")

            // A real regular notification arrives while the Live Update is in the feed.
            postAlert("WhatsApp", "Alice", 1, 2)
            try {
                compare(island.mode, "notification")
                compare(island.primaryLabel, "Alice")
                compare(island.secondaryLabel, "WhatsApp", "live updates are not counted in the badge")
                tryCompare(island, "mode", "idle", 1500)

                // Another Live Update arrives later: must not re-flash the older WhatsApp alert.
                NotificationList.count = 3
                compare(island.mode, "idle", "live update never re-flashes an older regular notification")
            } finally {
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_same_key_notification_update_wakes_and_re_peeks_the_island() {
            island.notificationToastMs = 60
            postAlert("WhatsApp", "Alice", 1, 1)
            try {
                compare(island.mode, "notification")
                tryCompare(island, "mode", "idle", 1500)

                // A follow-up message updates the same key: counts stay 1, alertRevision bumps.
                island.notificationToastMs = 4000
                postAlert("WhatsApp", "Alice · Second message", 1, 1)
                compare(island.mode, "notification", "same-key update wakes the Island when count stays 1")
                compare(island.primaryLabel, "Alice · Second message")
                compare(island.secondaryLabel, "WhatsApp")

                // Under step-aside, another same-key update re-peeks the shrunk pill.
                AppController.islandAwareForTest = true
                AppController.islandCoverForTest = 1
                island.peekMs = 80
                tryCompare(island, "cover", 1)
                island.peek()
                tryCompare(island, "small", true, 1000)

                postAlert("WhatsApp", "Alice · Third message", 1, 1)
                compare(island.peeking, true, "same-key update re-peeks under step-aside")
                verify(!island.small)
                compare(island.primaryLabel, "Alice · Third message")
            } finally {
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        // The one that alerted goes at once (its conversation is open, or was read on the
        // phone) while an older one stays: the older one never comes up as if it were new (#1917).
        function test_an_older_notification_never_takes_the_place_of_the_one_that_alerted() {
            island.notificationToastMs = 15000
            postAlert("Photos", "An old one", 1, 1)
            try {
                NotificationList.latestKey = ""
                compare(island.mode, "idle")

                // Came and went before the Island heard of it.
                NotificationList.latestApp = ""
                NotificationList.latestTitle = ""
                NotificationList.latestDevice = ""
                NotificationList.alertRevision += 1
                compare(island.mode, "idle", "nothing to show for it")

                // Two right after each other: the second, then nothing when it goes.
                postAlert("WhatsApp", "Alice", 2, 2)
                postAlert("SMS", "Bob", 3, 3)
                compare(island.mode, "notification")
                compare(island.primaryLabel, "Bob")
                island.runMenuAction("notification:dismiss")
                compare(NotificationList.dismissCalls.length, 1)
                compare(NotificationList.dismissCalls[0].key, "SMS", "what the button does is about the one shown")
                postAlert("SMS", "Bob", 3, 3)
                NotificationList.latestKey = ""
                NotificationList.alertCount = 2
                compare(island.mode, "idle")

                // One that may show again later doesn't bring the toast back.
                NotificationList.latestKey = "SMS"
                compare(island.mode, "idle")
            } finally {
                NotificationList.latestKey = ""
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_dismissing_the_last_regular_notification_clears_the_toast_while_a_live_update_remains() {
            NotificationList.count = 1
            postAlert("WhatsApp", "Alice", 1, 2)
            try {
                compare(island.mode, "notification")
                NotificationList.latestApp = ""
                NotificationList.latestTitle = ""
                NotificationList.alertCount = 0
                NotificationList.count = 1
                compare(island.mode, "idle", "dismissing the last regular alert clears Island even with a live update left")
            } finally {
                NotificationList.alertCount = 0
                NotificationList.count = 0
            }
        }

        function test_layer_shell_enables_bottom_edge_and_clears_kept_for_minutes() {
            const callsBefore = ClipboardOverlays.styleShelfWindowCalls
            island.keptForMinutes = true
            island.layerShellActive = true
            try {
                compare(island.keptForMinutes, false, "layer-shell does not linger invisibly")
                compare(island.title, qsTr("Nectar Island"), "layer-shell omits GNOME PiP title suffix")

                Preferences.nectarIslandEdge = "bottom"
                compare(island.atBottom, true, "layer-shell honors bottom edge even on Wayland")
                verify(ClipboardOverlays.styleShelfWindowCalls > callsBefore, "re-syncs layer-shell anchors on edge change")

                const afterEdge = ClipboardOverlays.styleShelfWindowCalls
                Preferences.nectarIslandPosition = "right"
                verify(ClipboardOverlays.styleShelfWindowCalls > afterEdge, "re-syncs layer-shell anchors on position change")
            } finally {
                island.layerShellActive = false
                Preferences.nectarIslandEdge = "top"
                Preferences.nectarIslandPosition = "center"
            }
        }
        // #1310: when it shows. "Always" waits with the phone's name and takes
        // clicks; back on "while something's on" it goes with nothing on.
        function test_set_to_always_it_waits_with_nothing_on() {
            compare(island.mode, "idle")
            verify(!island.visible)
            Preferences.nectarIslandShow = "always"
            compare(island.mode, "ready")
            tryCompare(island, "visible", true)
            verify(!passesClicks(), "a click on it opens NectarLink")
            compare(island.peeking, false, "waiting isn't news")
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            compare(island.mode, "media", "what's on comes first")
            MediaList.clear()
            island.pausedKeepMs = 0
            island.recomputeMedia()
            tryCompare(island, "mode", "ready")
            Preferences.nectarIslandShow = "activity"
            compare(island.mode, "idle")
            tryCompare(island, "visible", false)
        }

        // In the menu bar the card opens on its own terms: never "ready".
        function test_always_doesnt_apply_in_the_menu_bar() {
            inTheMenuBar()
            Preferences.nectarIslandShow = "always"
            compare(island.showWhen, "activity")
            compare(island.mode, "idle")
        }

        // "Briefly": a new song shows it for a moment, then it's out of sight
        // until the next one.
        function test_briefly_pauses_cover_checks_and_bars_until_the_next_song() {
            AppController.islandAwareForTest = true
            Appearance.reduceMotion = false
            try {
                Preferences.nectarIslandShow = "brief"
                player("phone", "spotify", "Song")
                island.recomputeMedia()
                tryCompare(island, "eqRunning", true)
                tryVerify(() => AppController.lastIslandCoverArea !== null)
                island.briefShown = false
                AppController.lastIslandCoverArea = null
                wait(300)
                compare(AppController.lastIslandCoverArea, null)
                verify(!island.eqRunning)
                MediaList.setProperty(0, "title", "Next Song")
                island.recomputeMedia()
                tryVerify(() => AppController.lastIslandCoverArea !== null)
                tryCompare(island, "eqRunning", true)
            } finally {
                Appearance.reduceMotion = true
            }
        }

        function test_briefly_shows_a_new_song_for_a_moment() {
            island.briefMs = 150
            Preferences.nectarIslandShow = "brief"
            tryCompare(island, "briefHidden", false)
            tryCompare(island, "briefHidden", true, 2000)
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            compare(island.mode, "media")
            compare(island.briefHidden, false, "a song starting shows it")
            tryCompare(island, "visible", true)
            verify(!passesClicks())
            tryCompare(island, "briefHidden", true, 2000)
            verify(passesClicks(), "out of sight, it lets clicks through")
            if (!island.keepsPlace)
                tryCompare(island, "visible", false)
            MediaList.setProperty(0, "title", "Next Song")
            island.recomputeMedia()
            compare(island.briefHidden, false, "the next song shows it again")
            tryCompare(island, "visible", true)
            tryCompare(island, "briefHidden", true, 2000)
            // Playing again after a pause shows it too.
            MediaList.setProperty(0, "playing", false)
            island.recomputeMedia()
            MediaList.setProperty(0, "playing", true)
            island.recomputeMedia()
            compare(island.briefHidden, false, "playing again shows it")
        }

        function test_briefly_keeps_a_call_shown() {
            island.briefMs = 100
            Preferences.nectarIslandShow = "brief"
            tryCompare(island, "briefHidden", true, 2000)
            ring(true)
            try {
                compare(island.mode, "call")
                compare(island.briefHidden, false)
                tryCompare(island, "visible", true)
                PhoneCall.ringing = false
                wait(300)
                compare(island.briefHidden, false, "an answered call stays shown")
                verify(island.visible)
            } finally {
                ring(false)
            }
        }

        function test_briefly_waits_for_the_pointer_to_leave() {
            island.briefMs = 100
            Preferences.nectarIslandShow = "brief"
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            // Claimed with the pointer on it, as over a window (#949).
            island.claimed = true
            island.awayMs = 0
            verify(island.pointerOnPill)
            wait(400)
            compare(island.briefHidden, false, "not taken away while in use")
            island.claimed = false
            tryCompare(island, "briefHidden", true, 2000)
        }

        // "Small pill": small on any system, taking clicks where the small pill
        // is; something new shows it whole for a moment.
        function test_small_pill_all_the_time() {
            Preferences.nectarIslandSmall = true
            island.peekMs = 200
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            tryCompare(island, "peeking", false, 2000)
            verify(island.small)
            compare(island.cover, 0, "nothing under it")
            verify(!passesClicks(), "it takes clicks")
            const pill = root.findByObjectName(island.contentItem, "islandPill")
            tryCompare(pill, "width", island.smallPill.width)
            compare(island.inputRect, island.toWindow(island.pillInputRect("center", 400, 104, false, false, true)),
                    "clicks only where the small pill is")
            MediaList.setProperty(0, "title", "Next Song")
            island.recomputeMedia()
            compare(island.peeking, true)
            verify(!island.small, "a new song shows it whole")
            tryCompare(island, "small", true, 2000)
            ring(true)
            try {
                verify(!island.small, "a ringing call is whole")
                verify(island.expanded)
            } finally {
                ring(false)
            }
            Preferences.nectarIslandSmall = false
            verify(!island.small)
        }

        function test_compact_and_expanded_media_controls_are_accessible() {
            Preferences.nectarIslandPcMedia = true
            player("local", "spotify", "On the PC")
            player("phone1", "music", "On the phone")
            island.recomputeMedia()
            tryVerify(() => island.visible)
            compare(island.mode, "media")
            compare(island.expanded, false)

            const cPlay = root.findByObjectName(island.contentItem, "compactMediaPlayPauseButton")
            const cNext = root.findByObjectName(island.contentItem, "compactMediaNextButton")
            const eSwitch = root.findByObjectName(island.contentItem, "islandSwitchSource")
            const ePrev = root.findByObjectName(island.contentItem, "expandedMediaPrevButton")
            const ePlay = root.findByObjectName(island.contentItem, "expandedMediaPlayPauseButton")
            const eNext = root.findByObjectName(island.contentItem, "expandedMediaNextButton")
            verify(cPlay && cNext && eSwitch && ePrev && ePlay && eNext)

            // Compact media controls: state-aware names and press actions.
            compare(cPlay.Accessible.role, Accessible.Button)
            compare(cPlay.Accessible.name, "Pause")
            compare(cNext.Accessible.role, Accessible.Button)
            compare(cNext.Accessible.name, "Next track")

            // Expanded buttons ignore pressAction while collapsed.
            ePlay.Accessible.pressAction()
            compare(MediaList.lastCommands.length, 0)

            cPlay.Accessible.pressAction()
            cNext.Accessible.pressAction()
            compare(MediaList.lastCommands.length, 2)
            compare(MediaList.lastCommands[0].action, "pause")
            compare(MediaList.lastCommands[1].action, "next")

            // Expanded media controls via the menu-bar card (expanded = true).
            MediaList.lastCommands = []
            inTheMenuBar()
            AppController.islandPanelToggled()
            verify(island.visible && island.expanded)

            compare(eSwitch.Accessible.role, Accessible.Button)
            compare(eSwitch.Accessible.name, "Switch to the next player")
            compare(ePrev.Accessible.role, Accessible.Button)
            compare(ePrev.Accessible.name, "Previous track")
            compare(ePlay.Accessible.role, Accessible.Button)
            compare(ePlay.Accessible.name, "Pause")
            compare(eNext.Accessible.role, Accessible.Button)
            compare(eNext.Accessible.name, "Next track")

            // Compact buttons ignore pressAction while expanded.
            cPlay.Accessible.pressAction()
            compare(MediaList.lastCommands.length, 0)

            ePrev.Accessible.pressAction()
            ePlay.Accessible.pressAction()
            eNext.Accessible.pressAction()
            compare(MediaList.lastCommands.length, 3)
            compare(MediaList.lastCommands[0].action, "previous")
            compare(MediaList.lastCommands[1].action, "pause")
            compare(MediaList.lastCommands[2].action, "next")

            compare(island.primaryLabel, "On the phone")
            eSwitch.Accessible.pressAction()
            compare(island.primaryLabel, "On the PC")

            // Pausing every player flips Play/Pause labels to "Play" while keeping
            // recently paused sessions switchable until only one session remains (#1574).
            MediaList.lastCommands = []
            MediaList.setProperty(0, "playing", false)
            MediaList.setProperty(1, "playing", false)
            island.recomputeMedia()
            compare(cPlay.Accessible.name, "Play")
            compare(ePlay.Accessible.name, "Play")
            verify(eSwitch.visible, "both recently paused players stay switchable")
            eSwitch.Accessible.pressAction()
            compare(island.primaryLabel, "On the PC")
            MediaList.remove(1)
            verify(!eSwitch.visible, "closing the other session hides the switcher")
            ePlay.Accessible.pressAction()
            compare(MediaList.lastCommands.length, 1)
            compare(MediaList.lastCommands[0].action, "play")
        }

        function test_call_controls_expose_state_aware_accessible_names() {
            const answer = root.findByObjectName(island.contentItem, "islandAnswer")
            const mute = root.findByObjectName(island.contentItem, "islandMute")
            const audio = root.findByObjectName(island.contentItem, "islandCallAudio")
            const endCall = root.findByObjectName(island.contentItem, "islandEndCall")
            verify(answer && mute && audio && endCall)

            try {
                PhoneCall.caller = "Ana"
                PhoneCall.canEnd = true
                PhoneCall.controls = true
                PhoneCall.callAudioAvailable = true
                PhoneCall.muted = false
                PhoneCall.callAudio = false
                ring(true)
                tryVerify(() => island.visible && island.expanded)

                compare(answer.Accessible.role, Accessible.Button)
                compare(answer.Accessible.name, "Answer call")
                compare(endCall.Accessible.role, Accessible.Button)
                compare(endCall.Accessible.name, "Decline call")

                PhoneCall.ringing = false
                compare(endCall.Accessible.name, "End call")
                compare(mute.Accessible.role, Accessible.Button)
                compare(mute.Accessible.name, "Mute microphone")
                compare(audio.Accessible.role, Accessible.Button)
                compare(audio.Accessible.name, "On PC")

                PhoneCall.muted = true
                PhoneCall.callAudio = true
                compare(mute.Accessible.name, "Unmute microphone")
                compare(audio.Accessible.name, "Back to phone")
            } finally {
                PhoneCall.canEnd = false
                PhoneCall.controls = false
                PhoneCall.callAudioAvailable = false
                PhoneCall.muted = false
                PhoneCall.callAudio = false
                ring(false)
            }
        }

        // #1507: if Windows or Qt displaces the Island during a phone call while
        // music is playing, it snaps back to its configured edge and keeps its
        // position bindings working.
        function test_external_position_drift_during_a_call_snaps_back_without_breaking_bindings() {
            if (island.onWayland)
                skip("Wayland lets the user drag the Island")
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            tryVerify(() => island.visible)
            const expectedX = island.targetX
            const expectedY = island.targetY

            ring(true)
            try {
                compare(island.mode, "call")
                // Move via QWindow slots (like a native WM_MOVE, keeping bindings attached).
                island.setX(12)
                island.setY(Math.round(island.areaH / 3))
                tryCompare(island, "x", expectedX, 1000)
                tryCompare(island, "y", expectedY, 1000)

                // Answer the call (flags toggle under step-aside) and displace again with motion on.
                Appearance.reduceMotion = false
                PhoneCall.ringing = false
                island.setX(8)
                island.setY(Math.round(island.areaH / 3))
                tryCompare(island, "x", expectedX, 1000)
                tryCompare(island, "y", expectedY, 1000)

                // Position and edge bindings still work after recovery.
                Appearance.reduceMotion = true
                Preferences.nectarIslandPosition = "right"
                compare(island.x, island.targetX)
                Preferences.nectarIslandEdge = "bottom"
                compare(island.y, island.targetY)
            } finally {
                Appearance.reduceMotion = true
                Preferences.nectarIslandPosition = "center"
                Preferences.nectarIslandEdge = "top"
                ring(false)
            }
        }

        function test_work_area_refreshes_when_a_call_shows_the_island() {
            if (island.onWayland)
                skip("Wayland keeps the top edge")
            Preferences.nectarIslandEdge = "bottom"
            verify(!island.visible)
            const dpr = island.dpr
            AppController.workAreaForTest = {
                x: 0,
                y: 0,
                width: Math.round(1920 * dpr),
                height: Math.round(1032 * dpr)
            }
            ring(true)
            try {
                tryVerify(() => island.visible)
                compare(island.y + island.height, 1032 - 8, "refreshed work area on show")
            } finally {
                ring(false)
                AppController.workAreaForTest = null
                island.refreshWorkArea()
                Preferences.nectarIslandEdge = "top"
            }
        }

        function test_answering_a_call_over_a_window_claims_when_pointer_is_on_pill_and_collapses_when_away() {
            underAWindow()
            const callsBefore = ClipboardOverlays.styleShelfWindowCalls
            ring(true)
            try {
                verify(!island.yielding)
                verify(island.expanded)
                verify(!passesClicks())
                if (!island.onWayland)
                    tryVerify(() => ClipboardOverlays.styleShelfWindowCalls > callsBefore, 1000)

                // Answered while pointer is away: steps aside and collapses.
                AppController.pointerInsideForTest = false
                PhoneCall.ringing = false
                verify(!island.claimed)
                verify(island.yielding)
                verify(!island.expanded)
                verify(passesClicks())

                // Answered while pointer is on the call pill: stays claimed and clickable until pointer leaves.
                PhoneCall.ringing = true
                AppController.pointerInsideForTest = true
                PhoneCall.ringing = false
                verify(island.claimed, "pointer on call pill keeps controls interactive")
                verify(!island.yielding)
                verify(!passesClicks())
                AppController.pointerInsideForTest = false
                tryCompare(island, "claimed", false, 2000)
                verify(island.yielding)
                verify(!island.expanded)
                verify(passesClicks())
            } finally {
                AppController.pointerInsideForTest = false
                ring(false)
            }
        }

        function entryKeys(list) {
            return list.filter(e => !e.separator).map(e => e.key)
        }

        function test_context_menu_entries_and_actions_in_media_mode() {
            AppController.featureStates = { "phone1:mirroring.sound": { state: "available" } }
            player("phone1", "spotify", "Song One")
            compare(island.mode, "media")
            compare(entryKeys(island.menuEntries()), [
                "media:playPause",
                "media:next",
                "media:openNowPlaying",
                "media:phoneSoundOnPc",
                "media:hideUntilNext",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])

            island.runMenuAction("media:playPause")
            compare(MediaList.lastCommands[0].action, "pause")
            island.runMenuAction("media:next")
            compare(MediaList.lastCommands[1].action, "next")
            island.runMenuAction("media:openNowPlaying")
            compare(ClipboardOverlays.openNowPlayingCalls, 1)
            island.runMenuAction("media:phoneSoundOnPc")
            compare(MediaList.lastPhoneSound.device, "phone1")
            compare(MediaList.lastPhoneSound.on, true)
            const quits = AppController.quitAppCalls
            island.runMenuAction("app:quit")
            compare(AppController.quitAppCalls, quits + 1)
            island.runMenuAction("island:settings")
            compare(AppController.highlightTarget, "settings:general:island")
            compare(activateSpy.count, 1)

            // Hide until the next song hides the current track, survives a pause/resume
            // of the same track, and re-shows as soon as the next song starts.
            island.runMenuAction("media:hideUntilNext")
            compare(island.mode, "idle")
            verify(AppController.islandHiddenForTray)
            MediaList.setProperty(0, "playing", false)
            MediaList.setProperty(0, "playing", true)
            compare(island.mode, "idle", "same song stays hidden")
            MediaList.setProperty(0, "title", "Song Two")
            compare(island.mode, "media", "next song shows again")
            compare(island.primaryLabel, "Song Two")
            verify(!AppController.islandHiddenForTray)

            // PC media offers Phone as speaker when a phone is paired.
            MediaList.clear()
            DeviceList.append({ deviceId: "phone1", name: "Pixel 9" })
            try {
                Preferences.nectarIslandPcMedia = true
                player("local", "firefox", "PC Video")
                compare(island.mode, "media")
                verify(entryKeys(island.menuEntries()).indexOf("media:phoneAsSpeaker") >= 0)
                verify(!Preferences.streamPcAudioToPhone)
                island.runMenuAction("media:phoneAsSpeaker")
                verify(Preferences.streamPcAudioToPhone)
            } finally {
                DeviceList.clear()
            }
        }

        function test_context_menu_entries_and_actions_in_call_and_ringing_modes() {
            PhoneCall.caller = "Ana"
            PhoneCall.canEnd = true
            ring(true)
            try {
                compare(island.mode, "call")
                compare(entryKeys(island.menuEntries()), [
                    "call:answer",
                    "call:silence",
                    "call:end",
                    "call:hide",
                    "island:hideHour",
                    "island:settings",
                    "app:quit"
                ])
                island.runMenuAction("call:answer")
                compare(PhoneCall.answers, 1)
                island.runMenuAction("call:silence")
                compare(PhoneCall.silences, 1)
                island.runMenuAction("call:end")
                compare(PhoneCall.ends, 1)

                // Active call: Mute, On PC, End call, Hide during this call.
                PhoneCall.ringing = false
                PhoneCall.controls = true
                PhoneCall.callAudioAvailable = true
                compare(entryKeys(island.menuEntries()), [
                    "call:mute",
                    "call:audio",
                    "call:end",
                    "call:hide",
                    "island:hideHour",
                    "island:settings",
                    "app:quit"
                ])
                island.runMenuAction("call:mute")
                verify(PhoneCall.muted)
                // The headset chosen for calls isn't there: Play here, and why.
                PhoneCall.playsHere = 0
                PhoneCall.callAudioWaiting = true
                verify(entryKeys(island.menuEntries()).indexOf("call:playHere") > 0)
                verify(island.secondaryLabel.indexOf("headset") > 0)
                island.runMenuAction("call:playHere")
                compare(PhoneCall.playsHere, 1)
                PhoneCall.callAudioWaiting = false
                island.runMenuAction("call:audio")
                verify(PhoneCall.callAudio)

                // Hide during this call hides the pill and offers Show Nectar Island in the tray.
                island.runMenuAction("call:hide")
                compare(island.mode, "idle")
                verify(AppController.islandHiddenForTray)
                AppController.islandShowRequested()
                compare(island.mode, "call", "tray brings the hidden call pill back")
                verify(!AppController.islandHiddenForTray)

                // Hiding during this call clears automatically once the call ends.
                island.runMenuAction("call:hide")
                compare(island.mode, "idle")
                PhoneCall.active = false
                verify(!island.callHidden)
                ring(true)
                compare(island.mode, "call", "next call shows again")
            } finally {
                ring(false)
            }
        }

        function test_context_menu_entries_and_actions_in_transfer_mode() {
            const row = start("t1", "report.pdf", true, "/tmp/report.pdf")
            compare(island.mode, "transfer")
            compare(entryKeys(island.menuEntries()), [
                "transfer:cancel",
                "transfer:hide",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])
            island.runMenuAction("transfer:hide")
            compare(island.mode, "idle")
            verify(AppController.islandHiddenForTray)
            AppController.islandShowRequested()
            compare(island.mode, "transfer")

            island.runMenuAction("transfer:cancel")
            compare(TransferList.cancelledIds, ["t1"])

            // Finished incoming transfer offers Open and Show in folder.
            setStatus(row, "done")
            compare(island.mode, "transfer")
            verify(island.transferJustFinished)
            compare(entryKeys(island.menuEntries()), [
                "transfer:open",
                "transfer:showInFolder",
                "transfer:hideDone",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])
            island.runMenuAction("transfer:open")
            compare(TransferList.openedIds, ["t1"])
            island.runMenuAction("transfer:showInFolder")
            compare(TransferList.shownInFolderIds, ["t1"])
            island.runMenuAction("transfer:hideDone")
            compare(island.mode, "idle")

            // If savedPath arrives right after status flips to "done" in the same update batch,
            // Open and Show in folder still appear.
            const lateRow = start("t2", "photo.jpg", true, "")
            setStatus(lateRow, "done")
            TransferList.setProperty(lateRow, "savedPath", "/tmp/photo.jpg")
            compare(island.finishedTransferSavedPath, "/tmp/photo.jpg")
            verify(entryKeys(island.menuEntries()).indexOf("transfer:open") >= 0)
            verify(entryKeys(island.menuEntries()).indexOf("transfer:showInFolder") >= 0)
        }

        function test_context_menu_entries_and_actions_in_notification_mode() {
            postAlert("Signal", "Lunch?", 1, 1)
            compare(island.mode, "notification")
            compare(entryKeys(island.menuEntries()), [
                "notification:open",
                "notification:dismiss",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])
            island.runMenuAction("notification:open")
            compare(NotificationList.markSeenCalls.length, 1)
            compare(NotificationList.markSeenCalls[0].key, "Signal")
            compare(AppController.highlightTarget, "notifications:main")
            compare(activateSpy.count, 1)
            compare(island.mode, "idle")

            // Dismiss forwards to NotificationList and closes the toast.
            postAlert("Signal", "Dinner?", 1, 1)
            compare(island.mode, "notification")
            island.runMenuAction("notification:dismiss")
            compare(NotificationList.dismissCalls.length, 1)
            compare(NotificationList.dismissCalls[0].device, "phone")
            compare(NotificationList.dismissCalls[0].key, "Signal")
            compare(island.mode, "idle")
        }

        function test_context_menu_entries_in_ready_and_waiting_modes() {
            Preferences.nectarIslandShow = "always"
            compare(island.mode, "ready")
            compare(entryKeys(island.menuEntries()), [
                "app:open",
                "app:toggleNotifications",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])
            island.runMenuAction("app:toggleNotifications")
            verify(AppController.notificationsPaused)

            Preferences.nectarIslandShow = "activity"
            TransferList.waitingCount = 2
            compare(island.mode, "waiting")
            compare(entryKeys(island.menuEntries()), [
                "app:open",
                "island:hideHour",
                "island:settings",
                "app:quit"
            ])
        }

        function test_hide_for_one_hour_timer_tray_unhide_and_ringing_call_reshow() {
            island.hideDurationMs = 80
            player("phone1", "spotify", "Focus Track")
            tryVerify(() => island.visible)

            // Hide for 1 hour hides the pill, sets tray state, and returns when timer fires.
            island.runMenuAction("island:hideHour")
            verify(island.islandHidden)
            if (!island.keepsPlace)
                verify(!island.visible)
            verify(AppController.islandHiddenForTray)
            tryVerify(() => !island.islandHidden, 1000)
            tryVerify(() => island.visible, 1000)
            verify(!AppController.islandHiddenForTray)

            // Tray "Show Nectar Island" brings it back before the hour is up.
            island.hideDurationMs = 60 * 60 * 1000
            island.runMenuAction("island:hideHour")
            verify(island.islandHidden)
            if (!island.keepsPlace)
                verify(!island.visible)
            AppController.islandShowRequested()
            verify(!island.islandHidden)
            tryVerify(() => island.visible, 1000)

            // Hiding must never lose a ringing call silently: a new incoming call always shows again.
            island.runMenuAction("island:hideHour")
            verify(island.islandHidden)
            if (!island.keepsPlace)
                verify(!island.visible)
            PhoneCall.caller = "Sam"
            ring(true)
            try {
                verify(!island.islandHidden, "ringing call breaks through timed hide")
                compare(island.mode, "call")
                tryVerify(() => island.visible, 1000)
                verify(island.expanded)
                // Answering keeps the call shown until it ends.
                PhoneCall.ringing = false
                verify(!island.islandHidden)
                verify(island.visible)
                // Hiding this call still lets a second incoming ringing call break through.
                island.runMenuAction("call:hide")
                verify(island.callHidden)
                PhoneCall.ringing = true
                PhoneCall.caller = "Taylor"
                verify(!island.callHidden, "new ringing call clears callHidden")
                verify(!island.islandHidden)
                compare(island.mode, "call")
            } finally {
                ring(false)
            }
            // Once the call ends, the remaining 1-hour hide resumes.
            verify(island.islandHidden)
            if (!island.keepsPlace)
                verify(!island.visible)

            // On macOS, while hidden, the Island does not swallow notification banners.
            island.onMac = true
            verify(!island.takesAlerts)
            // In macOS menu bar mode, hide entries are omitted so the menu bar item is left alone.
            Preferences.nectarIsland = false
            verify(island.inMenuBar)
            PhoneCall.caller = "Jordan"
            PhoneCall.canEnd = true
            ring(true)
            try {
                const macKeys = entryKeys(island.menuEntries())
                verify(macKeys.indexOf("call:hide") < 0, "menu bar mode omits Hide during this call")
                verify(macKeys.indexOf("island:hideHour") < 0, "menu bar mode omits Hide for 1 hour")
                verify(macKeys.indexOf("island:settings") >= 0)
                island.hideForCurrentCall()
                verify(!island.callHidden, "menu bar mode ignores call hide")
            } finally {
                ring(false)
                Preferences.nectarIsland = true
                island.onMac = false
            }
        }

        function test_keyboard_shift_f10_opens_context_menu() {
            player("phone1", "spotify", "Keyboard Track")
            try {
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                verify(pill.focus, "pill accepts keyboard focus when focus is possible")
                verify(!island.handlePillKey(Qt.Key_A, Qt.NoModifier), "unrelated key ignored")
                verify(!island.contextMenuWindow.opened)
                verify(island.handlePillKey(Qt.Key_F10, Qt.ShiftModifier), "Shift+F10 handled")
                verify(island.contextMenuWindow.opened, "Shift+F10 opens the context menu")
            } finally {
                island.contextMenuWindow.close()
            }
        }

        function test_keyboard_menu_key_opens_context_menu() {
            player("phone1", "spotify", "Keyboard Track")
            try {
                tryVerify(() => island.visible)
                waitForRendering(island.contentItem, 500)
                const pill = root.findByObjectName(island.contentItem, "islandPill")
                verify(pill !== null)
                verify(pill.focus)
                verify(island.handlePillKey(Qt.Key_Menu, Qt.NoModifier), "Menu key handled")
                verify(island.contextMenuWindow.opened, "Menu key opens the context menu")
            } finally {
                island.contextMenuWindow.close()
            }
        }

        function test_context_menu_positions_above_bottom_pill_and_relative_on_wayland() {
            const menu = island.contextMenuWindow
            const dpr = island.dpr
            AppController.workAreaForTest = {
                x: 0,
                y: 0,
                width: Math.round(1920 * dpr),
                height: Math.round(1080 * dpr)
            }
            island.refreshWorkArea()
            try {
                // Top edge: opens below the anchor point.
                const topPos = menu.computePositionAt(760, 8, 400, 200, 30, 280, 220, false, false, false)
                compare(topPos.x, 960)
                compare(topPos.y, 44, "top pill opens menu below anchor")

                // Bottom edge: opens above the anchor point inside the work area.
                const botPos = menu.computePositionAt(760, 968, 400, 200, 80, 280, 220, true, false, false)
                compare(botPos.y + 220, 968 + 80 - 6, "bottom pill opens menu above anchor")
                verify(botPos.y >= 8, "clamped inside work area top")

                // Clamps inside the right edge of the work area.
                const edgePos = menu.computePositionAt(1514, 8, 400, 350, 30, 280, 220, false, false, false)
                compare(edgePos.x, 1920 - 280 - 8, "clamped inside work area right edge")

                // Right-to-left opens to the left of the anchor point.
                const rtlPos = menu.computePositionAt(760, 8, 400, 200, 30, 280, 220, false, false, true)
                compare(rtlPos.x, 760 + 200 - 280)

                // Wayland: positions relative to owner window so xdg_positioner anchors it,
                // clamping relX within the owner window's span for right-edge layer-shell pills.
                const wlTop = menu.computePositionAt(100, 20, 400, 80, 40, 280, 220, false, true, false)
                compare(wlTop.x, 180)
                compare(wlTop.y, 66)
                const wlRightEdge = menu.computePositionAt(100, 20, 400, 350, 40, 280, 220, false, true, false)
                compare(wlRightEdge.x, 100 + (400 - 280), "right-side click stays within owner width on Wayland")
                const wlBot = menu.computePositionAt(100, 20, 400, 80, 40, 280, 220, true, true, false)
                compare(wlBot.x, 180)
                compare(wlBot.y, 20 + 40 - 220 - 6)
            } finally {
                AppController.workAreaForTest = null
                island.refreshWorkArea()
            }
        }

        // #1572: Windows can return the old work area right as a resolution change
        // fires; the settle timer re-reads it and re-centres the anchored Island.
        function test_work_area_settle_recentres_after_stale_first_read() {
            if (island.onWayland)
                skip("Wayland lets the user drag the Island")
            const dpr = island.dpr
            const oldArea = { x: 0, y: 0, width: Math.round(1920 * dpr), height: Math.round(1040 * dpr) }
            const newArea = { x: 0, y: 0, width: Math.round(1280 * dpr), height: Math.round(680 * dpr) }
            const oldCenterX = Math.round((oldArea.width / dpr - island.width) / 2)
            const newCenterX = Math.round((newArea.width / dpr - island.width) / 2)
            AppController.workAreaForTest = oldArea
            island.refreshWorkArea()
            island.workAreaSettleMs = 60
            player("phone", "spotify", "Song")
            island.recomputeMedia()
            try {
                tryVerify(() => island.visible)
                compare(island.targetX, oldCenterX)
                tryCompare(island, "x", oldCenterX, 1000)

                // First read during the trigger still sees the stale rect.
                island.scheduleWorkAreaRefresh()
                compare(island.targetX, oldCenterX, "first read still sees stale work area")

                // OS updates the work area before the settle timer fires.
                AppController.workAreaForTest = newArea
                tryCompare(island, "targetX", newCenterX, 1000)
                tryCompare(island, "x", newCenterX, 1000)
                tryCompare(island, "y", 8, 1000)

                // Also re-asserts position after settle when drift retries were exhausted
                // and the work area itself did not change on the second read.
                island.driftRetries = 4
                island.setX(12)
                island.scheduleWorkAreaRefresh()
                tryCompare(island, "x", newCenterX, 1000)
                tryCompare(island, "y", 8, 1000)

                // Menu-bar mode is not anchored and does not schedule the settle refresh.
                inTheMenuBar()
                verify(!island.anchoredPosition)
                island.scheduleWorkAreaRefresh()
                AppController.workAreaForTest = oldArea
                wait(island.workAreaSettleMs * 2)
                compare(island.workArea.width, newArea.width)
            } finally {
                island.onMac = false
                Preferences.nectarIsland = true
                island.workAreaSettleMs = 300
                AppController.workAreaForTest = null
                island.refreshWorkArea()
                island.driftRetries = 0
            }
        }

        // #1574: Pausing one of two playing PC players keeps it in the switcher
        // so the user can switch back to it and resume playback from the Island.
        function test_paused_pc_player_stays_switchable_and_resumable() {
            Preferences.nectarIslandPcMedia = true
            player("local", "chrome", "YouTube Video")
            player("local", "ytm-rs", "YTM-RS Song")
            compare(island.mode, "media")
            compare(island.mediaSources, 2)
            compare(island.primaryLabel, "YouTube Video")

            // Pause YouTube while YTM-RS keeps playing: YTM-RS shows first, YouTube stays in the switcher.
            MediaList.setProperty(0, "playing", false)
            compare(island.mode, "media")
            compare(island.primaryLabel, "YTM-RS Song")
            compare(island.mediaPlaying, true)
            compare(island.mediaSources, 2, "paused YouTube stays switchable")

            // Switch back to the paused YouTube session and resume it.
            island.nextMediaSource()
            compare(island.mode, "media", "Island stays visible on the paused pick")
            compare(island.primaryLabel, "YouTube Video")
            compare(island.mediaPlaying, false)
            compare(island.mediaSources, 2)

            MediaList.lastCommands = []
            island.runMenuAction("media:playPause")
            compare(MediaList.lastCommands.length, 1)
            compare(MediaList.lastCommands[0].device, "local")
            compare(MediaList.lastCommands[0].player, "chrome")
            compare(MediaList.lastCommands[0].action, "play")

            // Resuming YouTube keeps it shown and playing.
            MediaList.setProperty(0, "playing", true)
            compare(island.primaryLabel, "YouTube Video")
            compare(island.mediaPlaying, true)
            compare(island.mediaSources, 2)

            // Closing the paused player's session drops it from the switcher.
            MediaList.setProperty(1, "playing", false)
            compare(island.mediaSources, 2)
            MediaList.remove(1)
            compare(island.mediaSources, 1)
            compare(island.primaryLabel, "YouTube Video")
        }

        // #1574: Order is playing first, then most recently paused; capped by
        // maxPausedMedia, and never-played paused sessions are excluded.
        function test_paused_switcher_orders_most_recently_paused_and_respects_limit() {
            Preferences.nectarIslandPcMedia = true
            island.maxPausedMedia = 2

            // Already-paused session that was never playing does not enter the switcher.
            player("local", "vlc", "Idle VLC", false)
            compare(island.mode, "idle")

            player("local", "p1", "Track 1")
            player("local", "p2", "Track 2")
            player("local", "p3", "Track 3")
            player("local", "p4", "Track 4")
            compare(island.mediaSources, 4, "never-played VLC stays out")

            // Pause p1, then p2, then p3 while p4 keeps playing.
            MediaList.setProperty(1, "playing", false)
            MediaList.setProperty(2, "playing", false)
            MediaList.setProperty(3, "playing", false)

            // Limit of 2 paused sessions evicts p1 (oldest paused), keeping p3 then p2.
            compare(island.mediaSources, 3, "p4 playing + 2 most recently paused")
            compare(island.primaryLabel, "Track 4")
            island.nextMediaSource()
            compare(island.primaryLabel, "Track 3", "most recently paused comes first")
            island.nextMediaSource()
            compare(island.primaryLabel, "Track 2", "older paused comes next")
            island.nextMediaSource()
            compare(island.primaryLabel, "Track 4", "wraps back to playing; evicted p1 and idle VLC stay out")
        }

        // #1574: Reordering rows during a MediaList refresh (remove + insert as paused)
        // must not drop a playing player from the paused switcher.
        function test_paused_player_survives_atomic_medialist_reorder() {
            Preferences.nectarIslandPcMedia = true
            player("local", "ytm-rs", "YTM-RS Song")
            player("local", "chrome", "YouTube Video")
            compare(island.mediaSources, 2)

            // Simulate MediaList.refresh() moving a paused session via Remove + Insert.
            MediaList.updating = true
            MediaList.remove(0)
            player("local", "ytm-rs", "YTM-RS Song", false)
            MediaList.updating = false

            compare(island.mode, "media")
            compare(island.primaryLabel, "YouTube Video")
            compare(island.mediaSources, 2, "reordered paused player stays switchable")
            island.nextMediaSource()
            compare(island.primaryLabel, "YTM-RS Song")
            compare(island.mediaPlaying, false)
        }

        // #1574: When every player pauses, recently paused ones stay switchable
        // through pausedKeep and clear cleanly once the keep window expires.
        function test_all_paused_players_stay_switchable_until_keep_window_expires() {
            Preferences.nectarIslandPcMedia = true
            island.pausedKeepMs = 80
            player("local", "chrome", "YouTube Video")
            player("local", "ytm-rs", "YTM-RS Song")

            MediaList.setProperty(0, "playing", false)
            MediaList.setProperty(1, "playing", false)
            compare(island.mode, "media")
            compare(island.primaryLabel, "YTM-RS Song", "most recently paused shows first")
            compare(island.mediaSources, 2)

            island.nextMediaSource()
            compare(island.primaryLabel, "YouTube Video")
            compare(island.mediaPlaying, false)

            // After pausedKeep expires, the Island goes idle and drops old paused history.
            tryCompare(island, "mode", "idle", 1000)
            compare(island.mediaSources, 0)

            // Starting a new player later does not resurrect the expired paused sessions.
            player("local", "spotify", "Fresh Song")
            compare(island.mode, "media")
            compare(island.primaryLabel, "Fresh Song")
            compare(island.mediaSources, 1)
        }
    }
}
