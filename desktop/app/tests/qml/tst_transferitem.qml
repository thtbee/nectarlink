// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A transfer shows one bar with its percent, sizes, speed and time left, and
// folds the bar away once it's done.
Item {
    id: root
    width: 480
    height: 120
    LayoutMirroring.childrenInherit: true

    TransferItem {
        id: transfer
        width: 460
        transferId: "t1"
        deviceName: "Pixel"
        incoming: false
        recording: false
        title: "holiday.mp4"
        total: 100 * 1024 * 1024
        done: 0
        progress: 0
        rate: 0
        status: "running"
        reason: ""
        savedPath: ""
    }

    TestCase {
        name: "TransferItem"
        when: windowShown

        function init() {
            transfer.status = "running"
            transfer.total = 100 * 1024 * 1024
            transfer.done = 0
            transfer.progress = 0
            transfer.rate = 0
        }

        function run(done, rate) {
            transfer.done = done
            transfer.progress = done / transfer.total
            transfer.rate = rate
        }

        function test_without_the_graphics_card_the_bar_shows() {
            // A layer with an effect draws nothing then, and what it's on with it (#1838).
            const layered = (item) => (item.layer.enabled && item.layer.effect !== null)
                || Array.from(item.children).some(layered)
            run(50 * 1024 * 1024, 1024 * 1024)
            verify(layered(transfer))
            Appearance.withoutCard = true
            try {
                verify(!layered(transfer))
            } finally {
                Appearance.withoutCard = false
            }
        }

        function test_one_line_has_sizes_speed_and_time_left() {
            run(80 * 1024 * 1024, 1024 * 1024)
            compare(transfer.detail(), "To Pixel · 80 MB of 100 MB · 20 s left · 1.0 MB/s")
        }

        function test_a_big_file_being_read_says_how_far_it_is() {
            transfer.status = "preparing"
            run(40 * 1024 * 1024, 0)
            compare(transfer.detail(), "Preparing · 40 MB of 100 MB")
            verify(transfer.active && transfer.showBar)
        }

        function test_a_file_on_its_way_says_whose_it_is_and_what_it_is() {
            transfer.incoming = true
            try {
                run(80 * 1024 * 1024, 0)
                compare(transfer.detail(), "From Pixel · 80 MB of 100 MB")
                compare(transfer.kindIcon(), Icons.video)
                for (const [name, icon] of [["a.HEIC", Icons.photo], ["song.flac", Icons.music],
                                            ["old.tar.gz", Icons.archive], ["notes.pdf", Icons.file],
                                            ["Camera", Icons.folder], ["Mr. Smith's files", Icons.folder]]) {
                    transfer.title = name
                    compare(transfer.kindIcon(), icon, name)
                }
            } finally {
                transfer.title = "holiday.mp4"
                transfer.incoming = false
            }
        }

        function test_time_left_is_rounded() {
            compare(transfer.timeLeft(), "", "no speed yet, no guess")
            run(0, 1024 * 1024)
            compare(transfer.timeLeft(), "2 min left")
            transfer.total = 4 * 1024 * 1024 * 1024
            run(0, 1024 * 1024)
            compare(transfer.timeLeft(), "1 h 8 min left")
            transfer.total = 100 * 1024 * 1024
            run(99 * 1024 * 1024, 1024 * 1024)
            compare(transfer.timeLeft(), "A few seconds left")
            transfer.status = "paused"
            compare(transfer.timeLeft(), "", "paused transfers have no estimate")
        }

        function test_mirrored_title_leaves_room_for_the_percent() {
            run(42 * 1024 * 1024, 1024 * 1024)
            root.LayoutMirroring.enabled = true
            try {
                tryVerify(() => hasText(transfer, "42%"))
                const title = findText(transfer, transfer.title)
                const percent = findText(transfer, "42%")
                verify(title.x >= percent.x + percent.width)
            } finally {
                root.LayoutMirroring.enabled = false
            }
        }

        function test_the_percent_follows_the_bar() {
            run(42 * 1024 * 1024, 1024 * 1024)
            tryCompare(transfer, "shown", 0.42, 1000)
            verify(hasText(transfer, "42%"))
        }

        function test_the_bar_folds_away_when_done() {
            run(50 * 1024 * 1024, 1024 * 1024)
            tryVerify(() => hasText(transfer, "50%"), 1000)
            transfer.status = "done"
            compare(transfer.shown, 1, "a finished transfer is drawn full")
            verify(!hasText(transfer, "100%"), "no percent once it's done")
            compare(transfer.detail(), "Sent to Pixel · 100 MB")
        }

        // Whether a visible text item under `item` shows `text`.
        function hasText(item, text) {
            return !!findText(item, text)
        }

        function findText(item, text) {
            if (item.visible === false) return null
            if (item.text === text) return item
            for (let i = 0; i < item.children.length; i++) {
                const found = findText(item.children[i], text)
                if (found) return found
            }
            return null
        }
    }
}
