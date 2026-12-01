// SPDX-License-Identifier: GPL-3.0-or-later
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

        function start(id, title) {
            TransferList.append({
                transferId: id, title: title, progress: 0.5, rate: 1000, incoming: false, status: "running"
            })
            TransferList.active = unfinished()
            return TransferList.count - 1
        }

        function setStatus(row, status) {
            TransferList.setProperty(row, "status", status)
            TransferList.active = unfinished()
        }

        function init() {
            // Going active and back clears a banner and its timer from the last test.
            TransferList.active = 1
            TransferList.clear()
            island.transferJustFinished = false
            island.transferFailed = false
            island.finishedTransferTitle = ""
            TransferList.active = 0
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
                transferId: "old", title: "old.bin", progress: 0, rate: 0, incoming: false, status: "failed"
            })
            setStatus(start("a", "holiday.mp4"), "done")
            compare(island.primaryLabel, "Transfer complete")
        }

        function player(device, id, title) {
            MediaList.append({
                deviceId: device, playerId: id, app: id, title: title, artist: "", art: "",
                playing: true, canPlay: true, canPause: true, canNext: true, canPrevious: true,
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

        function test_a_notification_says_which_app_it_is_from() {
            NotificationList.latestApp = "Signal"
            NotificationList.latestTitle = "Sam"
            NotificationList.count = 1
            compare(island.mode, "notification")
            compare(island.primaryLabel, "Sam")
            compare(island.secondaryLabel, "Signal")
            NotificationList.count = 3
            compare(island.secondaryLabel, "Signal · 3 notification(s)")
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

        function ring(on) {
            PhoneCall.active = on
            PhoneCall.ringing = on
        }

        function test_clicks_follow_the_pill_open_and_closed() {
            AppController.reduceMotion = false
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
                AppController.reduceMotion = true
            }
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

        function test_the_banner_goes_away() {
            setStatus(start("a", "holiday.mp4"), "failed")
            tryCompare(island, "mode", "idle", 5000)
            compare(island.transferFailed, false)
        }
    }
}
